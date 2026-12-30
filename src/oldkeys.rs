//! The shortcut on desktops without the shortcut portal: a key grab on X11, and a GNOME custom shortcut on Wayland.

use crate::{core::In, Msg};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::*, Event};

type R<T> = Result<T, Box<dyn std::error::Error>>;
const NAMES: (&str, &str) = ("Super+Z", "Super+Shift+Z");

/// Grabs the keys and reports them. Returns only on failure.
pub fn grab(tx: &Sender<Msg>) -> R<()> {
    let (x, n) = x11rb::connect(None)?;
    let root = x.setup().roots[n].root;
    let (min, max) = (x.setup().min_keycode, x.setup().max_keycode);
    let map = x.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    // The key that types z; on layouts without one, the key at its usual place.
    let z = map.keysyms.iter().position(|s| *s == 0x7a).map_or(52, |i| min + (i / map.keysyms_per_keycode as usize) as u8);
    let (sup, shift) = (ModMask::M4, ModMask::SHIFT);
    // Caps Lock and Num Lock count as modifiers here.
    for lock in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
        for m in [sup | lock, sup | shift | lock] {
            x.grab_key(false, root, m, z, GrabMode::ASYNC, GrabMode::ASYNC)?.check()?;
        }
    }
    let _ = tx.send(Msg::Shortcuts(Some((NAMES.0.into(), NAMES.1.into()))));
    let mut next = None;
    loop {
        let e = match next.take() {
            Some(e) => e,
            None => x.wait_for_event()?,
        };
        let m = match e {
            Event::KeyPress(k) if u16::from(k.state) & u16::from(shift) != 0 => In::Cancel,
            Event::KeyPress(_) => In::KeyDown,
            Event::KeyRelease(k) => {
                // A held key repeats as release and press at the same moment.
                std::thread::sleep(Duration::from_millis(4));
                next = x.poll_for_event()?;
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

const LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const AT: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spee";

fn gsettings(args: &[&str]) -> Option<String> {
    let o = Command::new("gsettings").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Adds two GNOME custom shortcuts. They only report a press, so there is no holding.
pub fn gnome(tx: &Sender<Msg>) -> bool {
    if !std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME")) {
        return false;
    }
    let Some(list) = gsettings(&["get", LIST, "custom-keybindings"]) else { return false };
    let Ok(me) = std::env::current_exe() else { return false };
    let mut paths: Vec<&str> = list.split('\'').filter(|p| p.starts_with('/') && !p.starts_with(AT)).collect();
    let ours = [("", "Start or stop dictation", "<Super>z", "--toggle"), ("-cancel", "Cancel dictation", "<Super><Shift>z", "--cancel")]
        .map(|(n, name, keys, arg)| (format!("{AT}{n}/"), name, keys, format!("'{}' {arg}", me.display())));
    for (path, name, keys, command) in &ours {
        let at = format!("{LIST}.custom-keybinding:{path}");
        for (k, v) in [("name", *name), ("binding", *keys), ("command", command.as_str())] {
            if gsettings(&["set", &at, k, &format!("{v:?}")]).is_none() {
                return false;
            }
        }
        paths.push(path);
    }
    let ok = gsettings(&["set", LIST, "custom-keybindings", &format!("{paths:?}").replace('"', "'")]).is_some();
    if ok {
        let _ = tx.send(Msg::Shortcuts(Some((NAMES.0.into(), NAMES.1.into()))));
    }
    ok
}

/// Removes them again.
pub fn remove_gnome() {
    if !std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME")) {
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
