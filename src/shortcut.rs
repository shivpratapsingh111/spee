//! The global shortcut, through the desktop's shortcut portal.

use crate::{core::In, keys::Keys, Msg};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

pub const PORTAL: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
const OTHER: &str = "OtherKeys";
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

pub enum End {
    Declined,
    /// The user wants other keys.
    Changed,
    /// The portal ended or closed our session.
    Lost,
}

/// Asks the desktop for the shortcuts, then reports every press until the user declined or the portal is gone. `n`
/// makes the names of repeated requests unique.
pub fn run(c: &Connection, tx: &Sender<Msg>, n: u32, want: Keys) -> zbus::Result<End> {
    let p = Proxy::new(c, PORTAL, PATH, IFACE)?;
    // One stream for everything, so a portal that ends is noticed in the right order.
    let bus = zbus::blocking::fdo::DBusProxy::new(c)?;
    for rule in [
        format!("type='signal',interface='{IFACE}'"),
        "type='signal',interface='org.freedesktop.portal.Session',member='Closed'".into(),
        format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{PORTAL}'"),
    ] {
        bus.add_match_rule(rule.as_str().try_into()?)?;
    }
    let owner = || bus.get_name_owner(PORTAL.try_into().expect("a valid name")).ok();
    let before = owner();
    let (t1, t2, name_) = (format!("spee{n}a"), format!("spee{n}b"), format!("spee{n}"));
    let opts = Opts::from([("handle_token", t1.as_str().into()), ("session_handle_token", name_.as_str().into())]);
    let a = request(c, &t1, || p.call_method("CreateSession", &(opts,)).map(drop))?;
    let session: String = a.get("session_handle").and_then(|v| v.try_clone().ok()?.try_into().ok()).ok_or(zbus::Error::InvalidReply)?;
    let session = ObjectPath::try_from(session)?;

    // Desktops remember the keys of a name and then ignore what we would like, so other keys need another name.
    let ids = match want {
        Keys::USUAL => ("dictate".to_string(), "cancel".to_string()),
        k => (format!("dictate-{}-{}", k.mods, k.sym), format!("cancel-{}-{}", k.mods, k.sym)),
    };
    let triggers = (want.portal(), want.cancel().portal());
    let key = |d: &'static str, k: &str| Opts::from([("description", d.into()), ("preferred_trigger", k.to_string().into())]);
    let keys = vec![
        (ids.0.as_str(), key("Start or stop dictation", &triggers.0)),
        (ids.1.as_str(), key("Cancel dictation", &triggers.1)),
    ];
    let opts = Opts::from([("handle_token", t2.as_str().into())]);
    let a = request(c, &t2, || p.call_method("BindShortcuts", &(&session, keys, "", opts)).map(drop))?;
    let names = |bound: &[(String, Answer)]| {
        let name = |id: &str| -> Option<String> {
            let (_, a) = bound.iter().find(|(i, _)| i == id)?;
            a.get("trigger_description")?.try_clone().ok()?.try_into().ok()
        };
        crate::debug(|| format!("shortcuts: {:?} {:?}", name(&ids.0), name(&ids.1)));
        // KDE names no keys if another program has them.
        name(&ids.0).filter(|d| !d.is_empty()).map(|d| (pretty(&d), pretty(&name(&ids.1).unwrap_or_default())))
    };
    let bound: Vec<(String, Answer)> = a.get("shortcuts").and_then(|v| v.try_clone().ok()?.try_into().ok()).unwrap_or_default();
    let close = || c.call_method(Some(PORTAL), &session, Some("org.freedesktop.portal.Session"), "Close", &());
    let Some(got) = names(&bound) else {
        let _ = close();
        return Ok(End::Declined);
    };
    want.save();
    let _ = tx.send(Msg::Shortcuts(Some(got)));

    let messages = zbus::blocking::MessageIterator::from(c);
    // Replaced while we were asking, so its successor has never heard of our session.
    if before.is_some() && owner() != before {
        return Ok(End::Lost);
    }
    for m in messages {
        let m = m?;
        let h = m.header();
        let down = match h.member().map(|m| m.as_str()) {
            Some("Activated") => true,
            Some("Deactivated") => false,
            Some("NameOwnerChanged") if m.body().deserialize::<(&str, &str, &str)>().is_ok_and(|(n, old, _)| n == PORTAL && !old.is_empty()) => return Ok(End::Lost),
            Some("Closed") if h.path().is_some_and(|p| p.as_str() == session.as_str()) => return Ok(End::Lost),
            Some("ShortcutsChanged") => {
                // Changed in the desktop's settings.
                if let Some(k) = m.body().deserialize::<(OwnedObjectPath, Vec<(String, Answer)>)>().ok().and_then(|(_, b)| names(&b)) {
                    let _ = tx.send(Msg::Shortcuts(Some(k)));
                }
                continue;
            }
            Some(OTHER) => {
                let _ = close();
                return Ok(End::Changed);
            }
            _ => continue,
        };
        let (_, id, _, _): (OwnedObjectPath, String, u64, Answer) = m.body().deserialize()?;
        let e = match down {
            true if id == ids.0 => In::KeyDown,
            false if id == ids.0 => In::KeyUp,
            true if id == ids.1 => In::Cancel,
            _ => continue,
        };
        if tx.send(Msg::key(e)).is_err() {
            break;
        }
    }
    Ok(End::Lost)
}

/// The user wants other keys: ends `run`, by a message to ourselves.
pub fn other(c: &Connection) {
    let _ = c.emit_signal(c.unique_name(), crate::PATH, crate::NAME, OTHER, &());
}

/// Waits until the same portal has been there for three seconds, but no longer than half a minute.
pub fn settle(c: &Connection) {
    let Ok(bus) = zbus::blocking::fdo::DBusProxy::new(c) else { return };
    let owner = || bus.get_name_owner(PORTAL.try_into().expect("a valid name")).ok();
    let (mut last, mut same) = (owner(), 0);
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let now = owner();
        same = if now.is_some() && now == last { same + 1 } else { 0 };
        last = now;
        if same >= 6 {
            break;
        }
    }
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
