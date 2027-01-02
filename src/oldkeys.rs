//! The shortcut on desktops without the shortcut portal: a key grab on X11, and a GNOME custom shortcut on Wayland.
//! Where nothing lets Spee have keys of its own, the user gives a key to `spee --toggle` in the desktop's settings.

use crate::keys::{Keys, ALT, CTRL, SHIFT, SUPER};
use crate::{core::In, Msg};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::*, Event};
use x11rb::rust_connection::RustConnection;

type R<T> = Result<T, Box<dyn std::error::Error>>;
/// Our hold on the keys, for as long as this X server lives.
struct Hold {
    x: RustConnection,
    root: Window,
    keys: Mutex<Option<Keys>>,
}
static HOLD: Mutex<Option<Arc<Hold>>> = Mutex::new(None);

/// Caps Lock and Num Lock count as modifiers here.
const LOCKS: [u16; 4] = [0, 2, 16, 18];

impl Hold {
    fn code(&self, k: Keys) -> R<u8> {
        let (min, max) = (self.x.setup().min_keycode, self.x.setup().max_keycode);
        let map = self.x.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let at = map.keysyms.iter().position(|s| *s == k.sym).map(|i| min + (i / map.keysyms_per_keycode as usize) as u8);
        // On layouts without a z, the key at its usual place.
        at.or((k == Keys::USUAL).then_some(52)).ok_or("no such key".into())
    }

    fn grab(&self, k: Keys) -> R<()> {
        let code = self.code(k)?;
        for lock in LOCKS {
            self.x.grab_key(false, self.root, (k.mods | lock).into(), code, GrabMode::ASYNC, GrabMode::ASYNC)?.check()?;
        }
        Ok(())
    }

    fn release(&self, k: Keys) {
        let Ok(code) = self.code(k) else { return };
        for lock in LOCKS {
            let _ = self.x.ungrab_key(code, self.root, (k.mods | lock).into());
        }
        let _ = self.x.flush();
    }

    /// Takes these keys in place of the old ones. If another program has them, the old ones stay.
    fn take(&self, k: Keys) -> R<(String, String)> {
        let mut now = self.keys.lock().unwrap();
        let old: Vec<Keys> = now.iter().flat_map(|o| [*o, o.cancel()]).collect();
        if let Err(e) = self.grab(k) {
            if !old.contains(&k) {
                self.release(k);
            }
            return Err(e);
        }
        // Nice to have: there is also the cross.
        let cancel = self.grab(k.cancel()).is_ok();
        old.iter().filter(|o| ![k, k.cancel()].contains(o)).for_each(|o| self.release(*o));
        *now = Some(k);
        Ok((k.name(), if cancel { k.cancel().name() } else { String::new() }))
    }
}

/// Grabs the keys and reports them. Returns only on failure.
pub fn grab(tx: &Sender<Msg>) -> R<()> {
    let (x, n) = x11rb::connect(None)?;
    let root = x.setup().roots[n].root;
    let hold = Arc::new(Hold { x, root, keys: Mutex::new(None) });
    let mut names = hold.take(Keys::saved());
    // A copy of Spee that was just replaced may still be letting go.
    for _ in 0..3 {
        if names.is_err() {
            std::thread::sleep(Duration::from_millis(300));
            names = hold.take(Keys::saved());
        }
    }
    if let Err(e) = &names {
        crate::debug(|| format!("the shortcut is taken: {e}"));
    }
    // Even without keys: the user can choose others.
    *HOLD.lock().unwrap() = Some(hold.clone());
    let _ = tx.send(Msg::Shortcuts(names.ok()));
    let mut next = None;
    loop {
        let e = match next.take() {
            Some(e) => e,
            None => hold.x.wait_for_event()?,
        };
        let m = match e {
            Event::KeyPress(k) => {
                let main = hold.keys.lock().unwrap().map_or(0, |k| k.mods);
                if u16::from(k.state) & (SHIFT | CTRL | ALT | SUPER) == main { In::KeyDown } else { In::Cancel }
            }
            Event::KeyRelease(k) => {
                // A held key repeats as release and press at the same moment.
                std::thread::sleep(Duration::from_millis(4));
                next = hold.x.poll_for_event()?;
                if matches!(&next, Some(Event::KeyPress(p)) if p.detail == k.detail && p.time.wrapping_sub(k.time) < 3) {
                    continue;
                }
                In::KeyUp
            }
            _ => continue,
        };
        tx.send(Msg::key(m))?;
    }
}

