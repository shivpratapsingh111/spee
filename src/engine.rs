//! Speech recognition on its own thread. Audio queues up while the model loads or the computer is busy, so nothing is
//! dropped.

use crate::{core::{In, Word}, Msg};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;
use tinyasr::{Event, Models, Options, Session};

pub enum Cmd {
    Start(u64),
    Audio(Vec<f32>),
    Finish,
    Abort,
}

const RATE: usize = 16_000;
const UNLOAD: Duration = Duration::from_secs(600);

fn load(dir: &Path) -> Result<Models, &'static str> {
    let mut m = Models::load_file(dir.join("en-ru-uk.tzf"), dir.join("silero_vad.onnx"))?;
    m.set_para_file(Some(&dir.join("tinypar.tpar")))?;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Half, because many count twice, but both of only two.
    m.set_threads((cores / 2).clamp(cores.min(2), 4));
    Ok(m)
}

fn word(w: tinyasr::Word) -> Word {
    Word { text: w.text, start: w.start, end: w.end, join: w.join }
}

pub fn run(dir: &Path, lang: &str, rx: Receiver<Cmd>, tx: Sender<Msg>) {
    let try_load = || catch_unwind(|| load(dir)).unwrap_or(Err("the model file is damaged"));
    let mut models = try_load().ok();
    // Set when a dictation fell behind: the next one uses the engine's fast mode.
    let mut slow = false;
    // A dictation that began while the engine was still busy with the one before.
    let mut next: Option<u64> = None;
    loop {
        let id = match next.take().map_or_else(|| rx.recv_timeout(UNLOAD), |id| Ok(Cmd::Start(id))) {
            Ok(Cmd::Start(id)) => id,
            Ok(_) => continue,
            Err(RecvTimeoutError::Timeout) => {
                models = None;
                trim();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if models.is_none() {
            models = try_load().ok();
        }
        let Some(m) = &models else {
            let _ = tx.send(Msg::Dictation(id, In::ModelDamaged));
            continue;
        };
        match catch_unwind(AssertUnwindSafe(|| dictate(m, lang, id, &mut slow, &rx, &tx))) {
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
