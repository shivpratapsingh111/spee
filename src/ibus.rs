//! Text in the app's own field, as an IBus input method. Spee registers itself while running and is the active input
//! method only while dictating.

use crate::{core::close, Msg};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::blocking::{connection::Builder, Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedValue, Structure, Value};

const NAME: &str = "org.spee.Spee";
const ENGINE: &str = "spee";
const ENGINE_PATH: &str = "/org/spee/Engine";
const ENGINE_IFACE: &str = "org.freedesktop.IBus.Engine";
const CAN_PREEDIT: u32 = 1;
const PASSWORD: u32 = 8;
const PIN: u32 = 9;
const TERMINAL: u32 = 10;
/// An app that shows provisional words moves its text cursor within this time.
const UNSEEN: Duration = Duration::from_millis(700);

#[derive(Default)]
struct Field {
    focused: bool,
    /// The app reported a text cursor, so there is a real text field.
    cursor: bool,
    caps: u32,
    purpose: u32,
    /// Provisional text now in the field.
    shown: String,
    /// Taken out of the field while Alt or Super is down, so switching windows leaves nothing behind.
    lifted: bool,
    /// Text that became permanent because the user typed, until the main thread has heard of it.
    typed: Option<String>,
    /// Since when provisional words are out without the text cursor having moved.
    unseen: Option<Instant>,
}
type Shared = Arc<Mutex<Field>>;

type Dict = HashMap<String, Value<'static>>;

fn text(s: &str, underline: bool) -> Value<'static> {
    let n = s.chars().count() as u32;
    let mut attrs: Vec<Value> = vec![];
    if underline {
        attrs.push(Structure::from(("IBusAttribute", Dict::new(), 1u32, 1u32, 0u32, n)).into());
    }
    let list: Value = Structure::from(("IBusAttrList", Dict::new(), attrs)).into();
    Structure::from(("IBusText", Dict::new(), s.to_string(), list)).into()
}

fn component() -> Value<'static> {
    let e = "";
    let engine: Value = Structure::from((
        "IBusEngineDesc", Dict::new(), ENGINE, "Spee", "Dictation", "en", "Apache-2.0", e, e, "default", 0u32,
    ))
    .into();
    // A tuple this long has no conversion, so the trailing empty strings are added one by one.
    let Value::Structure(s) = engine else { unreachable!() };
    let mut b = zbus::zvariant::StructureBuilder::new();
    for f in s.into_fields() {
        b = b.append_field(f);
    }
    for _ in 0..8 {
        b = b.add_field(e);
    }
    let engine: Value = b.build().expect("valid structure").into();
    let none: Vec<Value> = vec![];
    Structure::from((
        "IBusComponent", Dict::new(), NAME, "Spee", env!("CARGO_PKG_VERSION"), "Apache-2.0", e, e, e, ENGINE, none, vec![engine],
    ))
    .into()
}

struct Factory;
#[zbus::interface(name = "org.freedesktop.IBus.Factory")]
impl Factory {
    fn create_engine(&self, _name: &str) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(ENGINE_PATH)
    }
}

struct Service;
#[zbus::interface(name = "org.freedesktop.IBus.Service")]
impl Service {
    fn destroy(&self) {}
}

struct Engine {
    f: Shared,
    blind: Arc<AtomicBool>,
    tx: Sender<Msg>,
}

async fn emit<B: serde::Serialize + zbus::zvariant::DynamicType + Sync>(c: &zbus::Connection, name: &str, body: &B) {
    let _ = c.emit_signal(None::<&str>, ENGINE_PATH, ENGINE_IFACE, name, body).await;
}
async fn emit_preedit(c: &zbus::Connection, s: &str) {
    emit(c, "UpdatePreeditText", &(text(s, true), s.chars().count() as u32, !s.is_empty(), 0u32)).await
}

