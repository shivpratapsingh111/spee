//! The clipboard and pasting, through X11 on a thread of its own. X11 needs no keyboard focus for this, and on Wayland
//! the desktop passes the clipboard on to every app.

use crate::remote::Remote;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::{xproto::*, xtest::ConnectionExt as _, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type R<T> = Result<T, Box<dyn std::error::Error>>;

enum Cmd {
    Set(String),
    Paste(String, bool, Box<dyn FnOnce(bool) + Send>),
    X(Event),
}

/// One format of a clipboard's content.
struct Item {
    target: Atom,
    kind: Atom,
    data: Vec<u8>,
}

/// A large answer on its way, in pieces.
struct Transfer {
    to: Window,
    property: Atom,
    kind: Atom,
    data: Vec<u8>,
    sent: usize,
    done: bool,
}

/// How long an app may take to fetch a paste before Spee says it did not work.
const FETCH: Duration = Duration::from_millis(1000);
/// Some apps read the clipboard twice; after this the old content comes back.
const SETTLE: Duration = Duration::from_millis(300);
/// Larger clipboard contents are not saved.
const SAVE_LIMIT: usize = 64 << 20;

struct Atoms(HashMap<&'static str, Atom>);
impl std::ops::Index<&'static str> for Atoms {
    type Output = Atom;
    fn index(&self, n: &'static str) -> &Atom {
        &self.0[n]
    }
}
const NAMES: [&str; 14] = [
    "CLIPBOARD", "PRIMARY", "TARGETS", "UTF8_STRING", "STRING", "TEXT", "text/plain;charset=utf-8", "INCR", "SPEE_IN", "_NET_ACTIVE_WINDOW",
    "x-kde-passwordManagerHint", "MULTIPLE", "TIMESTAMP", "_NET_SUPPORTING_WM_CHECK",
];

/// The handle the main thread keeps.
pub struct Clipboard(Sender<Cmd>);

impl Clipboard {
    pub fn new(remote: Option<Remote>) -> R<Clipboard> {
        let (x, n) = x11rb::connect(None)?;
        let root = x.setup().roots[n].root;
        let win = x.generate_id()?;
        let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        x.create_window(0, win, root, -10, -10, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &aux)?;
        let mut atoms = HashMap::new();
        for n in NAMES {
            atoms.insert(n, x.intern_atom(false, n.as_bytes())?.reply()?.atom);
        }
        let x = Arc::new(x);
        let (tx, rx) = channel();
        let (events, etx) = (x.clone(), tx.clone());
        std::thread::spawn(move || while events.wait_for_event().is_ok_and(|e| etx.send(Cmd::X(e)).is_ok()) {});
        let mut w = Worker { x, root, win, a: Atoms(atoms), rx, own: vec![], moving: vec![], readers: vec![], later: vec![], remote };
        std::thread::spawn(move || w.run());
        Ok(Clipboard(tx))
    }

    /// Puts text on the clipboard to stay.
    pub fn set(&self, text: &str) {
        let _ = self.0.send(Cmd::Set(text.trim_end().to_string()));
    }

    /// Pastes into the focused app and puts the old clipboard back. If that is not possible, the text stays on the
    /// clipboard and `done` gets false. Wayland apps need the desktop's permission, so they are only tried if `ask`.
    pub fn paste(&self, text: &str, ask: bool, done: impl FnOnce(bool) + Send + 'static) {
        let _ = self.0.send(Cmd::Paste(text.to_string(), ask, Box::new(done)));
    }
}

struct Worker {
    x: Arc<RustConnection>,
    root: Window,
    win: Window,
    a: Atoms,
    rx: Receiver<Cmd>,
    own: Vec<Item>,
    moving: Vec<Transfer>,
    /// Windows that fetched the content itself, not only the list of formats.
    readers: Vec<Window>,
    later: Vec<Cmd>,
    remote: Option<Remote>,
}

impl Worker {
    fn run(&mut self) {
        loop {
            let c = if self.later.is_empty() { self.rx.recv().ok() } else { Some(self.later.remove(0)) };
            match c {
                Some(Cmd::Set(t)) => {
                    let _ = self.own(text_items(&self.a, &t, false), false);
                    for_wayland_apps(&t);
                }
                Some(Cmd::Paste(t, ask, done)) => {
                    let ok = self.paste(&t, ask).unwrap_or_else(|e| {
                        crate::debug(|| format!("paste: {e}"));
                        false
                    });
                    if !ok {
                        let _ = self.own(text_items(&self.a, t.trim_end(), false), false);
                        for_wayland_apps(t.trim_end());
                    }
                    done(ok);
                }
                Some(Cmd::X(e)) => drop(self.serve(&e)),
                None => return,
            }
        }
    }

    /// Handles X events until `f` gives a result or the time is up.
    fn until<T>(&mut self, end: Instant, mut f: impl FnMut(&mut Worker, Option<&Event>) -> Option<T>) -> Option<T> {
        loop {
            if let Some(r) = f(self, None) {
                return Some(r);
            }
            match self.rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Cmd::X(e)) => {
                    let _ = self.serve(&e);
                    if let Some(r) = f(self, Some(&e)) {
                        return Some(r);
                    }
                }
                Ok(c) => self.later.push(c),
                Err(_) => return None,
            }
        }
    }

    fn own(&mut self, items: Vec<Item>, primary: bool) -> R<()> {
        self.readers.clear();
        let owner = if items.is_empty() { x11rb::NONE } else { self.win };
        self.own = items;
        self.x.set_selection_owner(owner, self.a["CLIPBOARD"], x11rb::CURRENT_TIME)?;
        if primary {
            self.x.set_selection_owner(owner, self.a["PRIMARY"], x11rb::CURRENT_TIME)?;
        }
        self.x.flush()?;
        Ok(())
    }

    /// The focused X11 window and its class. None on an empty desktop or when a Wayland app has the focus.
    fn active(&self) -> R<Option<(Window, String)>> {
        let p = self.x.get_property(false, self.root, self.a["_NET_ACTIVE_WINDOW"], AtomEnum::WINDOW, 0, 1)?.reply()?;
        let w = p.value32().and_then(|mut v| v.next()).unwrap_or(0);
        let focus = self.x.get_input_focus()?.reply()?.focus;
        // With nothing focused, the desktop's own window has the focus.
        let wm = self.x.get_property(false, self.root, self.a["_NET_SUPPORTING_WM_CHECK"], AtomEnum::WINDOW, 0, 1)?.reply()?;
        let wm = wm.value32().and_then(|mut v| v.next()).unwrap_or(0);
        let mask = !self.x.setup().resource_id_mask;
        if w == 0 || focus <= 1 || focus == self.root || focus & mask == wm & mask || focus & mask != w & mask {
            return Ok(None);
        }
        let c = self.x.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)?.reply()?.value;
        Ok(Some((w, String::from_utf8_lossy(&c).to_lowercase())))
    }

    fn paste(&mut self, text: &str, ask: bool) -> R<bool> {
        let Some((window, class)) = self.active()? else {
            return match self.remote.clone().filter(|_| ask) {
                Some(r) if r.allowed() => self.paste_remote(text, &r),
                Some(r) => {
                    // The answer comes too late for this text, which stays on the clipboard.
                    r.ask();
                    Ok(false)
                }
                None => Ok(false),
            };
        };
        let terminal = ["term", "rxvt", "konsole", "kitty", "alacritty", "ghostty"].iter().any(|t| class.contains(t));
        let old = self.save();
        // In a terminal a line break would run the command.
        let text = if terminal { crate::core::close(text.split_whitespace().collect::<Vec<_>>().join(" ")) } else { text.to_string() };
        self.own(text_items(&self.a, &text, true), terminal)?;
        let mask = !self.x.setup().resource_id_mask;
        let mut got = None;
        for _ in 0..3 {
            // Wait until the shortcut that ended the dictation is released, or its Super key would join in.
            let end = Instant::now() + Duration::from_secs(1);
            while self.modifiers()? && Instant::now() < end {
                self.until(Instant::now() + Duration::from_millis(15), |_, _| None::<()>);
            }
            self.readers.clear();
            if terminal { self.press(0xffe1, 0xff63)? } else { self.press(0xffe3, 0x76)? }
            // Pressed in the middle, for a new dictation: the app saw another shortcut, not ours.
            let mut spoiled = self.modifiers()?;
            // Clipboard managers read it too. Only the focused app's own connection counts.
            let end = Instant::now() + FETCH;
            while got.is_none() && Instant::now() < end {
                got = self.until(Instant::now() + Duration::from_millis(15), |w, _| w.readers.iter().any(|r| r & mask == window & mask).then_some(()));
                spoiled |= self.modifiers()?;
            }
            if got.is_some() || !spoiled || self.active()?.map(|a| a.0) != Some(window) {
                break;
            }
        }
        if got.is_none() {
            return Ok(false);
        }
        self.until(Instant::now() + SETTLE, |_, _| None::<()>);
        let end = Instant::now() + FETCH;
        self.until(end, |w, _| w.moving.is_empty().then_some(()));
        self.own(old, terminal)?;
        Ok(true)
    }

    /// Whether Shift, Ctrl, Alt or Super is down.
    fn modifiers(&self) -> R<bool> {
        let m = u16::from(self.x.query_pointer(self.root)?.reply()?.mask);
        Ok(m & 0b1101 != 0 || m & u16::from(KeyButMask::MOD4) != 0)
    }

    /// Pastes into a Wayland app. Shift+Insert works in terminals too, where Ctrl+V does not.
    fn paste_remote(&mut self, text: &str, r: &Remote) -> R<bool> {
        const SHIFT: i32 = 42;
        const INSERT: i32 = 110;
        let old = self.save();
        // It is unknown whether this is a terminal, where a line break would run the command.
        let text = crate::core::close(text.split_whitespace().collect::<Vec<_>>().join(" "));
        self.own(text_items(&self.a, &text, true), true)?;
        let keys = r.open_within(Duration::from_secs(3))?;
        // Clipboard managers read it right away. Let them pass, then count.
        self.until(Instant::now() + Duration::from_millis(250), |_, _| None::<()>);
        self.readers.clear();
        keys.press(&[SHIFT, INSERT])?;
        let got = self.until(Instant::now() + FETCH, |w, _| (!w.readers.is_empty()).then_some(()));
        if got.is_none() {
            return Ok(false);
        }
        self.until(Instant::now() + SETTLE, |_, _| None::<()>);
        self.own(old, true)?;
        Ok(true)
    }

    /// Presses a key with one modifier, both given as key symbols so any keyboard layout works.
    fn press(&self, modifier: u32, key: u32) -> R<()> {
        let s = self.x.setup();
        let (min, max) = (s.min_keycode, s.max_keycode);
        let map = self.x.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let code = |k: u32| map.keysyms.iter().position(|s| *s == k).map(|i| min + (i / map.keysyms_per_keycode as usize) as u8);
        let (m, k) = (code(modifier).ok_or("no modifier key")?, code(key).or((key == 0x76).then_some(55)).ok_or("no such key")?);
        for (kind, c) in [(KEY_PRESS_EVENT, m), (KEY_PRESS_EVENT, k), (KEY_RELEASE_EVENT, k), (KEY_RELEASE_EVENT, m)] {
            self.x.xtest_fake_input(kind, c, x11rb::CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
            self.x.flush()?;
            std::thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }

    /// Copies what is on the clipboard now, in every format, so it can be put back.
    fn save(&mut self) -> Vec<Item> {
        if !self.own.is_empty() {
            return std::mem::take(&mut self.own);
        }
        let end = Instant::now() + Duration::from_millis(1500);
        let Some(t) = self.fetch(self.a["TARGETS"], end) else { return vec![] };
        let skip = [self.a["TARGETS"], self.a["MULTIPLE"], self.a["TIMESTAMP"], self.a["STRING"], self.a["TEXT"]];
        let (mut items, mut size) = (vec![], 0);
        for a in t.data.chunks_exact(4).map(|b| u32::from_ne_bytes(b.try_into().unwrap())).filter(|a| !skip.contains(a)).take(24) {
            if let Some(i) = self.fetch(a, end) {
                size += i.data.len();
                if size > SAVE_LIMIT {
                    break;
                }
                items.push(i);
            }
        }
        items
    }

    fn fetch(&mut self, target: Atom, end: Instant) -> Option<Item> {
        let (win, clip, prop, incr) = (self.win, self.a["CLIPBOARD"], self.a["SPEE_IN"], self.a["INCR"]);
        self.x.delete_property(win, prop).ok()?;
        self.x.convert_selection(win, clip, target, prop, x11rb::CURRENT_TIME).ok()?;
        self.x.flush().ok()?;
        let ok = self.until(end, |_, e| match e {
            Some(Event::SelectionNotify(n)) if n.target == target => Some(n.property != x11rb::NONE),
            _ => None,
        })?;
        if !ok {
            return None;
        }
        let read = |w: &Worker| w.x.get_property(true, win, prop, AtomEnum::ANY, 0, u32::MAX / 4).ok()?.reply().ok();
        let first = read(self)?;
        if first.type_ != incr {
            return Some(Item { target, kind: first.type_, data: first.value });
        }
        let (mut data, mut kind) = (vec![], 0);
        self.x.flush().ok()?;
        loop {
            self.until(end, |_, e| match e {
                Some(Event::PropertyNotify(p)) if p.atom == prop && p.state == Property::NEW_VALUE => Some(()),
                _ => None,
            })?;
            let part = read(self)?;
            self.x.flush().ok()?;
            if part.value.is_empty() {
                return Some(Item { target, kind, data });
            }
            kind = part.type_;
            data.extend(part.value);
            if data.len() > SAVE_LIMIT {
                return None;
            }
        }
    }

    /// Answers other apps.
    fn serve(&mut self, e: &Event) -> R<()> {
        match e {
            Event::SelectionRequest(e) => {
                // Old apps leave the property empty and expect the target's name.
                let property = if e.property == x11rb::NONE { e.target } else { e.property };
                let piece = self.x.maximum_request_bytes().min(1 << 18) - 64;
                let mut known = true;
                if e.target == self.a["TARGETS"] {
                    let all: Vec<Atom> = [self.a["TARGETS"]].into_iter().chain(self.own.iter().map(|i| i.target)).collect();
                    self.x.change_property32(PropMode::REPLACE, e.requestor, property, AtomEnum::ATOM, &all)?;
                } else if let Some(i) = self.own.iter().find(|i| i.target == e.target) {
                    if i.data.len() <= piece {
                        self.x.change_property(PropMode::REPLACE, e.requestor, property, i.kind, if i.kind == u32::from(AtomEnum::ATOM) { 32 } else { 8 },
                            if i.kind == u32::from(AtomEnum::ATOM) { i.data.len() / 4 } else { i.data.len() } as u32, &i.data)?;
                    } else {
                        let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
                        self.x.change_window_attributes(e.requestor, &aux)?;
                        self.x.change_property32(PropMode::REPLACE, e.requestor, property, self.a["INCR"], &[i.data.len() as u32])?;
                        self.moving.push(Transfer { to: e.requestor, property, kind: i.kind, data: i.data.clone(), sent: 0, done: false });
                    }
                    self.readers.push(e.requestor);
                } else {
                    known = false;
                }
                let done = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: e.time,
                    requestor: e.requestor,
                    selection: e.selection,
                    target: e.target,
                    property: if known { property } else { x11rb::NONE },
                };
                self.x.send_event(false, e.requestor, EventMask::NO_EVENT, done)?;
            }
            Event::PropertyNotify(p) if p.state == Property::DELETE => {
                let piece = self.x.maximum_request_bytes().min(1 << 18) - 64;
                for t in self.moving.iter_mut().filter(|t| t.to == p.window && t.property == p.atom) {
                    let part = &t.data[t.sent..(t.sent + piece).min(t.data.len())];
                    self.x.change_property8(PropMode::REPLACE, t.to, t.property, t.kind, part)?;
                    t.sent += part.len();
                    // An empty piece ends the transfer.
                    t.done = part.is_empty();
                }
                self.moving.retain(|t| !t.done);
            }
            Event::SelectionClear(c) if c.selection == self.a["CLIPBOARD"] => self.own.clear(),
            _ => {}
        }
        self.x.flush()?;
        Ok(())
    }
}

/// Sway and its relatives show Wayland apps the clipboard of an X11 program only while an X11 window has the focus.
/// There the text also goes through wl-copy, which people on these desktops have.
fn for_wayland_apps(text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if !crate::wlr::offered() {
        return;
    }
    let r = Command::new("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().and_then(|mut c| {
        c.stdin.take().expect("asked for").write_all(text.as_bytes())?;
        c.wait()
    });
    crate::debug(|| format!("wl-copy: {:?}", r.map(|s| s.success())));
}

/// `borrowed` text carries the mark that tells clipboard histories not to record it.
fn text_items(a: &Atoms, text: &str, borrowed: bool) -> Vec<Item> {
    let mut v: Vec<Item> = ["UTF8_STRING", "text/plain;charset=utf-8"].iter().map(|n| Item { target: a[n], kind: a[n], data: text.into() }).collect();
    if borrowed {
        let hint = a["x-kde-passwordManagerHint"];
        v.push(Item { target: hint, kind: hint, data: b"secret".to_vec() });
    }
    v
}
