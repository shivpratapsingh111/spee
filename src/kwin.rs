//! Text in the app's own field on KDE. KDE starts one input method itself, named in its "Virtual Keyboard" setting,
//! and gives that process a private connection. Our helper process passes the connection on to the running Spee.

use crate::Msg;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::Duration;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::input_method::zv1::client::zwp_input_method_context_v1::{self as context, ZwpInputMethodContextV1 as Context};
use wayland_protocols::wp::input_method::zv1::client::zwp_input_method_v1::{self as method, ZwpInputMethodV1 as Method};

const ENTRY: &str = "org.spee.InputMethod.desktop";
const PASSWORD: u32 = 8;
const TERMINAL: u32 = 12;
/// Hidden text and sensitive data together.
const SECRET: u32 = 0xc0;
const UNDERLINE: u32 = 4;

#[derive(Default)]
struct Field {
    context: Option<Context>,
    serial: u32,
    hint: u32,
    purpose: u32,
    shown: String,
}

struct State {
    f: Arc<Mutex<Field>>,
    tx: Sender<Msg>,
}

impl Field {
    fn secret(&self) -> bool {
        self.purpose == PASSWORD || self.hint & SECRET == SECRET
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(_: &mut State, r: &WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<State>) {
        if let wl_registry::Event::Global { name, interface, .. } = e {
            if interface == Method::interface().name {
                r.bind::<Method, _, _>(name, 1, q, ());
            }
        }
    }
}

impl Dispatch<Method, ()> for State {
    fn event(s: &mut State, _: &Method, e: method::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        let mut f = s.f.lock().unwrap();
        match e {
            method::Event::Activate { id } => {
                *f = Field { context: Some(id), ..Default::default() };
                let _ = s.tx.send(Msg::Focus(true));
            }
            method::Event::Deactivate { context } => {
                if f.context.as_ref() == Some(&context) {
                    *f = Field::default();
                    let _ = s.tx.send(Msg::Focus(false));
                }
                context.destroy();
            }
            _ => {}
        }
    }
    event_created_child!(State, Method, [method::EVT_ACTIVATE_OPCODE => (Context, ())]);
}

impl Dispatch<Context, ()> for State {
    fn event(s: &mut State, c: &Context, e: context::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        let mut f = s.f.lock().unwrap();
        if f.context.as_ref() != Some(c) {
            return;
        }
        match e {
            context::Event::ContentType { hint, purpose } => {
                (f.hint, f.purpose) = (hint, purpose);
                if f.secret() {
                    let _ = s.tx.send(Msg::Password);
                }
            }
            context::Event::CommitState { serial } => f.serial = serial,
            _ => {}
        }
    }
}

pub struct Kwin {
    f: Arc<Mutex<Field>>,
    conn: Option<Connection>,
    tx: Sender<Msg>,
    /// Whether we turned the setting on, and so must turn it off again.
    ours: bool,
    alive: Arc<AtomicBool>,
}

/// Held while the setting is being changed.
static CHANGING: Mutex<()> = Mutex::new(());

/// KDE only starts the helper when it notices the setting change, and it misses that while it is still starting.
/// So the setting is turned off and on again until the helper reports.
fn insist(entry: PathBuf, alive: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        for wait in [2, 3, 5, 10, 20, 40] {
            std::thread::sleep(Duration::from_secs(wait));
            let _guard = CHANGING.lock().unwrap();
            // Somebody else's setting is theirs.
            if alive.load(Relaxed) || !setting("kreadconfig6", &[]).is_some_and(|s| s.ends_with(ENTRY)) {
                return;
            }
            crate::debug(|| "kde: no helper yet, asking again".into());
            setting("kwriteconfig6", &["--notify", "--delete", ""]);
            std::thread::sleep(Duration::from_millis(300));
            setting("kwriteconfig6", &["--notify", &entry.to_string_lossy()]);
        }
    });
}

/// Runs a KDE settings tool; both have the same arguments.
fn setting(tool: &str, extra: &[&str]) -> Option<String> {
    let args = ["--file", "kwinrc", "--group", "Wayland", "--key", "InputMethod"];
    let o = Command::new(tool).args(args).args(extra).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn entry() -> Option<PathBuf> {
    let home = std::env::var("XDG_DATA_HOME").or(std::env::var("HOME").map(|h| h + "/.local/share")).ok();
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into());
    home.iter().map(String::as_str).chain(dirs.split(':')).map(|d| PathBuf::from(d).join("applications").join(ENTRY)).find(|p| p.exists())
}

