//! The shortcut on Sway and Hyprland. Spee adds it to the running compositor, which then starts `spee --press` and
//! `spee --release`. Their configuration files are never touched, so the keys are added again after each reload.

use crate::keys::{Keys, ALT, CTRL, SHIFT, SUPER};
use crate::Msg;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Sway,
    Hyprland,
}

/// This compositor took no keys from us in either of its languages, so the user sets them there.
static REFUSES: AtomicBool = AtomicBool::new(false);

pub fn kind() -> Option<Kind> {
    std::env::var_os("WAYLAND_DISPLAY").filter(|_| !REFUSES.load(Relaxed))?;
    if std::env::var_os("SWAYSOCK").is_some() {
        Some(Kind::Sway)
    } else if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        Some(Kind::Hyprland)
    } else {
        None
    }
}

/// The keys the compositor has from us.
static BOUND: Mutex<Option<Keys>> = Mutex::new(None);

/// What the compositor starts, with the program's full path: its own search path may not know Spee.
fn command(what: &str) -> String {
    let exe = crate::install::root().map(|r| r.join("current/spee")).or(std::env::current_exe().ok()).unwrap_or("spee".into());
    format!("'{}' --{what}", exe.display())
}

fn mods(k: Keys, names: [&str; 4], between: &str) -> String {
    [SUPER, CTRL, ALT, SHIFT].iter().zip(names).filter(|(m, _)| k.mods & **m != 0).map(|(_, n)| n).collect::<Vec<_>>().join(between)
}

fn sway(words: &[&str]) -> bool {
    let r = Command::new("swaymsg").arg("-q").arg("--").args(words).stdin(Stdio::null()).status();
    crate::debug(|| format!("sway {}: {r:?}", words.join(" ")));
    r.is_ok_and(|s| s.success())
}

fn hyprland(words: &[&str]) -> Option<String> {
    let o = Command::new("hyprctl").args(words).stdin(Stdio::null()).output().ok()?;
    let said = String::from_utf8_lossy(&o.stdout).trim().to_string();
    crate::debug(|| format!("hyprland {}: {}", words.join(" "), said.chars().take(40).collect::<String>()));
    o.status.success().then_some(said)
}

