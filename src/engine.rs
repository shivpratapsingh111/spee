//! Speech recognition on its own thread. Audio queues up while the model loads or the computer is busy, so nothing is
//! dropped.

use crate::{core::{In, Word}, languages::Language, Msg};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tinyasr::{Event, Models, Options, Session};

pub enum Cmd {
    Start(u64),
    Audio(Vec<f32>),
    Finish,
    Abort,
    /// Another language was chosen: load it now, so the next dictation starts at once.
    Load,
}

const RATE: usize = 16_000;
const UNLOAD: Duration = Duration::from_secs(600);

fn load(dir: &Path, l: &Language) -> Result<Models, &'static str> {
    let model = catch_unwind(|| Models::load_file(l.path(dir), dir.join("silero_vad.onnx"))).unwrap_or(Err("the model file is damaged"));
    if model.is_err() {
        // So that it can be downloaded again. The one that comes with Spee stays.
        l.remove();
    }
    let mut m = model?;
    m.set_para_file(Some(&dir.join("tinypar.tpar")))?;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Half, because many count twice, but both of only two.
    m.set_threads((cores / 2).clamp(cores.min(2), 4));
    Ok(m)
}

fn word(w: tinyasr::Word) -> Word {
    Word { text: w.text.trim_end().into(), start: w.start, end: w.end, join: w.join }
}

/// The language to listen in, shared with the main thread. A dictation keeps the one it began with.
pub type Choice = Arc<Mutex<&'static Language>>;

pub fn run(dir: &Path, choice: Choice, rx: Receiver<Cmd>, tx: Sender<Msg>) {
    let try_load = |l: &'static Language| match catch_unwind(|| load(dir, l)).unwrap_or(Err("the model file is damaged")) {
        Ok(m) => Some((m, l)),
        Err(e) => {
            crate::debug(|| format!("{} does not load: {e}", l.file));
            None
        }
    };
    let mut models = try_load(*choice.lock().unwrap());
    // Set when a dictation fell behind: the next one uses the engine's fast mode.
    let mut slow = false;
    // A dictation that began while the engine was still busy with the one before.
    let mut next: Option<u64> = None;
    loop {
        let id = match next.take().map_or_else(|| rx.recv_timeout(UNLOAD), |id| Ok(Cmd::Start(id))) {
            Ok(Cmd::Start(id)) => Some(id),
            Ok(Cmd::Load) => None,
            Ok(_) => continue,
            Err(RecvTimeoutError::Timeout) => {
                models = None;
                trim();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let lang = *choice.lock().unwrap();
        if models.as_ref().is_none_or(|(_, l)| l.file != lang.file) {
            // The old one first, so both are never in memory.
            drop(models.take());
            trim();
            models = try_load(lang);
        }
        let Some(id) = id else { continue };
        let Some((m, _)) = &models else {
            let _ = tx.send(Msg::Dictation(id, In::ModelDamaged));
            continue;
        };
        match catch_unwind(AssertUnwindSafe(|| dictate(m, lang.code, id, &mut slow, &rx, &tx))) {
            Ok(n) => next = n,
            Err(_) => {
                let _ = tx.send(Msg::Dictation(id, In::EngineFailed));
                models = None;
            }
        }
        trim();
    }
}

/// Gives memory that is no longer used back to the system.
fn trim() {
    // SAFETY: only touches the allocator's own free memory.
    unsafe { libc::malloc_trim(0) };
}

/// Runs one dictation. Returns the next one if that started before this one had ended.
fn dictate(m: &Models, lang: &str, id: u64, slow: &mut bool, rx: &Receiver<Cmd>, tx: &Sender<Msg>) -> Option<u64> {
    let send = |e: In| tx.send(Msg::Dictation(id, e)).ok();
    let mut s = Session::new(m, lang, Options { low_cpu: *slow, ..Default::default() }).expect("the language is in the model");
    let mut committed: Vec<Word> = vec![];
    let mut queue: Vec<f32> = vec![];
    let mut finish = false;
    loop {
        // Take everything that is waiting, and wait only when there is nothing to do.
        loop {
            let c = if queue.is_empty() && !finish { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
            match c {
                Ok(Cmd::Audio(a)) => queue.extend(a),
                Ok(Cmd::Finish) => finish = true,
                Ok(Cmd::Start(id)) => return Some(id),
                Ok(Cmd::Load) => {}
                Ok(Cmd::Abort) | Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => break,
            }
        }
        *slow |= queue.len() > RATE * 2;
        let n = queue.len().min(RATE / 2);
        let last = finish && n == queue.len();
        let mut events = s.push(&queue[..n]);
        queue.drain(..n);
        if last {
            send(In::Progress);
            events.extend(s.finish());
        }
        let mut live: Option<Vec<Word>> = None;
        for e in events {
            match e {
                Event::Commit(w) => {
                    committed.extend(w.into_iter().map(word));
                    live = Some(vec![]);
                }
                Event::Replace(w) => committed = w.into_iter().map(word).collect(),
                Event::Partial { open, tail } => live = Some(open.into_iter().chain(tail).map(word).collect()),
                Event::Eou { at, p } => {
                    send(In::SentenceEnd { at, p });
                }
            }
        }
        if last {
            send(In::Final(committed));
            return None;
        }
        match live {
            Some(l) => {
                let sure = committed.len();
                let words = committed.iter().cloned().chain(l).collect();
                send(In::Words { words, sure })
            }
            None => send(In::Progress),
        };
    }
}
