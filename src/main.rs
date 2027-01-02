//! Spee: press a shortcut, speak, and the text is in the app you were already using. See SPEC.md.

mod audio;
mod cli;
mod clipboard;
mod core;
mod draw;
mod engine;
mod field;
mod ibus;
mod install;
mod kwin;
mod languages;
mod oldkeys;
mod power;
mod remote;
mod keys;
mod shortcut;
mod sublime;
mod tiling;
mod ui;
mod update;
mod window;
mod wlr;

use core::{Core, In, Out, View};
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use window::{Action, Top};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

/// Everything the main thread reacts to.
pub enum Msg {
    /// With the time it happened, because a busy moment must not turn a tap into a hold.
    Key(In, Instant),
    /// From the audio and engine threads, with the dictation it belongs to.
    Dictation(u64, In),
    Level(f32),
    /// The shortcut names, or None if there is no shortcut.
    Shortcuts(Option<(String, String)>),
    /// The desktop or the user did not want the new keys.
    KeysRefused,
    Focus(bool),
    Password,
    /// Look for typed text in the field.
    Typed,
    /// With the dictation it belongs to.
    Pasted(u64, bool),
    /// The screen connection is gone.
    ScreenGone,
    /// The shortcut portal was replaced.
    PortalGone,
    /// How the download of a language is going.
    Download(&'static languages::Language, languages::Step),
    Ui(x11rb::protocol::Event),
    /// Opened from the app menu, with the desktop's startup id.
    Open(String),
    /// The desktop's look, at the start and when it changes.
    Look(Setting),
    /// KDE's input method connection, from the helper.
    InputMethod(std::os::fd::OwnedFd),
    /// A new version is in place. Repeated every hour.
    Updated,
    /// What is known about newer versions, for the window.
    Newer(update::Newer),
    /// Other keys, asked for on the command line.
    Keys(keys::Keys),
    /// Asked to stop, by the session or a signal.
    Stop,
}

impl Msg {
    pub fn key(e: In) -> Msg {
        Msg::Key(e, Instant::now())
    }
}

pub enum Setting {
    Dark(bool),
    Contrast(bool),
    Still(bool),
    Font(String),
}

/// Diagnostics, only with SPEE_DEBUG set. Never contains dictated words.
pub fn debug(f: impl FnOnce() -> String) {
    if std::env::var_os("SPEE_DEBUG").is_some() {
        eprintln!("spee: {}", f());
    }
}

const NAME: &str = "org.spee.Spee";
const PATH: &str = "/org/spee/Spee";

/// What `spee --status` says: the main thread keeps it up to date.
type Status = std::sync::Arc<std::sync::Mutex<String>>;

/// How a second start and the command line reach the running Spee.
struct Remote(std::sync::Mutex<Sender<Msg>>, Status);
#[zbus::interface(name = "org.spee.Spee")]
impl Remote {
    fn open(&self, startup: String) {
        let _ = self.0.lock().unwrap().send(Msg::Open(startup));
    }
    fn input_method(&self, connection: zbus::zvariant::OwnedFd) {
        let _ = self.0.lock().unwrap().send(Msg::InputMethod(connection.into()));
    }
    /// A press reported by a desktop's own shortcut, which says nothing about holding.
    fn toggle(&self) {
        let tx = self.0.lock().unwrap();
        oldkeys::told(&tx);
        let _ = tx.send(Msg::key(In::KeyDown));
        let _ = tx.send(Msg::key(In::KeyUp));
    }
    /// From desktops that start one command when the key goes down and another when it goes up.
    fn press(&self) {
        let tx = self.0.lock().unwrap();
        oldkeys::told(&tx);
        let _ = tx.send(Msg::key(In::KeyDown));
    }
    fn release(&self) {
        let _ = self.0.lock().unwrap().send(Msg::key(In::KeyUp));
    }
    fn cancel(&self) {
        let _ = self.0.lock().unwrap().send(Msg::key(In::Cancel));
    }
    fn keys(&self, mods: u16, sym: u32) {
        if let keys::Pressed::Good(k) = keys::Keys::pressed(mods, sym) {
            let _ = self.0.lock().unwrap().send(Msg::Keys(k));
        }
    }
    fn status(&self) -> String {
        self.1.lock().unwrap().clone()
    }
    /// A newer version was installed from the command line.
    fn updated(&self) {
        let _ = self.0.lock().unwrap().send(Msg::Updated);
    }
    fn quit(&self) {
        let _ = self.0.lock().unwrap().send(Msg::Stop);
    }
}

/// Calls the running Spee, without starting one.
pub fn ask_running<B: serde::Serialize + zbus::zvariant::DynamicType>(method: &str, body: &B) -> bool {
    Connection::session().and_then(|c| Proxy::new(&c, NAME, PATH, NAME)?.call_method(method, body).map(drop)).is_ok()
}

/// Asks the running Spee something.
pub fn ask<T: serde::de::DeserializeOwned + zbus::zvariant::Type>(method: &str) -> Option<T> {
    Connection::session().and_then(|c| Proxy::new(&c, NAME, PATH, NAME)?.call(method, &())).ok()
}

fn models() -> PathBuf {
    if let Some(d) = std::env::var_os("SPEE_MODELS") {
        return d.into();
    }
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("models"))).unwrap_or("models".into())
}

