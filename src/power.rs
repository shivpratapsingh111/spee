//! Suspend and screen lock. A running dictation ends at once, and suspend waits for it for a moment.

use crate::{core::In, Msg};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::{message::Type, zvariant::OwnedFd, MatchRule};

/// Asleep and locked.
type Away = Arc<Mutex<[bool; 2]>>;

/// Follows a signal that carries one yes or no.
fn follow(c: &Connection, member: &'static str, i: usize, away: &Away, tx: &Sender<Msg>) -> zbus::Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).member(member)?.build();
    let signals = MessageIterator::for_match_rule(rule, c, None)?;
    let (away, tx) = (away.clone(), tx.clone());
    std::thread::spawn(move || {
        for on in signals.flatten().filter_map(|m| m.body().deserialize::<bool>().ok()) {
            let mut a = away.lock().unwrap();
            let before = a.contains(&true);
            a[i] = on;
            let after = a.contains(&true);
            if before != after {
                crate::debug(|| format!("away: {after}"));
                let _ = tx.send(Msg::key(if after { In::Leaving } else { In::Back }));
            }
        }
    });
    Ok(())
}

/// Starts watching. Send true when a dictation starts and false when it has ended.
pub fn watch(session: &Connection, tx: &Sender<Msg>) -> Sender<bool> {
    let away = Away::default();
    // GNOME and KDE name the interface differently but the signal alike.
    let _ = follow(session, "ActiveChanged", 1, &away, tx);
    let (busy, rx) = channel::<bool>();
    let tx = tx.clone();
    std::thread::spawn(move || {
        let Ok(c) = Connection::system() else { return };
        let _ = follow(&c, "PrepareForSleep", 0, &away, &tx);
        let Ok(p) = Proxy::new(&c, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager") else { return };
        // While this is open the system waits before it sleeps, up to its own limit.
        let mut wait: Option<OwnedFd> = None;
        for on in rx {
            if !on {
                wait = None;
            } else if wait.is_none() {
                wait = p.call("Inhibit", &("sleep", "Spee", "Finishing the dictation", "delay")).ok();
            }
        }
    });
    busy
}