impl Engine {
    fn focus(&self, on: bool) {
        let mut f = self.f.lock().unwrap();
        if f.focused == on {
            return;
        }
        f.focused = on;
        crate::debug(|| format!("focus {on}: cursor {}, caps {}, purpose {}", f.cursor, f.caps, f.purpose));
        let _ = self.tx.send(Msg::Focus(on));
        if !on {
            f.shown.clear();
            f.lifted = false;
            f.unseen = None;
            f.cursor = false;
            f.purpose = 0;
        }
    }
}

#[zbus::interface(name = "org.freedesktop.IBus.Engine")]
impl Engine {
    async fn process_key_event(&self, keyval: u32, keycode: u32, state: u32, #[zbus(connection)] c: &zbus::Connection) -> bool {
        const RELEASE: u32 = 1 << 30;
        const ALT_OR_SUPER: u32 = 1 << 3 | 1 << 6 | 1 << 26;
        let up = state & RELEASE != 0;
        let mut shown = self.f.lock().unwrap().shown.clone();
        if shown.is_empty() {
            return false;
        }
        match keyval {
            // Alt, Super
            0xffe9..=0xffec => {
                self.f.lock().unwrap().lifted = !up;
                emit_preedit(c, if up { &shown } else { "" }).await;
            }
            // Other modifiers
            0xffe1..=0xffee | 0xfe01..=0xfe13 => {}
            _ if up || state & ALT_OR_SUPER != 0 => {}
            // Typing: the words so far become permanent first, then the key follows.
            _ => {
                {
                    let mut f = self.f.lock().unwrap();
                    // The main thread may have changed it since.
                    if f.shown != shown {
                        shown.clone_from(&f.shown);
                    }
                    f.shown.clear();
                    f.typed = Some(shown.clone());
                }
                emit_preedit(c, "").await;
                emit(c, "CommitText", &(text(&close(shown), false),)).await;
                let _ = self.tx.send(Msg::Typed);
                emit(c, "ForwardKeyEvent", &(keyval, keycode, state)).await;
                return true;
            }
        }
        false
    }
    fn set_capabilities(&self, caps: u32) {
        self.f.lock().unwrap().caps = caps;
    }
    fn focus_in(&self) {
        self.focus(true)
    }
    fn focus_in_id(&self, _path: &str, _client: &str) {
        self.focus(true)
    }
    fn focus_out(&self) {
        self.focus(false)
    }
    fn focus_out_id(&self, _path: &str) {
        self.focus(false)
    }
    fn enable(&self) {}
    fn disable(&self) {}
    fn reset(&self) {}
    /// GNOME reports the same focus for a text field and for an empty desktop, but only a text field has a cursor.
    fn set_cursor_location(&self, _x: i32, _y: i32, _w: i32, _h: i32) {
        crate::debug(|| "cursor".into());
        let mut f = self.f.lock().unwrap();
        f.cursor = true;
        if !f.shown.is_empty() {
            f.unseen = None;
            self.blind.store(false, Relaxed);
        }
    }
    fn set_surrounding_text(&self, _text: Value<'_>, _cursor: u32, _anchor: u32) {}
    fn page_up(&self) {}
    fn page_down(&self) {}
    fn cursor_up(&self) {}
    fn cursor_down(&self) {}
    fn property_activate(&self, _name: &str, _state: u32) {}
    fn property_show(&self, _name: &str) {}
    fn property_hide(&self, _name: &str) {}
    fn candidate_clicked(&self, _index: u32, _button: u32, _state: u32) {}

    #[zbus(property)]
    fn content_type(&self) -> (u32, u32) {
        (self.f.lock().unwrap().purpose, 0)
    }
    #[zbus(property)]
    fn set_content_type(&self, t: (u32, u32)) {
        self.f.lock().unwrap().purpose = t.0;
        if matches!(t.0, PASSWORD | PIN) {
            let _ = self.tx.send(Msg::Password);
        }
    }
    #[zbus(property)]
    fn focus_id(&self) -> (bool,) {
        (true,)
    }
    #[zbus(property)]
    fn active_surrounding_text(&self) -> (bool,) {
        (false,)
    }
}

/// Where the desktop's IBus listens. The file name holds the machine id and the display.
fn address() -> Option<String> {
    if let Ok(a) = std::env::var("IBUS_ADDRESS") {
        return Some(a);
    }
    let config = std::env::var("XDG_CONFIG_HOME").unwrap_or(std::env::var("HOME").ok()? + "/.config");
    let id = std::fs::read_to_string("/etc/machine-id").or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id")).ok()?;
    let mut displays = vec![];
    if let Ok(w) = std::env::var("WAYLAND_DISPLAY") {
        displays.push(w);
    }
    if let Ok(d) = std::env::var("DISPLAY") {
        displays.push(d.rsplit(':').next()?.split('.').next()?.to_string());
    }
    for d in displays {
        if let Ok(f) = std::fs::read_to_string(format!("{config}/ibus/bus/{}-unix-{d}", id.trim())) {
            return f.lines().find_map(|l| l.strip_prefix("IBUS_ADDRESS=")).map(str::to_string);
        }
    }
    None
}

pub struct Ibus {
    conn: Option<Connection>,
    f: Shared,
    /// The app last used ignores provisional words. Sublime Text does, and nothing tells us but its resting cursor.
    blind: Arc<AtomicBool>,
    tx: Sender<Msg>,
    previous: Option<String>,
}

impl Ibus {
    pub fn new(tx: Sender<Msg>) -> Ibus {
        let mut i = Ibus { conn: None, f: Shared::default(), blind: Arc::default(), tx, previous: None };
        i.connect();
        i
    }