/// Where Spee keeps its two small files: that it was started before, and the desktop's paste permission.
pub fn state_dir() -> Option<PathBuf> {
    let d = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")));
    Some(d?.join("spee"))
}

/// Whether this is the very first start. Remembers it with an empty file.
fn first_start() -> bool {
    let Some(f) = state_dir().map(|d| d.join("started")) else { return false };
    let first = !f.exists();
    let _ = std::fs::create_dir_all(f.parent().expect("has a folder")).and_then(|_| std::fs::write(f, ""));
    first
}

/// Reads the desktop's look now, and passes on every change from then on.
fn follow_look(c: &Connection, tx: &Sender<Msg>) -> Vec<Setting> {
    const APPEARANCE: &str = "org.freedesktop.appearance";
    const GNOME: &str = "org.gnome.desktop.interface";
    const KEYS: [(&str, &str); 5] = [(APPEARANCE, "color-scheme"), (APPEARANCE, "contrast"), (APPEARANCE, "reduced-motion"), (GNOME, "enable-animations"), (GNOME, "font-name")];
    let read = |key: &str, v: Value<'_>| {
        // Older portals wrap the value twice.
        let mut v = v;
        while let Value::Value(inner) = v {
            v = *inner;
        }
        Some(match (key, &v) {
            ("color-scheme", Value::U32(n)) => Setting::Dark(*n == 1),
            ("contrast", Value::U32(n)) => Setting::Contrast(*n == 1),
            ("reduced-motion", Value::U32(n)) => Setting::Still(*n == 1),
            ("enable-animations", Value::Bool(b)) => Setting::Still(!b),
            ("font-name", Value::Str(f)) => Setting::Font(f.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ').to_string()),
            _ => return None,
        })
    };
    let mut now = vec![];
    let Ok(p) = Proxy::new(c, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings") else { return now };
    let changes = p.receive_signal("SettingChanged");
    for (ns, key) in KEYS {
        let v: zbus::Result<OwnedValue> = p.call("ReadOne", &(ns, key)).or_else(|_| p.call("Read", &(ns, key)));
        match v {
            Ok(v) => now.extend(read(key, v.into())),
            // Not there at all: the other questions would wait as long for nothing.
            Err(zbus::Error::MethodError(n, ..)) if n.contains("ServiceUnknown") || n.contains("NoReply") => break,
            Err(zbus::Error::InputOutput(_)) => break,
            Err(_) => {}
        }
    }
    let (Ok(changes), tx) = (changes, tx.clone()) else { return now };
    std::thread::spawn(move || {
        for m in changes {
            let b = m.body();
            if let Ok((ns, key, v)) = b.deserialize::<(&str, &str, Value<'_>)>() {
                if let Some(s) = read(key, v).filter(|_| KEYS.contains(&(ns, key))) {
                    let _ = tx.send(Msg::Look(s));
                }
            }
        }
    });
    now
}

/// Turns the signals that stop a program into a message, so settings can be put back first. Call before any thread starts.
fn on_stop(tx: Sender<Msg>) {
    // SAFETY: standard use of a signal set; `sigwait` only writes to `got`.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        std::thread::spawn(move || {
            let mut got = 0;
            libc::sigwait(&set, &mut got);
            let _ = tx.send(Msg::Stop);
            // If the main thread hangs, still end.
            std::thread::sleep(Duration::from_secs(3));
            std::process::exit(1);
        });
    }
}