impl Kwin {
    pub fn wanted() -> bool {
        let has = |k: &str, v: &str| std::env::var(k).is_ok_and(|x| x.split(':').any(|p| p == v));
        has("XDG_CURRENT_DESKTOP", "KDE") && std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    /// Turns the KDE setting on, unless another program already uses it.
    pub fn new(tx: Sender<Msg>) -> Kwin {
        let now = setting("kreadconfig6", &[]).unwrap_or_default();
        let ours = match entry() {
            Some(e) if now.is_empty() || now.ends_with(ENTRY) => {
                // Written again even if it is there already, so KDE starts the helper for this Spee.
                if !now.is_empty() {
                    setting("kwriteconfig6", &["--notify", "--delete", ""]);
                }
                setting("kwriteconfig6", &["--notify", &e.to_string_lossy()]).is_some()
            }
            _ => false,
        };
        crate::debug(|| format!("kde: setting was {now:?}, ours {ours}"));
        let alive = Arc::new(AtomicBool::new(false));
        if let (true, Some(e)) = (ours, entry()) {
            insist(e, alive.clone());
        }
        Kwin { f: Arc::default(), conn: None, tx, ours, alive }
    }

    /// The helper delivered KDE's connection.
    pub fn connect(&mut self, fd: OwnedFd) {
        let r = (|| -> Result<Connection, Box<dyn std::error::Error>> {
            let c = Connection::from_socket(UnixStream::from(fd))?;
            let mut q = c.new_event_queue::<State>();
            c.display().get_registry(&q.handle(), ());
            let mut s = State { f: self.f.clone(), tx: self.tx.clone() };
            q.roundtrip(&mut s)?;
            self.alive.store(true, Relaxed);
            let alive = self.alive.clone();
            std::thread::spawn(move || {
                while q.blocking_dispatch(&mut s).is_ok() {}
                *s.f.lock().unwrap() = Field::default();
                let _ = s.tx.send(Msg::Focus(false));
                alive.store(false, Relaxed);
                if let Some(e) = entry() {
                    insist(e, alive);
                }
            });
            Ok(c)
        })();
        crate::debug(|| format!("kde: input method {:?}", r.as_ref().map(|_| "connected")));
        self.conn = r.ok();
    }

    pub fn attach(&self) -> bool {
        if self.password() {
            let _ = self.tx.send(Msg::Password);
        }
        self.ours && self.alive.load(Relaxed)
    }

    fn flush(&self) {
        if let Some(c) = &self.conn {
            let _ = c.flush();
        }
    }

    pub fn show(&self, s: &str) {
        let mut f = self.f.lock().unwrap();
        if f.secret() || f.shown == s {
            return;
        }
        let Some(c) = f.context.clone() else { return };
        if f.shown.is_empty() {
            crate::debug(|| "live words in the field".into());
        }
        let n = s.len();
        c.preedit_styling(0, n as u32, UNDERLINE);
        c.preedit_cursor(n as i32);
        // The second text is what the app keeps if the focus leaves: nothing, because the words move on.
        c.preedit_string(f.serial, s.into(), String::new());
        f.shown = s.into();
        drop(f);
        self.flush();
    }

    pub fn shows_words(&self) -> bool {
        let f = self.f.lock().unwrap();
        f.context.is_some() && !f.secret()
    }

    pub fn password(&self) -> bool {
        self.f.lock().unwrap().secret()
    }

    pub fn insert(&self, s: &str) -> bool {
        if !self.shows_words() {
            return false;
        }
        self.show("");
        let f = self.f.lock().unwrap();
        let Some(c) = &f.context else { return false };
        // In a terminal a line break would run the command.
        let s = if f.purpose == TERMINAL { crate::core::close(s.split_whitespace().collect::<Vec<_>>().join(" ")) } else { s.to_string() };
        c.commit_string(f.serial, s);
        drop(f);
        self.flush();
        true
    }

    /// Puts the KDE setting back when Spee ends.
    pub fn quit(&self) {
        // Never given back: nothing may change the setting after this.
        std::mem::forget(CHANGING.lock());
        if self.ours {
            clear_setting();
        }
    }
}

/// Empties the KDE setting if it names Spee.
pub fn clear_setting() {
    if setting("kreadconfig6", &[]).is_some_and(|s| s.ends_with(ENTRY)) {
        setting("kwriteconfig6", &["--notify", "--delete", ""]);
    }
}

/// The helper KDE starts: hands the connection to Spee and stays until Spee is gone.
pub fn helper() {
    use std::os::fd::{FromRawFd, RawFd};
    let Some(fd) = std::env::var("WAYLAND_SOCKET").ok().and_then(|s| s.parse::<RawFd>().ok()) else {
        return eprintln!("This helper is started by KDE.");
    };
    // SAFETY: KDE opened this descriptor for us and nothing else in this process uses it.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let Ok(bus) = zbus::blocking::Connection::session() else { return };
    let Ok(d) = zbus::blocking::fdo::DBusProxy::new(&bus) else { return };
    let name = zbus::names::BusName::try_from(crate::NAME).expect("a valid name");
    let owner = || d.get_name_owner(name.clone()).ok();
    // KDE can be faster than Spee at login.
    let mut spee = owner();
    for _ in 0..120 {
        if spee.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        spee = owner();
    }
    let Some(spee) = spee else { return };
    let Ok(mut changes) = d.receive_name_owner_changed_with_args(&[(0, crate::NAME)]) else { return };
    let r = zbus::blocking::Proxy::new(&bus, crate::NAME, crate::PATH, crate::NAME)
        .and_then(|p| p.call_method("InputMethod", &(zbus::zvariant::OwnedFd::from(fd),)).map(drop));
    if r.is_ok() && owner() == Some(spee) {
        changes.next();
    }
}
