//! The global shortcut, through the desktop's shortcut portal.

use crate::{core::In, Msg};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

pub const PORTAL: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.portal.GlobalShortcuts";

pub type Opts<'a> = HashMap<&'a str, Value<'a>>;
pub type Answer = HashMap<String, OwnedValue>;

/// Portal calls answer later, with a signal on a request object whose path is known in advance.
pub fn request(c: &Connection, token: &str, call: impl FnOnce() -> zbus::Result<()>) -> zbus::Result<Answer> {
    let me = c.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let p = Proxy::new(c, PORTAL, format!("{PATH}/request/{me}/{token}"), "org.freedesktop.portal.Request")?;
    let mut answers = p.receive_signal("Response")?;
    call()?;
    let m = answers.next().ok_or(zbus::Error::InvalidReply)?;
    // GNOME answers 2 even when it worked, so the content decides.
    let (_, a): (u32, Answer) = m.body().deserialize()?;
    Ok(a)
}

/// Tells the portal who we are. It must be the first portal call, and needs our .desktop file to be installed.
pub fn register(c: &Connection) {
    let r = Proxy::new(c, PORTAL, PATH, "org.freedesktop.host.portal.Registry").and_then(|p| p.call_method("Register", &("org.spee.Spee", Opts::new())));
    crate::debug(|| format!("portal: registered {:?}", r.map(drop)));
}

/// Asks the desktop for the shortcuts, then reports every press. Returns when the user declined, or when the portal is
/// gone. `n` makes the names of repeated requests unique.
pub fn run(c: &Connection, tx: &Sender<Msg>, n: u32) -> zbus::Result<()> {
    let p = Proxy::new(c, PORTAL, PATH, IFACE)?;
    let events = p.receive_all_signals()?;
    let (t1, t2, name_) = (format!("spee{n}a"), format!("spee{n}b"), format!("spee{n}"));
    let opts = Opts::from([("handle_token", t1.as_str().into()), ("session_handle_token", name_.as_str().into())]);
    let a = request(c, &t1, || p.call_method("CreateSession", &(opts,)).map(drop))?;
    let session: String = a.get("session_handle").and_then(|v| v.try_clone().ok()?.try_into().ok()).ok_or(zbus::Error::InvalidReply)?;
    let session = ObjectPath::try_from(session)?;

    let key = |d: &'static str, k: &'static str| Opts::from([("description", d.into()), ("preferred_trigger", k.into())]);
    let keys = vec![
        ("dictate", key("Start or stop dictation", "LOGO+z")),
        ("cancel", key("Cancel dictation", "LOGO+SHIFT+z")),
    ];
    let opts = Opts::from([("handle_token", t2.as_str().into())]);
    let a = request(c, &t2, || p.call_method("BindShortcuts", &(&session, keys, "", opts)).map(drop))?;
    let bound: Vec<(String, Answer)> = a.get("shortcuts").and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default();
    let name = |id: &str| -> Option<String> {
        let (_, a) = bound.iter().find(|(i, _)| i == id)?;
        a.get("trigger_description")?.try_clone().ok()?.try_into().ok()
    };
    crate::debug(|| format!("shortcuts: {:?} {:?}", name("dictate"), name("cancel")));
    let declined = name("dictate").is_none();
    let _ = tx.send(Msg::Shortcuts(name("dictate").map(|d| (pretty(&d), pretty(&name("cancel").unwrap_or_default())))));

    if declined {
        return Ok(());
    }

    for m in events {
        let h = m.header();
        let down = match h.member().map(|m| m.as_str()) {
            Some("Activated") => true,
            Some("Deactivated") => false,
            _ => continue,
        };
        let (_, id, _, _): (OwnedObjectPath, String, u64, Answer) = m.body().deserialize()?;
        let e = match (id.as_str(), down) {
            ("dictate", true) => In::KeyDown,
            ("dictate", false) => In::KeyUp,
            ("cancel", true) => In::Cancel,
            _ => continue,
        };
        if tx.send(Msg::Key(e)).is_err() {
            break;
        }
    }
    Ok(())
}

/// Desktops describe shortcuts differently: "Press <Shift><Super>z", "Meta+Shift+Z".
fn pretty(s: &str) -> String {
    let s = &s[s.find('<').unwrap_or(0)..];
    let s = s.replace('<', "").replace('>', "+").replace("Meta", "Super").replace("Control", "Ctrl");
    let mut parts: Vec<&str> = s.split('+').filter(|p| !p.is_empty()).collect();
    let Some(key) = parts.pop() else { return s };
    parts.sort_by_key(|p| ["Super", "Ctrl", "Alt", "Shift"].iter().position(|m| m == p));
    let key = if key.chars().count() == 1 { key.to_uppercase() } else { key.to_string() };
    parts.into_iter().map(|p| format!("{p}+")).collect::<String>() + &key
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(super::pretty("Press <Super>z"), "Super+Z");
        assert_eq!(super::pretty("Press <Shift><Super>z"), "Super+Shift+Z");
        assert_eq!(super::pretty("Meta+Shift+Z"), "Super+Shift+Z");
        assert_eq!(super::pretty("F8"), "F8");
    }
}