fn main() {
    let background = cli::run();
    if !install::is_child() {
        std::process::exit(install::keep_running());
    }
    // After an update the user asked for, the window comes back.
    let updated = install::window_wanted(None);
    let background = background && !updated;
    let (tx, rx) = channel();
    // Big buffers go straight back to the system. Without this, about 10 MB of fragments stay after each dictation.
    // SAFETY: only sets a limit inside the allocator.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 20) };
    on_stop(tx.clone());
    // A desktop service that hangs must not hang Spee.
    let session = match zbus::blocking::connection::Builder::session().and_then(|b| b.method_timeout(Duration::from_secs(10)).build()) {
        Ok(c) => c,
        Err(e) => return eprintln!("Spee needs a desktop session: {e}"),
    };
    let status = Status::default();
    let _ = session.object_server().at(PATH, Remote(tx.clone().into(), status.clone()));
    let startup = std::env::var("DESKTOP_STARTUP_ID").or(std::env::var("XDG_ACTIVATION_TOKEN")).unwrap_or_default();
    let mut tries = 0;
    while !matches!(session.request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into()), Ok(zbus::fdo::RequestNameReply::PrimaryOwner)) {
        if background {
            return;
        }
        // Another Spee is running and shows its window, unless it is just about to end.
        match Proxy::new(&session, NAME, PATH, NAME).and_then(|p| p.call_method("Open", &(&startup,)).map(drop)) {
            Ok(()) => return,
            Err(e) if tries == 20 => return eprintln!("Spee is running but does not answer: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
        tries += 1;
    }
    install::prove();
    // The desktop's services are asked from a thread of their own: where one of them hangs, as the portal does on
    // some window managers, Spee and its window must not wait for it.
    let (ask, asked) = channel::<()>();
    let (look, looked) = channel::<Vec<Setting>>();
    let wish = std::sync::Arc::new(std::sync::Mutex::new(keys::Keys::saved()));
    let (to_portal, bye) = (session.clone(), session.clone());
    {
        let (tx, wish) = (tx.clone(), wish.clone());
        std::thread::spawn(move || {
            use shortcut::End;
            shortcut::register(&session);
            // If the main thread has stopped waiting, the look arrives like any later change.
            if let Err(late) = look.send(follow_look(&session, &tx)) {
                late.0.into_iter().for_each(|s| drop(tx.send(Msg::Look(s))));
            }
            if let Some(kind) = tiling::kind() {
                return tiling::run(&tx, kind);
            }
            let (mut failed, mut had) = (0, false);
            for n in 1.. {
                let want = *wish.lock().unwrap();
                let wait = match shortcut::run(&session, &tx, n, want) {
                    Ok(End::Changed) => {
                        while asked.try_recv().is_ok() {}
                        had = true;
                        continue;
                    }
                    // The old ones stay.
                    Ok(End::Declined) if want != keys::Keys::saved() => {
                        *wish.lock().unwrap() = keys::Keys::saved();
                        let _ = tx.send(Msg::KeysRefused);
                        if std::mem::take(&mut had) {
                            continue;
                        }
                        None
                    }
                    Ok(End::Declined) => {
                        let _ = tx.send(Msg::Shortcuts(None));
                        None
                    }
                    Ok(End::Lost) => {
                        debug(|| "the shortcut portal is gone".into());
                        // Its release would never arrive.
                        let _ = tx.send(Msg::key(In::KeyUp));
                        shortcut::settle(&session);
                        // KDE often stays silent when the same program asks its new portal again. A new one works.
                        let _ = tx.send(Msg::PortalGone);
                        return;
                    }
                    Err(e) => {
                        debug(|| format!("shortcut portal: {e}"));
                        let absent = matches!(&e, zbus::Error::MethodError(n, ..) if n.contains("Unknown"));
                        // The portal is there and has nothing for keys, as on Sway's relatives.
                        let never = matches!(&e, zbus::Error::MethodError(n, ..) if n.contains("UnknownMethod") || n.contains("UnknownInterface"));
                        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
                        let old = if !wayland {
                            oldkeys::grab(&tx).map_err(|e| debug(|| format!("shortcut grab: {e}"))).is_ok()
                        } else {
                            absent && oldkeys::gnome(&tx, want)
                        };
                        failed += 1;
                        match old {
                            true => None,
                            // No portal for keys and no GNOME: the keys are set in the desktop itself.
                            false if wayland && (never || failed == 6) && !oldkeys::is_gnome() => {
                                oldkeys::leave_to_user(&tx);
                                return;
                            }
                            // Right after login the desktop may not be ready yet.
                            false if failed < 6 => Some(failed),
                            false => {
                                let _ = tx.send(Msg::Shortcuts(None));
                                None
                            }
                        }
                    }
                };
                match wait {
                    Some(s) => std::thread::sleep(Duration::from_secs(s)),
                    None if asked.recv().is_err() => return,
                    None => failed = 5,
                }
                // A new portal does not know us yet.
                shortcut::register(&session);
            }
        });
    }

    let (etx, erx) = channel();
    let (atx, arx) = channel();
    let dir = models();
    languages::tidy();
    let choice: engine::Choice = std::sync::Arc::new(std::sync::Mutex::new(languages::chosen()));
    let reload = etx.clone();
    {
        let (dir, choice, tx) = (dir.clone(), choice.clone(), tx.clone());
        std::thread::spawn(move || engine::run(&dir, choice, erx, tx));
    }
    let vad = std::fs::read(dir.join("silero_vad.onnx")).ok().and_then(|b| tinyasr::Vad::from_onnx(&b).ok());
    {
        let tx = tx.clone();
        std::thread::spawn(move || audio::run(vad, arx, etx, tx));
    }

    // The screen first: starting X11 makes GNOME restart IBus.
    let start = Instant::now();
    let mut ui = loop {
        match ui::Ui::new(tx.clone()) {
            Ok(u) => break Some(u),
            // At login the screen may still be on its way.
            Err(_) if start.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => {
                // Not a failure of this version: at logout the screen goes first, and nothing is left to do.
                eprintln!("Spee needs a screen: {e}");
                std::process::exit(0);
            }
        }
    };
    // The desktop's look, if it says so soon enough for the first picture.
    if let (Some(u), Ok(now)) = (&mut ui, looked.recv_timeout(Duration::from_millis(if background { 0 } else { 400 }))) {
        now.iter().for_each(|s| u.set(s));
    }
    drop(looked);
    let clipboard = clipboard::Clipboard::new(remote::Remote::new(bye.clone())).map_err(|e| debug(|| format!("no clipboard: {e}"))).ok();
    let mut ime = field::Field::new(tx.clone());
    sublime::refresh();
    update::watch(tx.clone());
    let mut last_used = Instant::now();
    let busy = power::watch(&bye, &tx);
    let (mut away, mut screen_gone, mut portal_gone) = (false, false, false);

    let begin = Instant::now();
    let now = || begin.elapsed().as_secs_f64();
    let mut core = Core::new();
    let (mut id, mut pressed) = (0u64, 0.0);
    let (mut has_shortcut, mut asking) = (true, true);
    // The words shown last, and how much of them is final. For a field that gets the focus later, and for the caption.
    let (mut live, mut sure) = (String::new(), 0);
    // Text waiting for the shortcut to be released, so its keys do not mix with the paste.
    let mut paste: Option<(String, f64)> = None;
    // Whether the desktop let us be the input method this time.
    let mut attached = false;
    // The language picked last, and what stops each download.
    let mut wanted = *choice.lock().unwrap();
    let mut downloads: Vec<(&languages::Language, std::sync::Arc<std::sync::atomic::AtomicBool>)> = vec![];
    let choose = |l: &'static languages::Language| {
        l.choose();
        *choice.lock().unwrap() = l;
        let _ = reload.send(engine::Cmd::Load);
    };
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    // Looks for a newer version when the window opens, at most once an hour, and only where updates are wanted.
    let mut looked_at: Option<Instant> = None;
    let mut look_for_newer = |u: &mut ui::Ui, asked: bool| {
        use update::Newer::*;
        let due = looked_at.is_none_or(|t| t.elapsed() > update::HOUR);
        let wanted = asked || install::updates() == Some(true) && update::can_install() && due;
        if wanted && matches!(u.languages.newer, Unknown | Latest | Failed) {
            looked_at = Some(Instant::now());
            u.languages.newer = Looking;
            update::look(tx.clone());
        }
    };
    let say = |keys: Option<&str>| {
        let way = match () {
            _ if oldkeys::by_hand() => "set in your desktop, for the command spee --toggle",
            _ if tiling::kind() == Some(tiling::Kind::Sway) => "added to Sway by Spee",
            _ if tiling::kind() == Some(tiling::Kind::Hyprland) => "added to Hyprland by Spee",
            _ if oldkeys::holding() => "taken by Spee itself",
            _ => "from your desktop",
        };
        let keys = match keys {
            Some(_) if oldkeys::by_hand() => format!("Shortcut: {way}"),
            Some(k) => format!("Shortcut: {k}, {way}"),
            None if oldkeys::by_hand() => "Shortcut: none yet. Give a key to the command spee --toggle in your desktop's settings".to_string(),
            None => "Shortcut: none. Choose one with: spee --shortcut Super+X".to_string(),
        };
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or("unnamed".into());
        let screen = if wayland { "Wayland" } else { "X11" };
        *status.lock().unwrap() = format!("Spee {} is running.\n{keys}\nLanguage: {}\nDesktop: {desktop} on {screen}", update::VERSION, languages::chosen().name);
    };
    say(None);
    // Whoever starts Spee wants to see that it is there.
    if let (Some(u), false) = (&mut ui, background) {
        u.keys = (keys::Keys::saved().name(), keys::Keys::saved().cancel().name());
        if updated {
            u.languages.newer = update::Newer::Latest;
        }
        look_for_newer(u, false);
        u.open_window(Top::NoText, &startup);
        debug(|| format!("window {:.0} ms after the start", start.elapsed().as_secs_f64() * 1e3));
    }
    loop {
        // Idle means asleep: no timer runs between dictations.
        let moving = ui.as_ref().is_some_and(|u| u.moving());
        let m = if moving {
            rx.recv_timeout(Duration::from_millis(12))
        } else if core.idle() && core.view(now()) == View::Hidden || away && matches!(core.view(now()), View::Problem(_)) {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(Duration::from_millis(40))
        };
        if let Some(s) = ime.take_typed() {
            live.clear();
            core.handle(now(), In::Typed(s));
        }
        let mut open = None;
        let mut at = None;
        let ev = match m {
            Ok(Msg::Key(e, t)) => {
                at = Some(t.saturating_duration_since(begin).as_secs_f64());
                if e == In::KeyDown && matches!(core.view(now()), View::Hidden | View::Problem(_) | View::Welcome) {
                    pressed = now();
                }
                match e {
                    In::Leaving => away = true,
                    In::Back => away = false,
                    _ => {}
                }
                Some(e)
            }
            Ok(Msg::Dictation(i, e)) if i == id => {
                if e == In::MicReady {
                    debug(|| format!("first sound {:.0} ms after the press", (now() - pressed) * 1e3));
                }
                Some(e)
            }
            Ok(Msg::Dictation(..)) => None,
            Ok(Msg::Level(l)) => {
                ui.iter_mut().for_each(|u| u.level(l));
                None
            }
            Ok(Msg::Shortcuts(keys)) => {
                has_shortcut = keys.is_some();
                asking = false;
                say(keys.as_ref().map(|k| k.0.as_str()));
                if let (Some(u), None) = (&mut ui, &keys) {
                    u.keys.0 = keys::Keys::saved().name();
                }
                match (keys, &mut ui) {
                    (Some(k), Some(u)) => {
                        if u.needs_shortcut() {
                            u.close_window();
                        }
                        u.keys_set(k);
                    }
                    (None, Some(u)) if u.needs_shortcut() && !oldkeys::by_hand() => u.keys_refused(),
                    (None, _) if !background => open = Some(String::new()),
                    _ => {}
                }
                // The window says the same.
                (has_shortcut && first_start() && !ui.as_ref().is_some_and(|u| u.window_open())).then_some(In::Welcome)
            }
            Ok(Msg::Focus(on)) => {
                // Terminals lose and regain the focus when a shortcut is pressed, which looks just like switching apps.
                // Either way the words belong in the field that has the focus now.
                if on {
                    ime.show(&live);
                }
                None
            }
            Ok(Msg::KeysRefused) => {
                asking = false;
                ui.iter_mut().for_each(|u| u.keys_refused());
                None
            }
            Ok(Msg::Password) => Some(In::PasswordField),
            Ok(Msg::Typed) => None,
            Ok(Msg::ScreenGone) => {
                screen_gone = true;
                Some(In::Leaving)
            }
            Ok(Msg::PortalGone) => {
                portal_gone = true;
                None
            }
            Ok(Msg::Pasted(i, _)) if i != id => None,
            Ok(Msg::Pasted(_, ok)) => {
                debug(|| format!("pasted {ok}, {:.0} ms after finishing", (now() - pressed) * 1e3));
                Some(In::Inserted(ok))
            }
            Ok(Msg::Open(startup)) => {
                open = Some(startup);
                None
            }
            Ok(Msg::Look(s)) => {
                ui.iter_mut().for_each(|u| u.set(&s));
                None
            }
            Ok(Msg::InputMethod(fd)) => {
                ime.connect(fd);
                None
            }
            Ok(Msg::Updated) => {
                // Starting again forgets the last text, so not while it could still be wanted.
                if core.idle() && downloads.is_empty() && (core.last().is_empty() || last_used.elapsed() > update::HOUR) {
                    ime.quit();
                    std::process::exit(install::AGAIN);
                }
                None
            }
            Ok(Msg::Newer(n)) => {
                if let Some(u) = &mut ui {
                    u.languages.newer = n;
                    u.paint_window();
                }
                None
            }
            Ok(Msg::Stop) => {
                let _ = bye.release_name(NAME);
                ui.iter_mut().for_each(|u| u.close_window());
                ime.quit();
                oldkeys::remove_gnome();
                tiling::release();
                return;
            }
            Ok(Msg::Download(l, step)) => {
                let known = downloads.iter().any(|(o, _)| *o == l);
                if !matches!(step, languages::Step::Got(_)) && known {
                    downloads.retain(|(o, _)| *o != l);
                }
                // Another language of the same model may have been picked meanwhile.
                if step == languages::Step::Done && wanted.file == l.file {
                    choose(wanted);
                }
                if let (Some(u), true) = (&mut ui, known) {
                    match step {
                        languages::Step::Got(s) => u.languages.coming.iter_mut().filter(|c| c.0 == l).for_each(|c| c.1 = s),
                        _ => u.languages.coming.retain(|c| c.0 != l),
                    }
                    u.languages.failed = (step == languages::Step::Failed).then_some(l).or(u.languages.failed.filter(|f| *f != l));
                    u.languages.chosen = *choice.lock().unwrap();
                    u.paint_window();
                }
                None
            }
            Ok(m @ (Msg::Ui(_) | Msg::Keys(_))) => match match m {
                Msg::Ui(e) => ui.as_mut().and_then(|u| u.event(&e)),
                Msg::Keys(k) => Some(Action::Keys(k)),
                _ => None,
            } {
                Some(Action::Update) => {
                    use update::Newer::*;
                    match ui.as_ref().map(|u| u.languages.newer.clone()) {
                        Some(Is(_)) if update::can_install() => {
                            ui.iter_mut().for_each(|u| u.languages.newer = Installing);
                            update::install_now(tx.clone());
                        }
                        // A package: its system installs it, from the page with the downloads.
                        Some(Is(_)) => drop(std::process::Command::new("xdg-open").arg(update::PAGE).stdin(std::process::Stdio::null()).spawn()),
                        _ => ui.iter_mut().for_each(|u| look_for_newer(u, true)),
                    }
                    ui.iter_mut().for_each(|u| u.paint_window());
                    None
                }
                Some(Action::Cancel) => Some(In::Cancel),
                Some(Action::Copy) => {
                    clipboard.iter().for_each(|c| c.set(core.last()));
                    ui.iter_mut().for_each(|u| u.copied());
                    None
                }
                Some(Action::Sublime) => {
                    let ok = if sublime::added() == Some(true) {
                        sublime::remove();
                        true
                    } else {
                        sublime::add()
                    };
                    ui.iter_mut().for_each(|u| u.sublime(ok));
                    None
                }
                Some(Action::Login) => {
                    install::start_at_login(!install::starts_at_login());
                    ui.iter_mut().for_each(|u| u.paint_window());
                    None
                }
                Some(Action::Updates) => {
                    install::set_updates(install::updates() == Some(false));
                    ui.iter_mut().for_each(|u| u.paint_window());
                    None
                }
                Some(Action::Pick(l)) => {
                    let coming = |o: &languages::Language| downloads.iter().any(|(d, _)| d.file == o.file);
                    wanted = l;
                    if l.installed() {
                        choose(l);
                    } else if !coming(l) {
                        downloads.push((l, languages::download(l, tx.clone())));
                        ui.iter_mut().for_each(|u| u.languages.coming.push((l, 0.0)));
                    }
                    if let Some(u) = &mut ui {
                        u.languages.chosen = *choice.lock().unwrap();
                        u.languages.failed = None;
                        u.paint_window();
                    }
                    None
                }
                Some(Action::StopDownload(l)) => {
                    downloads.iter().filter(|(o, _)| o.file == l.file).for_each(|(_, stop)| stop.store(true, std::sync::atomic::Ordering::Relaxed));
                    downloads.retain(|(o, _)| o.file != l.file);
                    if let Some(u) = &mut ui {
                        u.languages.coming.retain(|c| c.0.file != l.file);
                        u.paint_window();
                    }
                    None
                }
                Some(Action::Remove(l)) => {
                    if l.file != choice.lock().unwrap().file {
                        l.remove();
                    }
                    ui.iter_mut().for_each(|u| u.paint_window());
                    None
                }
                Some(Action::SetShortcut) => {
                    if !asking {
                        asking = true;
                        let _ = ask.send(());
                    }
                    None
                }
                Some(Action::Keys(k)) => {
                    if oldkeys::holding() {
                        let names = oldkeys::change(k);
                        has_shortcut |= names.is_some();
                        if let Some(n) = &names {
                            say(Some(&n.0));
                        }
                        ui.iter_mut().for_each(|u| match &names {
                            Some(n) => u.keys_set(n.clone()),
                            None => u.keys_taken(&k.name()),
                        });
                    } else if asking {
                        ui.iter_mut().for_each(|u| u.keys_refused());
                    } else {
                        asking = true;
                        *wish.lock().unwrap() = k;
                        let _ = ask.send(());
                        shortcut::other(&to_portal);
                    }
                    None
                }
                Some(Action::Quit) => {
                    // From here on, a new Spee may start.
                    let _ = bye.release_name(NAME);
                    ui.iter_mut().for_each(|u| u.close_window());
                    ime.quit();
                    oldkeys::remove_gnome();
                    tiling::release();
                    return;
                }
                Some(Action::Languages | Action::ChangeKeys | Action::Back | Action::Close | Action::Drag) | None => None,
            },
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if let (Some(startup), Some(u)) = (open, &mut ui) {
            let top = match core.last() {
                _ if !has_shortcut => Top::NoShortcut,
                "" => Top::NoText,
                t => Top::LastText(t.to_string()),
            };
            look_for_newer(u, false);
            u.open_window(top, &startup);
        }
        let mut todo: Vec<Out> = ev.map_or(vec![], |e| core.handle(at.unwrap_or(now()), e));
        todo.extend(core.handle(now(), In::Tick));
        let mut i = 0;
        while i < todo.len() {
            match &todo[i] {
                Out::Start => {
                    id += 1;
                    last_used = Instant::now();
                    live.clear();
                    paste = None;
                    let _ = atx.send(audio::Cmd::Open(id));
                    let _ = busy.send(true);
                    attached = ime.attach();
                    debug(|| format!("input method {attached} after {:.0} ms", (now() - pressed) * 1e3));
                }
                Out::RetryMic => drop(atx.send(audio::Cmd::Retry)),
                Out::Finish => {
                    pressed = now();
                    let _ = atx.send(audio::Cmd::Finish);
                }
                Out::Abort => {
                    live.clear();
                    let _ = atx.send(audio::Cmd::Abort);
                    ime.detach();
                }
                Out::Live { text, sure: s } => {
                    live.clone_from(text);
                    sure = *s;
                    ime.show(text);
                }
                Out::Insert(t) => {
                    live.clear();
                    let password = ime.password();
                    let ok = ime.insert(t);
                    ime.detach();
                    if ok {
                        debug(|| format!("inserted, {:.0} ms after finishing", (now() - pressed) * 1e3));
                        todo.extend(core.handle(now(), In::Inserted(true)));
                    } else if password || away || clipboard.is_none() {
                        // Behind a lock screen nothing may be pasted: it could land there.
                        clipboard.iter().for_each(|c| c.set(t));
                        todo.extend(core.handle(now(), In::Inserted(false)));
                    } else {
                        paste = Some((t.clone(), now() + 1.0));
                    }
                }
            }
            i += 1;
        }
        if let (Some(c), true) = (&clipboard, paste.as_ref().is_some_and(|(_, by)| !core.key_down() || now() > *by)) {
            let (t, _) = paste.take().expect("just checked");
            let (tx, id) = (tx.clone(), id);
            c.paste(&t, wayland && !attached, move |ok| drop(tx.send(Msg::Pasted(id, ok))));
        }
        if !core.busy() {
            let _ = busy.send(false);
            if screen_gone {
                // The first process starts Spee again, with a new connection, if there still is a screen.
                ime.quit();
                std::process::exit(install::AGAIN);
            }
            if portal_gone && !core.key_down() {
                ime.quit();
                std::process::exit(install::AGAIN);
            }
            // The update the user asked for is in place: the new version starts, with its window if it was open.
            if let Some(u) = ui.as_ref().filter(|u| u.languages.newer == update::Newer::Installed && core.idle() && downloads.is_empty()) {
                install::window_wanted(Some(u.window_open()));
                ime.quit();
                tiling::release();
                std::process::exit(install::AGAIN);
            }
        }
        if let Some(u) = &mut ui {
            let words = (!live.is_empty() && !ime.shows_words()).then_some((live.as_str(), sure));
            let was = u.shown();
            u.show(core.view(now()), words);
            u.tick();
            if u.shown() && !was && core.busy() {
                debug(|| format!("strip {:.0} ms after the press", (now() - pressed) * 1e3));
            }
        }
    }
}