/// Press, release and cancel: the keys with the compositor's own names, and what Spee is to be told.
fn three(k: Keys) -> [(Keys, &'static str); 3] {
    [(k, "press"), (k, "release"), (k.cancel(), "cancel")]
}

fn bind(kind: Kind, k: Keys) -> bool {
    three(k).into_iter().all(|(k, what)| match kind {
        Kind::Sway => {
            let keys = [mods(k, ["Mod4", "Ctrl", "Mod1", "Shift"], "+"), k.x_name()].join("+");
            // No repeats: every one would start a program.
            let flag = if what == "release" { "--release" } else { "--no-repeat" };
            sway(&["bindsym", flag, keys.trim_start_matches('+'), "exec", &command(what)])
        }
        Kind::Hyprland => {
            // Newer versions are told in Lua and hand out something to remove the keys with; older ones have keywords.
            let keys = [mods(k, ["SUPER", "CTRL", "ALT", "SHIFT"], " + "), k.x_name()].join(" + ");
            let lua = format!(
                "spee_keys = spee_keys or {{}}; table.insert(spee_keys, hl.bind([[{}]], hl.dsp.exec_cmd([[{}]]){}))",
                keys.trim_start_matches(" + "),
                command(what),
                if what == "release" { ", { release = true }" } else { "" }
            );
            let bind = if what == "release" { "bindr" } else { "bind" };
            let line = format!("{},{},exec,{}", mods(k, ["SUPER", "CTRL", "ALT", "SHIFT"], " "), k.x_name(), command(what));
            hyprland(&["eval", &lua]).is_some_and(|s| fine(&s)) || hyprland(&["keyword", bind, &line]).is_some_and(|s| s == "ok")
        }
    })
}

/// Whether Hyprland's answer to a line of Lua is no complaint.
fn fine(said: &str) -> bool {
    let said = said.to_lowercase();
    !["error", "unknown", "invalid", "fail"].iter().any(|w| said.contains(w))
}

fn unbind(kind: Kind, k: Keys) {
    if kind == Kind::Hyprland {
        hyprland(&["eval", "for _, k in ipairs(spee_keys or {}) do k:remove() end; spee_keys = nil"]);
    }
    for (k, what) in three(k) {
        match kind {
            Kind::Sway => {
                let keys = [mods(k, ["Mod4", "Ctrl", "Mod1", "Shift"], "+"), k.x_name()].join("+");
                let keys = keys.trim_start_matches('+');
                if what == "release" { sway(&["unbindsym", "--release", keys]) } else { sway(&["unbindsym", keys]) };
            }
            // One line removes press and release.
            Kind::Hyprland if what != "release" => {
                hyprland(&["keyword", "unbind", &format!("{},{}", mods(k, ["SUPER", "CTRL", "ALT", "SHIFT"], " "), k.x_name())]);
            }
            Kind::Hyprland => {}
        }
    }
}

/// Whether the user's own configuration already uses these keys. Only Hyprland tells.
fn taken(kind: Kind, k: Keys) -> bool {
    if kind != Kind::Hyprland {
        return false;
    }
    let Some(all) = hyprland(&["binds", "-j"]) else { return false };
    let value = |bind: &str, name: &str| bind.split(&format!("\"{name}\":")).nth(1).map(|v| v.split([',', '\n', '}']).next().unwrap_or("").trim().trim_matches('"').to_lowercase());
    all.split('{').any(|b| value(b, "modmask") == Some(k.mods.to_string()) && value(b, "key") == Some(k.x_name().to_lowercase()) && !b.contains("spee"))
}

/// Uses these keys in place of the ones before. None if the compositor refuses or the user has them for something else.
pub fn change(k: Keys) -> Option<(String, String)> {
    let kind = kind()?;
    let mut now = BOUND.lock().unwrap();
    if taken(kind, k) {
        return None;
    }
    if let Some(old) = now.take() {
        unbind(kind, old);
    }
    if !bind(kind, k) {
        unbind(kind, k);
        return None;
    }
    *now = Some(k);
    Some((k.name(), k.cancel().name()))
}

/// Gives the keys back when Spee ends: nothing would answer them.
pub fn release() {
    if let (Some(kind), Some(k)) = (kind(), BOUND.lock().unwrap().take()) {
        unbind(kind, k);
    }
}

/// Adds the saved keys, then adds them again after each reload, until the compositor ends.
pub fn run(tx: &Sender<Msg>, kind: Kind) {
    let names = change(Keys::saved());
    if names.is_none() && !taken(kind, Keys::saved()) {
        REFUSES.store(true, Relaxed);
        return crate::oldkeys::leave_to_user(tx);
    }
    let _ = tx.send(Msg::Shortcuts(names));
    let again = || {
        // The compositor is still reading its configuration.
        std::thread::sleep(Duration::from_millis(300));
        if let Some(k) = *BOUND.lock().unwrap() {
            bind(kind, k);
        }
    };
    match kind {
        Kind::Sway => {
            let events = Command::new("swaymsg").args(["-t", "subscribe", "-m", "[\"workspace\"]"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
            let Ok(mut events) = events else { return };
            let lines = BufReader::new(events.stdout.take().expect("asked for")).lines();
            lines.map_while(Result::ok).filter(|l| l.contains("\"reload\"")).for_each(|_| again());
            let _ = events.wait();
        }
        Kind::Hyprland => {
            let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
            let its = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default();
            let Ok(events) = std::os::unix::net::UnixStream::connect(format!("{dir}/hypr/{its}/.socket2.sock")) else { return };
            BufReader::new(events).lines().map_while(Result::ok).filter(|l| l.starts_with("configreloaded")).for_each(|_| again());
        }
    }
}
