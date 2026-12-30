//! Pressing the paste keys through the desktop's "remote control" permission. Only for Wayland desktops where Spee
//! cannot be the input method. The user is asked once; the desktop's token makes later uses silent.

use crate::shortcut::{request, Opts, PATH, PORTAL};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::ObjectPath;

const IFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const KEYBOARD: u32 = 1;
const UNTIL_REVOKED: u32 = 2;
static COUNT: AtomicU32 = AtomicU32::new(1);

#[derive(Clone)]
pub struct Remote {
    c: Connection,
    token: PathBuf,
    asked: Arc<AtomicU32>,
    /// A request is waiting for the desktop, perhaps with a question on the screen.
    waiting: Arc<AtomicBool>,
}

/// An open session. The desktop shows an indicator while it exists, so it is closed right after the paste.
pub struct Keys {
    c: Connection,
    session: ObjectPath<'static>,
}

impl Remote {
    pub fn new(c: Connection) -> Option<Remote> {
        Some(Remote { c, token: crate::state_dir()?.join("paste-permission"), asked: Arc::default(), waiting: Arc::default() })
    }

    pub fn allowed(&self) -> bool {
        self.token.exists()
    }

    /// Shows the desktop's question, at most once per start, without waiting for the answer.
    pub fn ask(&self) {
        if self.asked.swap(1, Relaxed) == 0 {
            let r = self.clone();
            std::thread::spawn(move || {
                let k = r.open();
                crate::debug(|| format!("paste permission: {:?}", k.as_ref().map(drop)));
            });
        }
    }

    /// Opens a session, but waits for it no longer than `most`. One that comes later is closed again at once.
    pub fn open_within(&self, most: Duration) -> zbus::Result<Keys> {
        if self.waiting.swap(true, Relaxed) {
            return Err(zbus::Error::Failure("still waiting for the desktop".into()));
        }
        let (r, (tx, rx)) = (self.clone(), channel());
        std::thread::spawn(move || {
            let k = r.open();
            r.waiting.store(false, Relaxed);
            let _ = tx.send(k);
        });
        rx.recv_timeout(most).unwrap_or_else(|_| Err(zbus::Error::Failure("the desktop did not answer".into())))
    }

    fn open(&self) -> zbus::Result<Keys> {
        let n = COUNT.fetch_add(1, Relaxed);
        let (t1, t2, t3, s) = (format!("paste{n}a"), format!("paste{n}b"), format!("paste{n}c"), format!("paste{n}"));
        let p = Proxy::new(&self.c, PORTAL, PATH, IFACE)?;
        let o = Opts::from([("handle_token", t1.as_str().into()), ("session_handle_token", s.as_str().into())]);
        let a = request(&self.c, &t1, || p.call_method("CreateSession", &(o,)).map(drop))?;
        let h: String = a.get("session_handle").and_then(|v| v.try_clone().ok()?.try_into().ok()).ok_or(zbus::Error::InvalidReply)?;
        let keys = Keys { c: self.c.clone(), session: ObjectPath::try_from(h)? };

        let token = std::fs::read_to_string(&self.token).unwrap_or_default();
        let mut o = Opts::from([("handle_token", t2.as_str().into()), ("types", KEYBOARD.into()), ("persist_mode", UNTIL_REVOKED.into())]);
        if !token.is_empty() {
            o.insert("restore_token", token.as_str().into());
        }
        request(&self.c, &t2, || p.call_method("SelectDevices", &(&keys.session, o)).map(drop))?;
        let o = Opts::from([("handle_token", t3.as_str().into())]);
        let a = request(&self.c, &t3, || p.call_method("Start", &(&keys.session, "", o)).map(drop))?;
        let devices: u32 = a.get("devices").and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or(0);
        if devices & KEYBOARD == 0 {
            let _ = std::fs::remove_file(&self.token);
            return Err(zbus::Error::Failure("declined".into()));
        }
        // Every token works once; the next one comes with the answer.
        let token: String = a.get("restore_token").and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default();
        if let Some(d) = self.token.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if token.is_empty() {
            let _ = std::fs::remove_file(&self.token);
        } else {
            let _ = std::fs::write(&self.token, token);
        }
        Ok(keys)
    }
}

impl Keys {
    /// Presses keys by their Linux key codes, and releases them in reverse order.
    pub fn press(&self, codes: &[i32]) -> zbus::Result<()> {
        let p = Proxy::new(&self.c, PORTAL, PATH, IFACE)?;
        for (c, down) in codes.iter().map(|c| (c, 1u32)).chain(codes.iter().rev().map(|c| (c, 0))) {
            p.call_method("NotifyKeyboardKeycode", &(&self.session, Opts::new(), *c, down))?;
            std::thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let _ = Proxy::new(&self.c, PORTAL, self.session.clone(), "org.freedesktop.portal.Session").and_then(|p| p.call_method("Close", &()).map(drop));
    }
}