    fn bus<'a>(c: &Connection) -> zbus::Result<Proxy<'a>> {
        // IBus never answers the request for all properties that caching would send.
        zbus::blocking::proxy::Builder::new(c)
            .destination("org.freedesktop.IBus")?
            .path("/org/freedesktop/IBus")?
            .interface("org.freedesktop.IBus")?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
    }

    /// GNOME restarts IBus now and then, so this runs again whenever the connection is gone.
    fn connect(&mut self) -> bool {
        *self.f.lock().unwrap() = Field::default();
        let r = (|| -> zbus::Result<Connection> {
            let a = address().ok_or(zbus::Error::Address("no IBus".into()))?;
            let c = Builder::address(a.as_str())?
                .method_timeout(Duration::from_secs(2))
                .serve_at("/org/freedesktop/IBus/Factory", Factory)?
                .serve_at(ENGINE_PATH, Engine { f: self.f.clone(), blind: self.blind.clone(), tx: self.tx.clone() })?
                .serve_at(ENGINE_PATH, Service)?
                .build()?;
            c.request_name(NAME)?;
            Self::bus(&c)?.call_method("RegisterComponent", &(component(),))?;
            Ok(c)
        })();
        crate::debug(|| format!("ibus: {:?}", r.as_ref().map(|_| "connected")));
        self.conn = r.ok();
        self.conn.is_some()
    }

    fn global(c: &Connection) -> zbus::Result<String> {
        let v: OwnedValue = Self::bus(c)?.get_property("GlobalEngine")?;
        let mut v = Value::from(v);
        while let Value::Value(inner) = v {
            v = *inner;
        }
        match v {
            Value::Structure(s) => match s.fields().get(2) {
                Some(Value::Str(n)) => Ok(n.to_string()),
                _ => Err(zbus::Error::InvalidReply),
            },
            _ => Err(zbus::Error::InvalidReply),
        }
    }

