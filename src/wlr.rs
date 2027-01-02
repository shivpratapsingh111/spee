//! Text in the app's own field on Sway, Hyprland and other compositors that offer the second input method protocol.
//! Spee is the input method only during a dictation, so another one can have the place the rest of the time.

use crate::Msg;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_callback::WlCallback, wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as Manager;
use wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method};

const PASSWORD: u32 = 8;
const PIN: u32 = 9;
const TERMINAL: u32 = 13;
/// Hidden text or sensitive data.
const SECRET: u32 = 0xc0;

/// The compositor is one of this family.
static OFFERED: AtomicBool = AtomicBool::new(false);

pub fn offered() -> bool {
    OFFERED.load(Relaxed)
}

#[derive(Default)]
struct Field {
    method: Option<Method>,
    /// A text field has the focus. The compositor's news only count from its next "done" on.
    active: bool,
    next_active: bool,
    hint: u32,
    purpose: u32,
    /// How many times the compositor said "done", which every change of ours must name.
    serial: u32,
    shown: String,
    /// Another input method has the place.
    taken: bool,
    /// The compositor has answered since we asked for the place.
    answered: bool,
}

impl Field {
    fn secret(&self) -> bool {
        matches!(self.purpose, PASSWORD | PIN) || self.hint & SECRET != 0
    }
}

#[derive(Default)]
struct Globals {
    manager: Option<Manager>,
    seat: Option<WlSeat>,
}

struct State {
    f: Arc<Mutex<Field>>,
    tx: Sender<Msg>,
    globals: Globals,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(s: &mut State, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<State>) {
        if let wl_registry::Event::Global { name, interface, .. } = e {
            if interface == Manager::interface().name {
                s.globals.manager = Some(r.bind(name, 1, q, ()));
            } else if interface == WlSeat::interface().name && s.globals.seat.is_none() {
                s.globals.seat = Some(r.bind(name, 1, q, ()));
            }
        }
    }
}

impl Dispatch<Manager, ()> for State {
    fn event(_: &mut State, _: &Manager, _: <Manager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch<WlSeat, ()> for State {
    fn event(_: &mut State, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch<WlCallback, ()> for State {
    fn event(s: &mut State, _: &WlCallback, _: <WlCallback as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        s.f.lock().unwrap().answered = true;
    }
}

impl Dispatch<Method, ()> for State {
    fn event(s: &mut State, m: &Method, e: method::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        let mut f = s.f.lock().unwrap();
        if f.method.as_ref() != Some(m) {
            return;
        }
        match e {
            method::Event::Activate => {
                f.next_active = true;
                (f.hint, f.purpose) = (0, 0);
            }
            method::Event::Deactivate => f.next_active = false,
            method::Event::ContentType { hint, purpose } => (f.hint, f.purpose) = (hint.into(), purpose.into()),
            method::Event::Done => {
                f.serial = f.serial.wrapping_add(1);
                if f.active != f.next_active {
                    f.active = f.next_active;
                    f.shown.clear();
                    let _ = s.tx.send(Msg::Focus(f.active));
                }
                if f.active && f.secret() {
                    let _ = s.tx.send(Msg::Password);
                }
            }
            method::Event::Unavailable => {
                crate::debug(|| "another input method has the place".into());
                m.destroy();
                *f = Field { taken: true, ..Default::default() };
            }
            _ => {}
        }
    }
}

pub struct Wlr {
    conn: Connection,
    q: QueueHandle<State>,
    manager: Manager,
    seat: WlSeat,
    f: Arc<Mutex<Field>>,
}

impl Wlr {
    /// None where the compositor does not offer this, as on GNOME and KDE.
    pub fn new(tx: Sender<Msg>) -> Option<Wlr> {
        std::env::var_os("WAYLAND_DISPLAY")?;
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue::<State>();
        let q = queue.handle();
        conn.display().get_registry(&q, ());
        let mut s = State { f: Arc::default(), tx, globals: Globals::default() };
        queue.roundtrip(&mut s).ok()?;
        let (manager, seat, f) = (s.globals.manager.take()?, s.globals.seat.take()?, s.f.clone());
        OFFERED.store(true, Relaxed);
        crate::debug(|| "the compositor lets programs be the input method".into());
        std::thread::spawn(move || while queue.blocking_dispatch(&mut s).is_ok() {});
        Some(Wlr { conn, q, manager, seat, f })
    }

    /// Takes the input method's place for a dictation. False if another program has it.
    pub fn attach(&self) -> bool {
        {
            let mut f = self.f.lock().unwrap();
            if f.method.is_none() {
                *f = Field { method: Some(self.manager.get_input_method(&self.seat, &self.q, ())), ..Default::default() };
            }
            f.answered = false;
        }
        // The answer that comes after everything the compositor had to say about it.
        self.conn.display().sync(&self.q, ());
        let _ = self.conn.flush();
        let asked = Instant::now();
        while !self.f.lock().unwrap().answered && asked.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(1));
        }
        !self.f.lock().unwrap().taken
    }

    pub fn detach(&self) {
        self.show("");
        if let Some(m) = self.f.lock().unwrap().method.take() {
            m.destroy();
        }
        let _ = self.conn.flush();
    }

    pub fn show(&self, s: &str) {
        let mut f = self.f.lock().unwrap();
        if !f.active || f.secret() || f.shown == s {
            return;
        }
        let Some(m) = &f.method else { return };
        if f.shown.is_empty() {
            crate::debug(|| "live words in the field".into());
        }
        let n = s.len() as i32;
        m.set_preedit_string(s.into(), n, n);
        m.commit(f.serial);
        f.shown = s.into();
        drop(f);
        let _ = self.conn.flush();
    }

    /// Whether a text field has the focus that shows provisional words.
    pub fn shows_words(&self) -> bool {
        let f = self.f.lock().unwrap();
        f.active && !f.secret()
    }

    pub fn password(&self) -> bool {
        let f = self.f.lock().unwrap();
        f.active && f.secret()
    }

    pub fn insert(&self, s: &str) -> bool {
        let mut f = self.f.lock().unwrap();
        if !f.active || f.secret() {
            return false;
        }
        let Some(m) = &f.method else { return false };
        // In a terminal a line break would run the command.
        let s = if f.purpose == TERMINAL { crate::core::close(s.split_whitespace().collect::<Vec<_>>().join(" ")) } else { s.to_string() };
        // Takes the place of the provisional words.
        m.commit_string(s);
        m.commit(f.serial);
        f.shown.clear();
        drop(f);
        let _ = self.conn.flush();
        true
    }
}