/// Whether Spee holds the keys itself, so nobody has to be asked for others.
pub fn holding() -> bool {
    HOLD.lock().unwrap().is_some() || crate::tiling::kind().is_some()
}

/// Changes the keys. None if another program has them.
pub fn change(k: Keys) -> Option<(String, String)> {
    let names = match HOLD.lock().unwrap().clone() {
        Some(hold) => hold.take(k).map_err(|e| crate::debug(|| format!("shortcut {}: {e}", k.name()))).ok()?,
        None => crate::tiling::change(k)?,
    };
    k.save();
    Some(names)
}

/// This desktop gives programs no keys of their own.
static BY_HAND: AtomicBool = AtomicBool::new(false);

pub fn by_hand() -> bool {
    BY_HAND.load(Relaxed)
}

/// What the keys are called where the user set them in the desktop: Spee never learns which they are.
pub const YOURS: &str = "your key";

fn used() -> Option<std::path::PathBuf> {
    Some(crate::state_dir()?.join("own-key"))
}

/// The desktop has no way to give Spee keys. Reports whether the user has given a key to `spee --toggle` before.
pub fn leave_to_user(tx: &Sender<Msg>) {
    BY_HAND.store(true, Relaxed);
    let known = used().is_some_and(|f| f.exists());
    let _ = tx.send(Msg::Shortcuts(known.then(|| (YOURS.to_string(), String::new()))));
}

/// A press arrived from the command line: on a desktop without keys for programs, the user's own key works.
pub fn told(tx: &Sender<Msg>) {
    let Some(f) = used().filter(|f| by_hand() && !f.exists()) else { return };
    if std::fs::create_dir_all(f.parent().expect("has a folder")).and_then(|_| std::fs::write(f, "")).is_ok() {
        let _ = tx.send(Msg::Shortcuts(Some((YOURS.to_string(), String::new()))));
    }
}

const LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const AT: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spee";

fn gsettings(args: &[&str]) -> Option<String> {
    let o = Command::new("gsettings").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub fn is_gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME"))
}

/// Adds two GNOME custom shortcuts. They only report a press, so there is no holding.
pub fn gnome(tx: &Sender<Msg>, keys: Keys) -> bool {
    if !is_gnome() {
        return false;
    }
    let Some(list) = gsettings(&["get", LIST, "custom-keybindings"]) else { return false };
    let Ok(me) = std::env::current_exe() else { return false };
    let mut paths: Vec<&str> = list.split('\'').filter(|p| p.starts_with('/') && !p.starts_with(AT)).collect();
    let ours = [("", "Start or stop dictation", keys.gnome(), "--toggle"), ("-cancel", "Cancel dictation", keys.cancel().gnome(), "--cancel")]
        .map(|(n, name, keys, arg)| (format!("{AT}{n}/"), name, keys, format!("'{}' {arg}", me.display())));
    for (path, name, keys, command) in &ours {
        let at = format!("{LIST}.custom-keybinding:{path}");
        for (k, v) in [("name", *name), ("binding", keys.as_str()), ("command", command.as_str())] {
            if gsettings(&["set", &at, k, &format!("{v:?}")]).is_none() {
                return false;
            }
        }
        paths.push(path);
    }
    let ok = gsettings(&["set", LIST, "custom-keybindings", &format!("{paths:?}").replace('"', "'")]).is_some();
    if ok {
        keys.save();
        let _ = tx.send(Msg::Shortcuts(Some((keys.name(), keys.cancel().name()))));
    }
    ok
}

/// Removes them again.
pub fn remove_gnome() {
    if !is_gnome() {
        return;
    }
    let Some(list) = gsettings(&["get", LIST, "custom-keybindings"]) else { return };
    if !list.contains(AT) {
        return;
    }
    let paths: Vec<&str> = list.split('\'').filter(|p| p.starts_with('/') && !p.starts_with(AT)).collect();
    gsettings(&["set", LIST, "custom-keybindings", &if paths.is_empty() { "[]".into() } else { format!("{paths:?}").replace('"', "'") }]);
    for n in ["", "-cancel"] {
        gsettings(&["reset-recursively", &format!("{LIST}.custom-keybinding:{AT}{n}/")]);
    }
}