    /// Becomes the active input method. Returns false if the desktop has none.
    pub fn attach(&mut self) -> bool {
        for _ in 0..2 {
            if let Some(c) = &self.conn {
                let previous = Self::global(c).ok().filter(|n| n != ENGINE);
                if Self::bus(c).and_then(|b| b.call_method("SetGlobalEngine", &(ENGINE,)).map(drop)).is_ok() {
                    self.previous = previous.or(self.previous.take());
                    return true;
                }
            }
            if !self.connect() {
                return false;
            }
        }
        false
    }

    pub fn detach(&mut self) {
        self.show("");
        let Some(c) = &self.conn else { return };
        if let Some(p) = &self.previous {
            let r = Self::bus(c).and_then(|b| b.call_method("SetGlobalEngine", &(p.as_str(),)).map(drop));
            crate::debug(|| format!("ibus: back to {p}: {}", r.is_ok()));
            // Without an earlier engine Spee stays selected, and IBus will not repeat what it told us about the field.
            *self.f.lock().unwrap() = Field::default();
        }
    }

    fn emit<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, name: &str, body: &B) -> bool {
        self.conn.as_ref().is_some_and(|c| c.emit_signal(None::<&str>, ENGINE_PATH, ENGINE_IFACE, name, body).is_ok())
    }

    /// Shows provisional words in the field.
    pub fn show(&self, s: &str) {
        let mut f = self.f.lock().unwrap();
        // First the main thread must know which words are already permanent.
        if f.typed.is_some() || !f.focused || f.caps & CAN_PREEDIT == 0 || f.shown == s || matches!(f.purpose, PASSWORD | PIN) {
            return;
        }
        if f.shown.is_empty() && f.cursor {
            crate::debug(|| "live words in the field".into());
        }
        if f.unseen.is_none() && !s.is_empty() {
            f.unseen = Some(Instant::now());
        } else if s.is_empty() {
            f.unseen = None;
        }
        f.shown = s.to_string();
        if !f.lifted {
            self.emit("UpdatePreeditText", &(text(s, true), s.chars().count() as u32, !s.is_empty(), 0u32));
        }
    }

    pub fn take_typed(&self) -> Option<String> {
        self.f.lock().unwrap().typed.take()
    }

    /// Whether the focused field can show provisional words.
    pub fn shows_words(&self) -> bool {
        let f = self.f.lock().unwrap();
        if f.unseen.is_some_and(|t| t.elapsed() > UNSEEN) && !self.blind.swap(true, Relaxed) {
            crate::debug(|| "the app does not show the words".into());
        }
        f.focused && f.cursor && f.caps & CAN_PREEDIT != 0 && !matches!(f.purpose, PASSWORD | PIN) && !self.blind.load(Relaxed)
    }

    /// Whether the focused field is a password field.
    pub fn password(&self) -> bool {
        matches!(self.f.lock().unwrap().purpose, PASSWORD | PIN)
    }

    /// Makes the text permanent in the focused field. False if there is no field to put it in.
    pub fn insert(&self, s: &str) -> bool {
        let (ok, terminal) = {
            let f = self.f.lock().unwrap();
            (f.focused && f.cursor && !matches!(f.purpose, PASSWORD | PIN), f.purpose == TERMINAL)
        };
        if !ok {
            return false;
        }
        self.show("");
        // In a terminal a line break would run the command.
        let s = if terminal { close(s.split_whitespace().collect::<Vec<_>>().join(" ")) } else { s.to_string() };
        self.emit("CommitText", &(text(&s, false),))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formats the IBus library itself produces.
    #[test]
    fn wire_formats() {
        assert_eq!(text("héllo", true).value_signature().to_string(), "(sa{sv}sv)");
        let Value::Structure(c) = component() else { panic!() };
        assert_eq!(c.signature().to_string(), "(sa{sv}ssssssssavav)");
        let Some(Value::Array(e)) = c.fields().last() else { panic!() };
        let Some(Value::Value(e)) = e.iter().next() else { panic!() };
        assert_eq!(e.value_signature().to_string(), "(sa{sv}ssssssssussssssss)");
    }
}
