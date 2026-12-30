//! Spee: press a shortcut, speak, and the text is in the app you were already using. See SPEC.md.

mod audio;
mod clipboard;
mod core;
mod engine;
mod ibus;
mod shortcut;
mod strip;

use core::{Core, In, Out, View};
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};
use zbus::zvariant::OwnedValue;

/// Everything the main thread reacts to.
pub enum Msg {
    Key(In),
    /// From the audio and engine threads, with the dictation it belongs to.
    Dictation(u64, In),
    Level(f32),
    /// The shortcut names, or None if the user declined them.
    Shortcuts(Option<(String, String)>),
    Focus(bool),
    Password,
    Typed,
    Click(f32),
    Expose,
    ClipboardWanted(x11rb::protocol::xproto::SelectionRequestEvent),
    ClipboardLost,
}

/// Diagnostics, only with SPEE_DEBUG set. Never contains dictated words.
pub fn debug(f: impl FnOnce() -> String) {
    if std::env::var_os("SPEE_DEBUG").is_some() {
        eprintln!("spee: {}", f());
    }
}

fn models() -> PathBuf {
    if let Some(d) = std::env::var_os("SPEE_MODELS") {
        return d.into();
    }
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models"))).unwrap_or("models".into())
}

/// A desktop setting, from the settings portal.
fn setting(c: &zbus::blocking::Connection, ns: &str, key: &str) -> Option<OwnedValue> {
    let p = zbus::blocking::Proxy::new(c, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings").ok()?;
    p.call("ReadOne", &(ns, key)).ok()
}

fn main() {
    let (tx, rx) = channel();
    let session = zbus::blocking::Connection::session().expect("Spee needs a desktop session");
    let reply = session.request_name_with_flags("org.spee.Spee", zbus::fdo::RequestNameFlags::DoNotQueue.into());
    if !matches!(reply, Ok(zbus::fdo::RequestNameReply::PrimaryOwner)) {
        eprintln!("Spee is already running.");
        return;
    }

    shortcut::register(&session);

    let (etx, erx) = channel();
    let (atx, arx) = channel();
    let dir = models();
    {
        let (dir, tx) = (dir.clone(), tx.clone());
        std::thread::spawn(move || engine::run(&dir, "en", erx, tx));
    }
    match std::fs::read(dir.join("silero_vad.onnx")).map_err(|e| e.to_string()).and_then(|b| tinyasr::Vad::from_onnx(&b).map_err(String::from)) {
        Ok(vad) => {
            let tx = tx.clone();
            std::thread::spawn(move || audio::run(vad, arx, etx, tx));
        }
        Err(e) => {
            eprintln!("Spee's speech model is damaged ({}: {e}). Install Spee again to fix it.", dir.display());
            return;
        }
    }

    // The strip first: starting X11 makes GNOME restart IBus.
    let mut strip = strip::Strip::new(tx.clone()).map_err(|e| debug(|| format!("no strip: {e}"))).ok();
    if let Some(s) = &mut strip {
        s.dark = setting(&session, "org.freedesktop.appearance", "color-scheme").and_then(|v| u32::try_from(v).ok()) == Some(1);
        let font = setting(&session, "org.gnome.desktop.interface", "font-name").and_then(|v| String::try_from(v).ok());
        if let Some(f) = font {
            s.family = f.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ').to_string();
        }
    }
    let mut clipboard = strip.as_ref().and_then(|s| s.clipboard().ok());
    let mut ime = ibus::Ibus::new(tx.clone());
    std::thread::spawn(move || {
        if let Err(e) = shortcut::run(&session, &tx) {
            eprintln!("Spee has no shortcut: {e}");
        }
    });

    let begin = Instant::now();
    let now = || begin.elapsed().as_secs_f64();
    let mut core = Core::new();
    let (mut id, mut pressed) = (0u64, 0.0);
    // The words shown last, for a field that gets the focus later.
    let mut live = String::new();
    loop {
        // Idle means asleep: no timer runs between dictations.
        let m = if core.idle() && core.view(now()) == View::Hidden {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_millis(40))
        };
        let ev = match m {
            Ok(Msg::Key(e)) => {
                if e == In::KeyDown && core.view(now()) == View::Hidden {
                    pressed = now();
                }
                Some(e)
            }
            Ok(Msg::Dictation(i, e)) if i == id => {
                if e == In::MicReady {
                    debug(|| format!("first sound {:.0} ms after the press", (now() - pressed) * 1e3));
                }
                Some(e)
            }
            Ok(Msg::Dictation(..)) => None,
            Ok(Msg::Level(l)) => {
                strip.iter_mut().for_each(|s| s.level(l));
                None
            }
            Ok(Msg::Shortcuts(keys)) => {
                match (keys, &mut strip) {
                    (Some(k), Some(s)) => s.keys = k,
                    (None, _) => eprintln!("Spee needs a shortcut to start."),
                    _ => {}
                }
                None
            }
            Ok(Msg::Focus(on)) => {
                debug(|| format!("focus {on}"));
                // Terminals lose and regain the focus when a shortcut is pressed, which looks just like switching apps.
                // Either way the words belong in the field that has the focus now.
                if on {
                    ime.show(&live);
                }
                None
            }
            Ok(Msg::Password) => Some(In::PasswordField),
            Ok(Msg::Typed) => {
                live.clear();
                Some(In::Typed)
            }
            Ok(Msg::Click(x)) => strip.as_ref().is_some_and(|s| s.is_cancel(x)).then_some(In::Cancel),
            Ok(Msg::Expose) => {
                strip.iter_mut().for_each(|s| s.expose());
                None
            }
            Ok(Msg::ClipboardWanted(e)) => {
                if let Some(Err(e)) = clipboard.as_ref().map(|c| c.answer(&e)) {
                    debug(|| format!("clipboard: {e}"));
                }
                None
            }
            Ok(Msg::ClipboardLost) => {
                clipboard.iter_mut().for_each(|c| c.lost());
                None
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut todo: Vec<Out> = ev.map_or(vec![], |e| core.handle(now(), e));
        todo.extend(core.handle(now(), In::Tick));
        let mut i = 0;
        while i < todo.len() {
            match &todo[i] {
                Out::Start => {
                    id += 1;
                    live.clear();
                    let _ = atx.send(audio::Cmd::Open(id));
                    let ok = ime.attach();
                    debug(|| format!("input method {ok} after {:.0} ms", (now() - pressed) * 1e3));
                }
                Out::RetryMic => drop(atx.send(audio::Cmd::Retry)),
                Out::Finish => {
                    pressed = now();
                    let _ = atx.send(audio::Cmd::Finish);
                }
                Out::Abort => {
                    live.clear();
                    let _ = atx.send(audio::Cmd::Abort);
                    ime.detach();
                }
                Out::Live { text, .. } => {
                    live.clone_from(text);
                    ime.show(text);
                }
                Out::Insert(t) => {
                    live.clear();
                    let ok = ime.insert(t);
                    if !ok && !clipboard.as_mut().is_some_and(|c| c.set(t.trim_end())) {
                        debug(|| "the clipboard did not take the text".into());
                    }
                    debug(|| format!("inserted {ok}, {:.0} ms after finishing", (now() - pressed) * 1e3));
                    ime.detach();
                    let more = core.handle(now(), In::Inserted(ok));
                    todo.extend(more);
                }
            }
            i += 1;
        }
        if let Some(s) = &mut strip {
            s.show(core.view(now()));
        }
    }
}
