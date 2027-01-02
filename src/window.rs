//! What is in Spee's window: the last text and the settings on one page, the languages on another. It knows nothing
//! about the screen: `ui` hands it clicks and keys, and shows the picture it draws.

use crate::draw::{ease, Look, Piece::*, SHADOW};
use crate::languages::{Language, ALL};
use crate::keys::{Keys, Pressed};
use crate::update::{self, Newer};
use crate::{install, oldkeys, sublime};
use std::time::Instant;
use tiny_skia::Pixmap;

const WIDTH: f32 = 420.0;
const HEAD: f32 = 50.0;
const PAD: f32 = 16.0;
const ROW: f32 = 44.0;
/// Room above the first setting and below the last, so the light under the mouse keeps the same distance all round.
const EDGE: f32 = 4.0;
const TEXT_LINE: f32 = 22.0;
const TEXT_LINES: usize = 8;
/// How long the pages take to change, a switch to turn, and a light to come on under the mouse (s).
const PAGE: f32 = 0.34;
const TURN: f32 = 0.22;
const GLOW: f32 = 0.14;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Cancel,
    Copy,
    SetShortcut,
    /// Uses these keys from now on.
    Keys(Keys),
    /// Adds or removes Sublime Text's add-on.
    Sublime,
    /// Starting at login.
    Login,
    Updates,
    /// Looks for a newer version, or installs the one that was found.
    Update,
    /// Uses this language, and downloads it first if necessary.
    Pick(&'static Language),
    Remove(&'static Language),
    StopDownload(&'static Language),
    Quit,
    // These stay inside the window.
    Languages,
    /// Waits for new keys, or stops waiting.
    ChangeKeys,
    Back,
    Close,
    Drag,
}

/// What the top of the window says.
#[derive(Clone, Debug, PartialEq)]
pub enum Top {
    LastText(String),
    NoText,
    NoShortcut,
}

/// What the main thread knows about languages, and about newer versions.
pub struct Languages {
    pub newer: Newer,
    pub chosen: &'static Language,
    /// The downloads that are running, with the share that has arrived.
    pub coming: Vec<(&'static Language, f32)>,
    pub failed: Option<&'static Language>,
}

pub enum Key {
    Next,
    Previous,
    Up,
    Down,
    PageUp,
    PageDown,
    Press,
    Remove,
    Erase,
    Escape,
    Copy,
    Letter(char),
}

struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    action: Action,
}

pub struct Window {
    top: Top,
    copied: bool,
    /// Sublime Text's folder could not be written.
    refused: bool,
    choosing: Choosing,
    /// What is wrong with the keys pressed last.
    note: Option<String>,
    /// The languages are open.
    list: bool,
    query: String,
    /// The control that Enter presses, once the keyboard has been used.
    focus: usize,
    ring: bool,
    hover: Option<Action>,
    /// First line of the text, or row of the list, on show.
    scroll: usize,
    /// Lines of text or rows, and how many fit.
    lines: (usize, usize),
    /// What can be clicked. Later ones are on top.
    areas: Vec<Area>,
    /// What the keyboard can reach, in order.
    order: Vec<Action>,
    /// Height of the screen, before scaling.
    pub room: f32,
    /// Something was on its way in the last picture, so another one is needed.
    pub moving: bool,
    /// Height of the glass in the last picture. The picture itself always has room for the taller page: a window that
    /// changes its size shows half a page until the desktop has followed.
    pub glass: f32,
    tallest: f32,
    /// Height the page needs, which the glass has at the end of a motion.
    pub tall: f32,
    /// Something on the page itself is on its way.
    changing: bool,
    /// The desktop asks for less motion.
    still: bool,
    hover_at: Instant,
    /// What each switch showed, and when it turned.
    turns: Vec<(Action, bool, Option<Instant>)>,
    /// The page in the last picture, without the glass.
    page: Option<Pixmap>,
    slide: Option<Slide>,
}

/// One page making way for the other.
struct Slide {
    since: Instant,
    old: Pixmap,
    /// Height of the glass when it began.
    from: f32,
    /// 1 for going on, -1 for going back.
    way: f32,
}

/// How far choosing a new shortcut is.
#[derive(Clone, Copy, PartialEq)]
enum Choosing {
    No,
    /// The next keys count.
    Listening,
    /// The desktop has to agree.
    Asking,
}

enum Row {
    Title(&'static str),
    Of(&'static Language),
}

impl Window {
    pub fn new(top: Top) -> Window {
        Window {
            top, copied: false, refused: false, choosing: Choosing::No, note: None, list: false, query: String::new(), focus: 0, ring: false, hover: None, scroll: 0,
            lines: (0, 0), areas: vec![], order: vec![], room: 800.0,
            moving: false, glass: 0.0, tallest: 0.0, tall: 0.0, changing: false, still: false, hover_at: Instant::now(), turns: vec![], page: None, slide: None,
        }
    }

    pub fn copied(&mut self) {
        self.copied = true;
    }

    pub fn refused(&mut self, yes: bool) {
        self.refused = yes;
    }

    /// Whether the next keys are the new shortcut.
    pub fn listening(&self) -> bool {
        self.choosing == Choosing::Listening
    }

    pub fn stop_listening(&mut self) {
        if self.listening() {
            (self.choosing, self.note) = (Choosing::No, None);
        }
    }

    /// Keys pressed while listening.
    pub fn keys(&mut self, state: u16, sym: u32) -> Option<Action> {
        match Keys::pressed(state, sym) {
            // Escape
            Pressed::Plain if sym == 0xff1b => self.stop_listening(),
            Pressed::Plain => self.note = Some("Use Super, Ctrl or Alt too".into()),
            Pressed::NotYet => {}
            Pressed::Good(k) => {
                (self.choosing, self.note) = (Choosing::Asking, None);
                return Some(Action::Keys(k));
            }
        }
        None
    }

    /// The new shortcut works.
    pub fn keys_set(&mut self) {
        if self.choosing == Choosing::Asking {
            (self.choosing, self.note) = (Choosing::No, None);
            if self.top == Top::NoShortcut {
                self.top = Top::NoText;
                (self.focus, self.ring) = (0, false);
            }
        }
    }

    /// Another program has these keys.
    pub fn keys_taken(&mut self, name: &str) {
        (self.choosing, self.note) = (Choosing::Listening, Some(format!("{name} is taken")));
    }

    /// The desktop or the user said no.
    pub fn keys_refused(&mut self) {
        (self.choosing, self.note) = (Choosing::No, Some("Shortcut not changed".into()));
    }

    pub fn needs_shortcut(&self) -> bool {
        self.top == Top::NoShortcut
    }

    fn at(&self, x: f32, y: f32) -> Option<Action> {
        self.areas.iter().rev().find(|a| x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h).map(|a| a.action)
    }

    /// The mouse moved. True if that changes the picture.
    pub fn hover(&mut self, x: f32, y: f32) -> bool {
        let now = self.at(x, y).filter(|a| *a != Action::Drag);
        let new = std::mem::replace(&mut self.hover, now) != now;
        if new {
            self.hover_at = Instant::now();
        }
        new
    }

    pub fn click(&mut self, x: f32, y: f32) -> Option<Action> {
        let a = self.at(x, y);
        if !matches!(a, Some(Action::ChangeKeys | Action::SetShortcut)) {
            self.stop_listening();
        }
        let a = a?;
        self.ring = false;
        if let Some(i) = self.order.iter().position(|o| *o == a) {
            self.focus = i;
        }
        self.act(a)
    }

    /// Does what stays inside the window, and returns the rest.
    fn act(&mut self, a: Action) -> Option<Action> {
        match a {
            Action::Languages | Action::Back => {
                self.list = a == Action::Languages;
                let way = if self.list { 1.0 } else { -1.0 };
                self.slide = self.page.take().map(|old| Slide { since: Instant::now(), old, from: self.glass, way });
                self.query.clear();
                (self.scroll, self.focus, self.hover) = (0, 0, None);
                self.order.clear();
                // Back where the page was opened from.
                if !self.list {
                    self.focus = usize::from(self.top != Top::NoText);
                }
                None
            }
            // These keys are set in the desktop.
            Action::ChangeKeys | Action::SetShortcut if oldkeys::by_hand() => None,
            Action::ChangeKeys | Action::SetShortcut if a == Action::ChangeKeys || oldkeys::holding() => {
                self.choosing = match self.choosing {
                    Choosing::No => Choosing::Listening,
                    Choosing::Listening => Choosing::No,
                    Choosing::Asking => Choosing::Asking,
                };
                self.note = None;
                None
            }
            a => Some(a),
        }
    }

    pub fn scroll(&mut self, by: isize) {
        self.scroll = self.scroll.saturating_add_signed(by).min(self.lines.0.saturating_sub(self.lines.1));
        self.hover = None;
    }

    pub fn key(&mut self, k: Key) -> Option<Action> {
        let n = self.order.len().max(1);
        let page = self.lines.1.max(2) - 1;
        let to = |w: &mut Window, i: usize| {
            // The first key only shows where the focus is.
            if w.ring {
                w.focus = i;
            }
            w.ring = true;
            w.follow();
        };
        match k {
            Key::Next => to(self, (self.focus + 1) % n),
            Key::Previous => to(self, (self.focus + n - 1) % n),
            Key::Down if self.list => to(self, (self.focus + 1).min(n - 1)),
            Key::Up if self.list => to(self, self.focus.saturating_sub(1)),
            Key::PageDown if self.list => to(self, (self.focus + page).min(n - 1)),
            Key::PageUp if self.list => to(self, self.focus.saturating_sub(page)),
            Key::Down => self.scroll(1),
            Key::Up => self.scroll(-1),
            Key::PageDown => self.scroll(page as isize),
            Key::PageUp => self.scroll(-(page as isize)),
            Key::Press => {
                self.ring = true;
                return self.order.get(self.focus).copied().and_then(|a| self.act(a));
            }
            Key::Remove => match self.order.get(self.focus) {
                Some(Action::Pick(l)) if self.ring => return Some(Action::Remove(l)),
                _ => {}
            },
            Key::Escape if !self.query.is_empty() => self.search(String::new()),
            Key::Escape if self.list => return self.act(Action::Back),
            Key::Escape => return Some(Action::Close),
            Key::Copy if matches!(self.top, Top::LastText(_)) => return Some(Action::Copy),
            Key::Erase if self.list => {
                let mut q = self.query.clone();
                q.pop();
                self.search(q);
            }
            Key::Letter(c) if self.list && (c != ' ' || !self.query.is_empty()) => self.search(format!("{}{c}", self.query)),
            _ => {}
        }
        None
    }

    fn search(&mut self, q: String) {
        self.query = q;
        (self.scroll, self.focus, self.ring) = (0, 0, true);
        self.order.clear();
    }

    /// The rows of the list: what is on this computer first.
    fn rows(&self) -> Vec<Row> {
        let q = self.query.to_lowercase();
        let places = |l: &Language| [l.name, l.own].map(|n| n.to_lowercase().find(&q));
        let mut found: Vec<_> = ALL.iter().filter(|l| places(l) != [None, None]).collect();
        // Names that begin with it come first.
        found.sort_by_key(|l| !q.is_empty() && !places(l).contains(&Some(0)));
        let (here, more): (Vec<_>, Vec<_>) = found.into_iter().partition(|l| l.installed());
        let mut rows = vec![];
        for (title, list) in [("On this computer", here), ("Download", more)] {
            if !list.is_empty() {
                rows.push(Row::Title(title));
                rows.extend(list.into_iter().map(Row::Of));
            }
        }
        rows
    }

    /// Scrolls so that the focused language is on show.
    fn follow(&mut self) {
        if !self.list {
            return;
        }
        let Some(at) = self.rows().iter().enumerate().filter(|(_, r)| matches!(r, Row::Of(_))).nth(self.focus).map(|(i, _)| i) else { return };
        let fits = self.lines.1.max(1);
        // The first one brings its title along.
        self.scroll = if at <= 1 { 0 } else { self.scroll.clamp((at + 1).saturating_sub(fits), at) };
    }

    // Drawing

    /// How far a motion is, from 0 to 1.
    fn step(&mut self, since: Instant, secs: f32) -> f32 {
        let at = if self.still { 1.0 } else { ease(since, secs) };
        self.moving |= at < 1.0;
        at
    }

    /// Strength of the light under the mouse, at full strength `most`.
    fn glow(&mut self, a: Action, least: f32, most: f32) -> f32 {
        if self.hover != Some(a) {
            return least;
        }
        least + (most - least) * self.step(self.hover_at, GLOW)
    }

    /// Where the knob of a switch is, from 0 (off) to 1.
    fn turn(&mut self, a: Action, on: bool) -> f32 {
        let i = self.turns.iter().position(|t| t.0 == a).unwrap_or_else(|| {
            self.turns.push((a, on, None));
            self.turns.len() - 1
        });
        if self.turns[i].1 != on {
            self.turns[i] = (a, on, Some(Instant::now()));
        }
        let at = self.turns[i].2.map_or(1.0, |t| self.step(t, TURN));
        if on { at } else { 1.0 - at }
    }

    pub fn draw(&mut self, look: &mut Look, go: &str, known: &Languages) -> Pixmap {
        self.still = look.still;
        self.moving = false;
        self.areas.clear();
        let focused = self.order.get(self.focus).copied();
        self.order = if self.list { self.rows().iter().filter_map(|r| if let Row::Of(l) = r { Some(Action::Pick(l)) } else { None }).collect() } else { self.controls() };
        // A language that has arrived moves up, and the focus goes with it.
        let at = focused.and_then(|f| self.order.iter().position(|a| *a == f));
        self.focus = at.unwrap_or(self.focus).min(self.order.len().saturating_sub(1));
        let (mut pix, tall) = if self.list { self.languages(look, known) } else { self.main(look, go, known) };
        // The head: a title, a cross, and a way back.
        let ink = look.colours().ink;
        let title = if self.list { "Language" } else { "Spee" };
        let w = look.width(title, 15.0);
        look.text(&mut pix, title, SHADOW + (WIDTH - w) / 2.0, SHADOW + 14.0, 15.0, ink, true);
        self.areas.insert(0, Area { x: SHADOW, y: SHADOW, w: WIDTH, h: HEAD, action: Action::Drag });
        if self.list {
            let left = SHADOW + 11.0;
            self.round(look, &mut pix, left, Action::Back);
            look.line(&mut pix, &[(left + 16.0, SHADOW + 20.0), (left + 11.0, SHADOW + 25.0), (left + 16.0, SHADOW + 30.0)], ink, 1.7);
        }
        self.page = Some(pix);
        self.changing = self.moving;
        self.compose(look, tall)
    }

    /// The next picture of a motion.
    pub fn next(&mut self, look: &mut Look, go: &str, known: &Languages) -> Pixmap {
        // While only the pages change places, they need not be drawn again.
        if self.changing || self.page.is_none() || self.hover == Some(Action::Close) {
            return self.draw(look, go, known);
        }
        self.moving = false;
        self.areas.retain(|a| a.action != Action::Close);
        self.compose(look, self.tall)
    }

    /// Glass, page and cross in one picture.
    fn compose(&mut self, look: &mut Look, tall: f32) -> Pixmap {
        self.tall = tall;
        let ink = look.colours().ink;
        let page = self.page.take().expect("drawn before");
        // The glass takes the height of the new page while the pages change places on it.
        let slide = self.slide.take().map(|s| (self.step(s.since, PAGE), s)).filter(|(at, _)| *at < 1.0);
        self.glass = slide.as_ref().map_or(tall, |(at, s)| (s.from + (tall - s.from) * at).round());
        self.tallest = self.tallest.max(tall).max(self.list_height());
        let mut out = look.canvas(WIDTH + 2.0 * SHADOW, self.tallest + 2.0 * SHADOW);
        look.stretch(&mut out, WIDTH, self.glass, self.tallest);
        if let Some((at, s)) = slide {
            // First one, then the other: two texts at once cannot be read.
            if at < 0.5 {
                look.lay(&mut out, &s.old, -36.0 * at * s.way, 1.0 - 2.0 * at, WIDTH, self.glass);
            } else {
                look.lay(&mut out, &page, 56.0 * (1.0 - at) * s.way, 2.0 * at - 1.0, WIDTH, self.glass);
            }
            self.slide = Some(s);
        } else {
            out.draw_pixmap(0, 0, page.as_ref(), &Default::default(), Default::default(), None);
        }
        self.page = Some(page);
        // The cross stays where it is.
        let right = SHADOW + WIDTH - 11.0 - 28.0;
        self.round(look, &mut out, right, Action::Close);
        look.cross(&mut out, right + 14.0, SHADOW + 25.0, ink);
        out
    }

    /// The ground of a sign in the head.
    fn round(&mut self, look: &Look, pix: &mut Pixmap, x: f32, action: Action) {
        let y = SHADOW + 11.0;
        let light = self.glow(action, 0.07, 0.16);
        look.wash(pix, x, y, 28.0, 28.0, 14.0, light);
        self.areas.push(Area { x: x - 6.0, y: y - 6.0, w: 40.0, h: 40.0, action });
    }

    /// Whether the keyboard focus is on this control, and drawn.
    fn ringed(&self, a: Action) -> bool {
        self.ring && self.order.get(self.focus) == Some(&a)
    }

    /// A round-ended button with its right end at `right`. Returns its left end.
    fn button(&mut self, look: &mut Look, pix: &mut Pixmap, label: &str, right: f32, y: f32, action: Action, main: bool) -> f32 {
        const H: f32 = 30.0;
        let w = look.width(label, 13.0) + 26.0;
        let (x, c) = (right - w, look.colours());
        if main {
            look.round(pix, x, y, w, H, H / 2.0, c.ink);
            look.text(pix, label, x + 13.0, y + 5.0, 13.0, c.surface, false);
        } else {
            let light = self.glow(action, 0.09, 0.18);
            look.wash(pix, x, y, w, H, H / 2.0, light);
            look.text(pix, label, x + 13.0, y + 5.0, 13.0, c.ink, false);
        }
        if self.ringed(action) {
            look.outline(pix, x - 2.5, y - 2.5, w + 5.0, H + 5.0, H / 2.0 + 2.5, c.ink, 1.6);
        }
        self.areas.push(Area { x, y, w, h: H, action });
        x
    }

    /// The ground of a row that can be pressed.
    fn row(&mut self, look: &Look, pix: &mut Pixmap, y: f32, h: f32, action: Action) {
        let (x, w) = (SHADOW + PAD, WIDTH - 2.0 * PAD);
        if self.hover == Some(action) {
            look.wash(pix, x + 6.0, y + 2.0, w - 12.0, h - 4.0, 10.0, self.glow(action, 0.0, 0.07));
        }
        if self.ringed(action) {
            look.outline(pix, x + 6.0, y + 2.0, w - 12.0, h - 4.0, 10.0, look.colours().ink, 1.6);
        }
        self.areas.push(Area { x, y, w, h, action });
    }

    /// The button of the top part.
    fn first(&self) -> Option<Action> {
        match self.top {
            Top::LastText(_) => Some(Action::Copy),
            Top::NoShortcut if !oldkeys::by_hand() => Some(Action::SetShortcut),
            Top::NoShortcut | Top::NoText => None,
        }
    }

    /// The settings that exist on this computer, with the state of each switch.
    fn settings(&self) -> Vec<(String, Action, Option<bool>)> {
        let keys = self.note.as_deref().unwrap_or("Shortcut");
        let mut rows = vec![("Language".into(), Action::Languages, None), (keys.into(), Action::ChangeKeys, None), ("Start at login".into(), Action::Login, Some(install::starts_at_login()))];
        if let Some(on) = install::updates() {
            rows.push(("Update automatically".into(), Action::Updates, Some(on)));
        }
        if let Some(on) = sublime::added() {
            let label = if self.refused { "Couldn’t add to Sublime Text" } else { "Live words in Sublime Text" };
            rows.push((label.into(), Action::Sublime, Some(on)));
        }
        rows.push((format!("Version {}", update::VERSION), Action::Update, None));
        rows
    }

    fn controls(&self) -> Vec<Action> {
        self.first().into_iter().chain(self.settings().iter().map(|r| r.1)).chain([Action::Quit]).collect()
    }

    /// The page without the glass, and how high that has to be.
    fn main(&mut self, look: &mut Look, go: &str, known: &Languages) -> (Pixmap, f32) {
        let c = look.colours();
        let (left, right) = (SHADOW + PAD, SHADOW + WIDTH - PAD);
        let block = match &self.top {
            Top::LastText(t) => Some(look.block(t, 15.0, TEXT_LINE, Some(WIDTH - 2.0 * PAD - 36.0))),
            _ => None,
        };
        let lines = block.as_ref().map_or(1, |b| b.lines.max(1));
        let shown = lines.min(TEXT_LINES);
        self.lines = (lines, shown);
        self.scroll = self.scroll.min(lines - shown);
        let button = self.first().is_some();
        let top = 14.0 + shown as f32 * TEXT_LINE + if button { 48.0 } else { 14.0 };

        let first = self.first();
        let rows = self.settings();

        let settings = HEAD + top + 14.0;
        let end = settings + rows.len() as f32 * ROW + 2.0 * EDGE;
        let tall = (end + 14.0 + 30.0 + PAD).round();
        let mut pix = look.canvas(WIDTH + 2.0 * SHADOW, tall + 2.0 * SHADOW);

        let lacking = match () {
            _ if oldkeys::by_hand() => "In your desktop, give a key to".to_string(),
            _ if oldkeys::holding() => format!("{go} already belongs to another app."),
            _ => "Spee needs a shortcut to start.".into(),
        };
        let y = SHADOW + HEAD;
        look.card(&mut pix, left, y, WIDTH - 2.0 * PAD, top);
        match &block {
            Some(b) => drop(look.put(&mut pix, b, left + 18.0, y + 14.0, c.ink, self.scroll..self.scroll + shown, usize::MAX)),
            None if self.top == Top::NoShortcut && oldkeys::by_hand() => {
                let w = look.text(&mut pix, &lacking, left + 18.0, y + 14.0, 14.0, c.ink, false);
                look.pieces(&mut pix, &[Key("spee --toggle")], left + 18.0 + w + 6.0, y + 15.0, c.ink);
            }
            None if self.top == Top::NoShortcut => drop(look.text(&mut pix, &lacking, left + 18.0, y + 14.0, 14.0, c.ink, false)),
            None => drop(look.pieces(&mut pix, &[Text("Press"), Key(go), Text("and start speaking.")], left + 18.0, y + 15.0, c.ink)),
        }
        if lines > shown {
            let track = shown as f32 * TEXT_LINE;
            let h = track * shown as f32 / lines as f32;
            look.wash(&mut pix, right - 10.0, y + 14.0 + (track - h) * self.scroll as f32 / (lines - shown) as f32, 4.0, h, 2.0, 0.35);
        }
        if let Some(a) = first {
            let label = if a == Action::SetShortcut { "Set shortcut" } else if self.copied { "Copied" } else { "Copy" };
            self.button(look, &mut pix, label, right - 12.0, y + top - 42.0, a, true);
        }

        look.card(&mut pix, left, SHADOW + settings, WIDTH - 2.0 * PAD, rows.len() as f32 * ROW + 2.0 * EDGE);
        for (i, (label, action, on)) in rows.into_iter().enumerate() {
            let y = SHADOW + settings + EDGE + i as f32 * ROW;
            if i > 0 {
                look.wash(&mut pix, left + 18.0, y - 0.5, WIDTH - 2.0 * PAD - 36.0, 1.0, 0.0, 0.10);
            }
            self.row(look, &mut pix, y, ROW, action);
            look.text(&mut pix, &label, left + 18.0, y + 12.0, 14.0, c.ink, false);
            match on {
                Some(on) => {
                    let at = self.turn(action, on);
                    switch(look, &mut pix, right - 18.0 - 40.0, y + 10.0, at)
                }
                None if action == Action::ChangeKeys && self.choosing != Choosing::No => {
                    let value = if self.listening() { "Press the new keys" } else { "Asking your desktop" };
                    let w = look.width(value, 14.0);
                    look.text(&mut pix, value, right - 18.0 - w, y + 12.0, 14.0, c.ink, false);
                }
                None if action == Action::Update || action == Action::ChangeKeys && oldkeys::by_hand() => {
                    // Only what can be pressed has an arrow.
                    let (value, press) = match &known.newer {
                        _ if action == Action::ChangeKeys => ("spee --toggle".to_string(), false),
                        Newer::Unknown => ("Look for updates".into(), true),
                        Newer::Looking => ("Looking".into(), false),
                        Newer::Latest => ("Latest version".into(), false),
                        Newer::Is(v) if update::can_install() => (format!("Update to {v}"), true),
                        Newer::Is(v) => (format!("Get {v}"), true),
                        Newer::Installing => ("Updating".into(), false),
                        Newer::Installed => ("Starting again".into(), false),
                        Newer::Failed => ("Couldn’t look. Try again".into(), true),
                    };
                    let (w, soft) = (look.width(&value, 14.0), look.soft());
                    let ink = if matches!(known.newer, Newer::Is(_)) && action == Action::Update { c.ink } else { soft };
                    look.text(&mut pix, &value, right - if press { 34.0 } else { 18.0 } - w, y + 12.0, 14.0, ink, false);
                    if press {
                        look.line(&mut pix, &[(right - 23.0, y + 17.0), (right - 18.0, y + 22.0), (right - 23.0, y + 27.0)], ink, 1.6);
                    }
                }
                None => {
                    let value = match known.coming.last() {
                        _ if action == Action::ChangeKeys => if self.needs_shortcut() { "None".into() } else { go.to_string() },
                        Some((l, share)) => format!("{} {:.0}%", l.name, share * 100.0),
                        None => known.chosen.name.to_string(),
                    };
                    let w = look.width(&value, 14.0);
                    let soft = look.soft();
                    look.text(&mut pix, &value, right - 34.0 - w, y + 12.0, 14.0, soft, false);
                    look.line(&mut pix, &[(right - 23.0, y + 17.0), (right - 18.0, y + 22.0), (right - 23.0, y + 27.0)], soft, 1.6);
                }
            }
        }
        self.button(look, &mut pix, "Quit Spee", right, SHADOW + end + 14.0, Action::Quit, false);
        (pix, tall)
    }

    /// How many rows the list shows.
    fn fits(&self) -> usize {
        // The glass grows downwards from where the settings were, in the middle of the screen.
        (((self.room / 2.0 + 16.0) / ROW) as usize).clamp(4, 9)
    }

    fn list_height(&self) -> f32 {
        HEAD + 46.0 + self.fits() as f32 * ROW + PAD
    }

    fn languages(&mut self, look: &mut Look, known: &Languages) -> (Pixmap, f32) {
        let c = look.colours();
        let soft = look.soft();
        let (left, right, inner) = (SHADOW + PAD, SHADOW + WIDTH - PAD, WIDTH - 2.0 * PAD);
        let fits = self.fits();
        let list = HEAD + 46.0;
        let mut pix = look.canvas(WIDTH + 2.0 * SHADOW, self.list_height() + 2.0 * SHADOW);
        // The search field.
        let y = SHADOW + HEAD;
        look.wash(&mut pix, left, y, inner, 34.0, 17.0, 0.08);
        let w = if self.query.is_empty() {
            look.text(&mut pix, &format!("Type to search {} languages", ALL.len()), left + 18.0, y + 7.0, 14.0, soft, false);
            0.0
        } else {
            look.text(&mut pix, &self.query, left + 18.0, y + 7.0, 14.0, c.ink, false)
        };
        look.round(&mut pix, left + 16.0 + w, y + 9.0, 1.5, 16.0, 0.0, c.ink);

        let rows = self.rows();
        self.lines = (rows.len(), fits);
        self.scroll = self.scroll.min(rows.len().saturating_sub(fits));
        look.card(&mut pix, left, SHADOW + list, inner, fits as f32 * ROW);
        if rows.is_empty() {
            look.text(&mut pix, "No language of that name.", left + 18.0, SHADOW + list + 12.0, 14.0, soft, false);
        }
        for (i, row) in rows.iter().skip(self.scroll).take(fits).enumerate() {
            let y = SHADOW + list + i as f32 * ROW;
            let l = match row {
                Row::Title(t) => {
                    look.text(&mut pix, t, left + 18.0, y + 17.0, 12.0, soft, true);
                    continue;
                }
                Row::Of(l) => *l,
            };
            self.row(look, &mut pix, y, ROW, Action::Pick(l));
            let coming = known.coming.iter().find(|(o, _)| o.file == l.file);
            let edge = if l == known.chosen && l.installed() {
                look.line(&mut pix, &[(right - 31.0, y + 22.5), (right - 26.5, y + 27.0), (right - 18.0, y + 17.0)], c.ink, 2.0);
                right - 34.0
            } else if let Some((_, share)) = coming {
                look.wash(&mut pix, left + 18.0, y + ROW - 7.0, inner - 36.0, 3.0, 1.5, 0.12);
                look.round(&mut pix, left + 18.0, y + ROW - 7.0, ((inner - 36.0) * share).max(3.0), 3.0, 1.5, c.ink);
                self.button(look, &mut pix, "Stop", right - 10.0, y + 5.0, Action::StopDownload(l), false)
            } else if !l.installed() {
                let size = format!("{} MB", l.size.div_ceil(1_000_000));
                let x = right - 32.0;
                look.line(&mut pix, &[(x + 7.0, y + 15.0), (x + 7.0, y + 25.0)], soft, 1.6);
                look.line(&mut pix, &[(x + 3.0, y + 21.5), (x + 7.0, y + 25.5), (x + 11.0, y + 21.5)], soft, 1.6);
                look.line(&mut pix, &[(x + 2.0, y + 29.0), (x + 12.0, y + 29.0)], soft, 1.6);
                let w = look.width(&size, 13.0);
                look.text(&mut pix, &size, x - 8.0 - w, y + 12.5, 13.0, soft, false);
                x - 8.0 - w
            } else if !l.comes_with_spee() && l.file != known.chosen.file && (self.hover == Some(Action::Pick(l)) || self.hover == Some(Action::Remove(l)) || self.ringed(Action::Pick(l))) {
                self.button(look, &mut pix, "Remove", right - 10.0, y + 7.0, Action::Remove(l), false)
            } else {
                right - 18.0
            };
            let name = look.text(&mut pix, l.name, left + 18.0, y + 12.0, 14.0, c.ink, false);
            let failed = known.failed == Some(l);
            let lacks = format!("Needs a font: {}", l.fonts());
            let note = if failed { "Couldn’t download. Try again." } else if look.writes(l.own) { l.own } else { &lacks };
            let x = left + 18.0 + name + 10.0;
            // The own name only where it says something new and has room.
            if note != l.name && x + look.width(note, 13.0) < edge - 8.0 {
                look.text(&mut pix, note, x, y + 12.5, 13.0, soft, false);
            }
        }
        if rows.len() > fits {
            let track = fits as f32 * ROW - 24.0;
            let h = (track * fits as f32 / rows.len() as f32).max(24.0);
            look.wash(&mut pix, right - 5.0, SHADOW + list + 12.0 + (track - h) * self.scroll as f32 / (rows.len() - fits) as f32, 3.0, h, 1.5, 0.35);
        }
        (pix, self.list_height())
    }
}

/// A switch, 40 by 24, with its knob at `at` from 0 (off) to 1.
fn switch(look: &mut Look, pix: &mut Pixmap, x: f32, y: f32, at: f32) {
    let (on, off) = (look.colours().surface, look.soft());
    look.wash(pix, x, y, 40.0, 24.0, 12.0, 0.10);
    look.outline(pix, x + 0.75, y + 0.75, 38.5, 22.5, 11.25, off, 1.5);
    look.wash(pix, x, y, 40.0, 24.0, 12.0, at);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * at) as u8;
    let size = 14.0 + 4.0 * at;
    look.round(pix, x + 12.0 + 16.0 * at - size / 2.0, y + 12.0 - size / 2.0, size, size, size / 2.0, (mix(off.0, on.0), mix(off.1, on.1), mix(off.2, on.2)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that changed its size showed half a page until the desktop had followed.
    #[test]
    fn pages_change_places_in_a_picture_of_one_size() {
        let known = Languages { newer: Newer::Unknown, chosen: &ALL[0], coming: vec![], failed: None };
        for still in [false, true] {
            let mut look = Look::new(1.0);
            look.still = still;
            let mut w = Window::new(Top::NoText);
            let size = |p: Pixmap| (p.width(), p.height());
            let first = size(w.draw(&mut look, "Super+Z", &known));
            let low = w.glass;
            for a in [Action::Languages, Action::Back] {
                w.act(a);
                assert_eq!(size(w.draw(&mut look, "Super+Z", &known)), first);
                assert_eq!(w.moving, !still, "motion only when it is wanted");
                let began = Instant::now();
                while w.moving {
                    assert_eq!(size(w.next(&mut look, "Super+Z", &known)), first);
                    assert!(began.elapsed().as_secs() < 5, "it ends");
                }
                assert_eq!(w.glass > low, a == Action::Languages);
            }
            assert_eq!(w.glass, low);
        }
    }
}
