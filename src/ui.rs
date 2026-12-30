//! What Spee shows: the strip at the bottom of the screen, and the small window opened from the app menu.
//! The strip is an X11 window the window manager does not manage, so it can place itself and never takes the focus.

use crate::core::{Problem, View};
use crate::draw::{Glass, Look, Piece::*, SHADOW};
use crate::{Msg, Setting};
use std::sync::{mpsc::Sender, Arc};
use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::WmSizeHints;
use x11rb::protocol::{randr::ConnectionExt as _, shape, shape::ConnectionExt as _, xproto::*, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type R<T> = Result<T, Box<dyn std::error::Error>>;

/// The strip while listening: just high enough for the bars.
const PILL: f32 = 32.0;
const BARS: usize = 7;
/// Space between the glass's round ends and what is on it.
const SIDE: f32 = 16.0;
/// Room for the cross at the right end.
const CROSS: f32 = 24.0;
const CAPTION: f32 = 560.0;
const MARGIN: f32 = 28.0;
const CAPTION_LINES: usize = 3;
const WINDOW: f32 = 460.0;
const WINDOW_LINES: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Cancel,
    Copy,
    SetShortcut,
    /// Adds or removes the add-on.
    Sublime,
    Quit,
}

/// What the window is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    LastText(String),
    NoText,
    NoShortcut,
}

struct Window_ {
    id: Window,
    gc: Gcontext,
    page: Page,
    copied: bool,
    /// The add-on could not be written.
    refused: bool,
    focus: usize,
    scroll: usize,
    lines: usize,
    /// Left edge, width and action of each button, before scaling, and the row's top.
    buttons: Vec<(f32, f32, Action)>,
    row: f32,
}

pub struct Ui {
    x: Arc<RustConnection>,
    screen: Screen,
    strip: Window,
    gc: Gcontext,
    pub look: Look,
    /// The shortcuts as the user set them.
    pub keys: (String, String),
    size: (u16, u16),
    mapped: bool,
    level: f32,
    drawn: Option<(View, [u8; BARS], String, usize)>,
    cancel_from: f32,
    /// First byte of the caption that is still on show. It only moves on by whole lines, so words stay put.
    caption_from: usize,
    window: Option<Window_>,
    delete: Atom,
    protocols: Atom,
    blur: Atom,
}

impl Ui {
    pub fn new(tx: Sender<Msg>) -> R<Ui> {
        let (x, n) = x11rb::connect(None)?;
        let screen = x.setup().roots[n].clone();
        let visual = screen.allowed_depths.iter().find(|d| d.depth == 32).and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR));
        let visual = visual.ok_or("no transparent windows")?.visual_id;
        let (map, strip, gc) = (x.generate_id()?, x.generate_id()?, x.generate_id()?);
        x.create_colormap(ColormapAlloc::NONE, map, screen.root, visual)?;
        let aux = CreateWindowAux::new()
            .override_redirect(1)
            .colormap(map)
            .border_pixel(0)
            .background_pixel(0)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_RELEASE);
        x.create_window(32, strip, screen.root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)?;
        x.change_property8(PropMode::REPLACE, strip, AtomEnum::WM_NAME, AtomEnum::STRING, b"Spee")?;
        x.change_property8(PropMode::REPLACE, strip, AtomEnum::WM_CLASS, AtomEnum::STRING, b"spee\0Spee\0")?;
        x.create_gc(gc, strip, &CreateGCAux::new())?;
        let delete = x.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        let protocols = x.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        // KDE, and window effects programs on X11, blur the region named here.
        let blur = x.intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION")?.reply()?.atom;
        let blurred = x.list_properties(screen.root)?.reply()?.atoms.contains(&blur);
        let mut look = Look::new(scale(&x, screen.root).unwrap_or(1.0));
        look.blurred = blurred;
        crate::debug(|| format!("blur behind: {blurred}"));
        let x = Arc::new(x);
        let events = x.clone();
        std::thread::spawn(move || {
            while events.wait_for_event().is_ok_and(|e| tx.send(Msg::Ui(e)).is_ok()) {}
            let _ = tx.send(Msg::ScreenGone);
        });
        Ok(Ui {
            x,
            screen,
            strip,
            gc,
            look,
            keys: ("Super+Z".into(), "Super+Shift+Z".into()),
            size: (1, 1),
            mapped: false,
            level: 0.0,
            drawn: None,
            cancel_from: 0.0,
            caption_from: 0,
            window: None,
            delete,
            protocols,
            blur,
        })
    }

    pub fn set(&mut self, s: &Setting) {
        match s {
            Setting::Dark(on) => self.look.dark = *on,
            Setting::Contrast(on) => self.look.plain = *on,
            Setting::Still(on) => self.look.still = *on,
            Setting::Font(f) => self.look.family.clone_from(f),
        }
        self.drawn = None;
        self.paint_window();
    }

    /// The microphone level (RMS), smoothed on the way down.
    pub fn level(&mut self, rms: f32) {
        let l = ((20.0 * rms.max(1e-6).log10() + 55.0) / 35.0).clamp(0.0, 1.0);
        self.level = l.max(self.level * 0.8);
    }

    pub fn event(&mut self, e: &Event) -> Option<Action> {
        let scale = self.look.scale;
        match e {
            Event::ButtonRelease(b) if b.event == self.strip && b.detail == 1 => {
                (self.cancel_from > 0.0 && b.event_x as f32 >= self.cancel_from * scale).then_some(Action::Cancel)
            }
            Event::Expose(x) if x.window == self.strip => {
                self.drawn = None;
                None
            }
            Event::Expose(_) => {
                self.paint_window();
                None
            }
            Event::ClientMessage(m) if m.data.as_data32()[0] == self.delete => {
                self.close_window();
                None
            }
            Event::ButtonPress(b) => {
                let w = self.window.as_mut()?;
                match b.detail {
                    1 => {
                        let (x, y) = (b.event_x as f32 / scale, b.event_y as f32 / scale);
                        if y < w.row || y > w.row + 32.0 {
                            return None;
                        }
                        let i = w.buttons.iter().position(|(l, n, _)| x >= *l && x <= l + n)?;
                        w.focus = i;
                        Some(w.buttons[i].2)
                    }
                    4 | 5 => {
                        self.scroll(if b.detail == 5 { 3 } else { -3 });
                        None
                    }
                    _ => None,
                }
            }
            Event::KeyPress(k) => self.window_key(k),
            _ => None,
        }
    }

    pub fn shown(&self) -> bool {
        self.mapped
    }

    // The strip

    /// Shows the strip for this state. `words` are given when the app cannot show them itself, with the number of
    /// bytes that will not change any more.
    pub fn show(&mut self, view: View, words: Option<(&str, usize)>) {
        if let Err(e) = self.try_show(view, words.unwrap_or(("", 0))) {
            crate::debug(|| format!("strip: {e}"));
        }
    }

    fn try_show(&mut self, view: View, words: (&str, usize)) -> R<()> {
        if view == View::Hidden {
            self.level = 0.0;
            self.drawn = None;
            self.caption_from = 0;
            if self.mapped {
                self.mapped = false;
                self.x.unmap_window(self.strip)?;
                self.x.flush()?;
            }
            return Ok(());
        }
        let live = matches!(view, View::Listening | View::Held);
        // With reduced motion there are only three levels.
        let level = if self.look.still { (self.level * 2.0).round() / 2.0 } else { self.level };
        let bars = [0.35, 0.7, 0.5, 1.0, 0.6, 0.85, 0.4].map(|w| (3.0 + 15.0 * w * if live { level } else { 0.0 }) as u8);
        // Without motion the line does not shrink, so there is nothing new to draw either.
        let view = match view {
            View::Countdown(_, n) if self.look.still => View::Countdown(1.0, n),
            v => v,
        };
        if !self.mapped {
            self.rescale();
        }
        if self.drawn.as_ref().is_some_and(|d| (d.0, d.1, d.2.as_str(), d.3) == (view, bars, words.0, words.1)) {
            return Ok(());
        }
        let pix = self.draw(view, bars, words);
        let (w, h) = (pix.width() as u16, pix.height() as u16);
        if !self.mapped || self.size != (w, h) {
            let (sx, sy, sw, sh) = self.monitor()?;
            let y = sy + sh - h as i32 - ((MARGIN - SHADOW) * self.look.scale) as i32;
            let aux = ConfigureWindowAux::new().x(sx + (sw - w as i32) / 2).y(y).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE);
            self.x.configure_window(self.strip, &aux)?;
            // Clicks on the shadow belong to whatever is below it.
            let m = (SHADOW * self.look.scale) as i16;
            let glass = Rectangle { x: m, y: m, width: w - 2 * m as u16, height: h - 2 * m as u16 };
            self.x.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, self.strip, 0, 0, &[glass])?;
            self.x.change_property32(PropMode::REPLACE, self.strip, self.blur, AtomEnum::CARDINAL, &round_region(glass, Look::radius(glass.height as f32 / self.look.scale) * self.look.scale))?;
        }
        let first = !self.mapped;
        if first {
            self.x.map_window(self.strip)?;
        }
        (self.size, self.mapped, self.drawn) = ((w, h), true, Some((view, bars, words.0.to_string(), words.1)));
        self.blit(self.strip, self.gc, 32, pix)?;
        if first {
            // Waits for the X server, so the time in the log is the real one.
            self.x.get_input_focus()?.reply()?;
        }
        Ok(())
    }

    fn blit(&self, win: Window, gc: Gcontext, depth: u8, pix: Pixmap) -> R<()> {
        let (w, h) = (pix.width() as usize, pix.height() as usize);
        // X11 wants blue first.
        let mut data = pix.take();
        data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let rows = ((self.x.maximum_request_bytes() - 64) / (w * 4)).min(h);
        for (i, part) in data.chunks(rows * w * 4).enumerate() {
            self.x.put_image(ImageFormat::Z_PIXMAP, win, gc, w as u16, (part.len() / (w * 4)) as u16, 0, (i * rows) as i16, 0, depth, part)?;
        }
        self.x.flush()?;
        Ok(())
    }

    /// The middle of the focused window. Wayland only tells for older apps.
    fn focused(&self) -> Option<(i16, i16)> {
        let a = self.x.intern_atom(true, b"_NET_ACTIVE_WINDOW").ok()?.reply().ok()?.atom;
        let w = self.x.get_property(false, self.screen.root, a, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?.value32()?.next().filter(|w| *w != 0)?;
        let g = self.x.get_geometry(w).ok()?.reply().ok()?;
        let p = self.x.translate_coordinates(w, self.screen.root, g.width as i16 / 2, g.height as i16 / 2).ok()?.reply().ok()?;
        Some((p.dst_x, p.dst_y))
    }

    /// Follows the text size and screen scaling the desktop tells X11 programs.
    fn rescale(&mut self) {
        if let Some(s) = scale(&self.x, self.screen.root) {
            self.look.scale = s;
        }
    }

    /// The screen with the focused window, or the main one: x, y, width, height.
    fn monitor(&self) -> R<(i32, i32, i32, i32)> {
        let m = self.x.randr_get_monitors(self.screen.root, true)?.reply()?.monitors;
        let focused = self.focused().and_then(|(x, y)| m.iter().find(|m| (m.x..m.x + m.width as i16).contains(&x) && (m.y..m.y + m.height as i16).contains(&y)));
        let m = focused.or(m.iter().find(|m| m.primary)).or(m.first()).ok_or("no screen")?;
        Ok((m.x as i32, m.y as i32, m.width as i32, m.height as i32))
    }

    fn draw(&mut self, view: View, bars: [u8; BARS], (words, sure): (&str, usize)) -> Pixmap {
        let ink = self.look.colours().ink;
        let go = self.keys.0.clone();
        self.cancel_from = 0.0;
        let message = match view {
            View::Welcome => {
                let p = [Text("Press"), Key(&go), Text("and speak. Press it again to finish.")];
                let w = self.look.pieces_width(&p) + 2.0 * SIDE;
                let mut pix = self.look.panel(w, 40.0, Glass::Text);
                self.look.pieces(&mut pix, &p, SHADOW + SIDE, SHADOW + 10.0, ink);
                return pix;
            }
            View::Problem(p) => Some(problem(p, &go)),
            View::Muted => Some(("Your microphone is muted.", "Unmute it and start talking.".to_string())),
            _ => None,
        };
        if let Some((a, b)) = message {
            let cross = if view == View::Muted { CROSS } else { 0.0 };
            let w = self.look.width(a, 14.0).max(self.look.width(&b, 14.0)) + 1.0 + 2.0 * SIDE + cross;
            let mut pix = self.look.panel(w, 58.0, Glass::Text);
            self.look.text(&mut pix, a, SHADOW + SIDE, SHADOW + 9.0, 14.0, ink, true);
            self.look.text(&mut pix, &b, SHADOW + SIDE, SHADOW + 29.0, 14.0, ink, false);
            if cross > 0.0 {
                self.cancel(&mut pix, SHADOW + w, SHADOW + 29.0);
            }
            return pix;
        }
        let label = match view {
            View::StartingMic => "Starting microphone".to_string(),
            View::Countdown(_, n) if self.look.still => format!("Finishing in {n}"),
            View::Countdown(..) => "Keep talking to continue".to_string(),
            View::Finishing => "Finishing".to_string(),
            _ => String::new(),
        };
        let wave = BARS as f32 * 5.0 - 2.0;
        let (mut pix, width, middle) = if words.is_empty() {
            let text = if label.is_empty() { 0.0 } else { self.look.width(&label, 13.0) + 10.0 };
            let w = SIDE + wave + text + CROSS + 6.0;
            (self.look.panel(w, PILL, if label.is_empty() { Glass::Clear } else { Glass::Text }), w, SHADOW + PILL / 2.0)
        } else {
            self.caption(words, sure)
        };
        let left = SHADOW + SIDE;
        for (i, b) in bars.iter().enumerate() {
            let h = *b as f32;
            self.look.round(&mut pix, left + i as f32 * 5.0, middle - h / 2.0, 3.0, h, 1.5, ink);
        }
        if !label.is_empty() {
            self.look.text(&mut pix, &label, left + wave + 10.0, middle - 10.0, 13.0, ink, false);
        }
        self.cancel(&mut pix, SHADOW + width, middle);
        if let (View::Countdown(share, _), false) = (view, self.look.still) {
            // Kept inside the round ends.
            let h = pix.height() as f32 / self.look.scale - SHADOW;
            self.look.round(&mut pix, SHADOW + 18.0, h - 4.5, (width - 36.0) * share, 2.0, 1.0, ink);
        }
        pix
    }

    /// The cross that cancels, in the glass that ends at `right`. All of that end can be clicked.
    fn cancel(&mut self, pix: &mut Pixmap, right: f32, y: f32) {
        let x = right - 17.0;
        self.look.cross(pix, x, y, self.look.colours().ink);
        self.cancel_from = x - 13.0;
    }

    /// The strip grown to hold up to three lines of words.
    fn caption(&mut self, words: &str, sure: usize) -> (Pixmap, f32, f32) {
        const LINE: f32 = 25.0;
        if self.caption_from > sure || !words.is_char_boundary(self.caption_from) {
            self.caption_from = 0;
        }
        let mut b = self.look.block(&words[self.caption_from..], 17.0, LINE, Some(CAPTION - 2.0 * SIDE));
        if b.lines > CAPTION_LINES {
            let next = self.caption_from + b.starts[b.lines - CAPTION_LINES];
            if next <= sure {
                self.caption_from = next;
                b = self.look.block(&words[next..], 17.0, LINE, Some(CAPTION - 2.0 * SIDE));
            }
        }
        let n = b.lines.clamp(1, CAPTION_LINES);
        let top = 10.0 + n as f32 * LINE;
        let mut pix = self.look.panel(CAPTION, top + PILL, Glass::Text);
        let loose = sure.saturating_sub(self.caption_from);
        self.look.put(&mut pix, &b, SHADOW + SIDE, SHADOW + 10.0, self.look.colours().ink, b.lines - n..b.lines, loose);
        (pix, CAPTION, SHADOW + top + PILL / 2.0)
    }

    // The window

    /// Opens the window, or brings it up to date. `startup` lets the desktop give it the focus.
    pub fn open_window(&mut self, page: Page, startup: &str) {
        self.close_window();
        if let Err(e) = self.try_open(page, startup) {
            crate::debug(|| format!("window: {e}"));
        }
    }

    fn try_open(&mut self, page: Page, startup: &str) -> R<()> {
        let (id, gc) = (self.x.generate_id()?, self.x.generate_id()?);
        let s = &self.screen;
        let aux = CreateWindowAux::new()
            .background_pixel(if self.look.dark { s.black_pixel } else { s.white_pixel })
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::KEY_PRESS);
        self.x.create_window(s.root_depth, id, s.root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, s.root_visual, &aux)?;
        self.x.create_gc(gc, id, &CreateGCAux::new())?;
        self.window = Some(Window_ { id, gc, page, copied: false, refused: false, focus: 0, scroll: 0, lines: 0, buttons: vec![], row: 0.0 });
        let pix = self.draw_window().ok_or("no window")?;
        let (w, h) = (pix.width(), pix.height());
        let (sx, sy, sw, sh) = self.monitor()?;
        let at = (sx + (sw - w as i32) / 2, sy + (sh - h as i32) / 2);
        self.x.configure_window(id, &ConfigureWindowAux::new().x(at.0).y(at.1).width(w).height(h))?;
        let size = Some((w as i32, h as i32));
        WmSizeHints { min_size: size, max_size: size, ..Default::default() }.set_normal_hints(&self.x, id)?;
        self.x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, b"Spee")?;
        self.x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, b"org.spee.Spee\0org.spee.Spee\0")?;
        self.x.change_property32(PropMode::REPLACE, id, self.protocols, AtomEnum::ATOM, &[self.delete])?;
        if !startup.is_empty() {
            let (sid, utf8) = (self.x.intern_atom(false, b"_NET_STARTUP_ID")?.reply()?.atom, self.x.intern_atom(false, b"UTF8_STRING")?.reply()?.atom);
            self.x.change_property8(PropMode::REPLACE, id, sid, utf8, startup.as_bytes())?;
        }
        self.x.map_window(id)?;
        // The user just asked for this window, so it may take the focus.
        let active = self.x.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
        let ask = ClientMessageEvent::new(32, id, active, [2, 0, 0, 0, 0]);
        self.x.send_event(false, self.screen.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ask)?;
        self.x.flush()?;
        Ok(())
    }

    pub fn close_window(&mut self) {
        if let Some(w) = self.window.take() {
            let _ = self.x.destroy_window(w.id);
            let _ = self.x.flush();
        }
    }

    pub fn copied(&mut self) {
        if let Some(w) = &mut self.window {
            w.copied = true;
        }
        self.paint_window();
    }

    pub fn sublime(&mut self, ok: bool) {
        if let Some(w) = &mut self.window {
            w.refused = !ok;
        }
        self.paint_window();
    }

    fn paint_window(&mut self) {
        if let Some(pix) = self.draw_window() {
            let w = self.window.as_ref().expect("just drawn");
            let _ = self.blit(w.id, w.gc, self.screen.root_depth, pix);
        }
    }

    fn scroll(&mut self, by: isize) {
        if let Some(w) = &mut self.window {
            w.scroll = w.scroll.saturating_add_signed(by).min(w.lines.saturating_sub(WINDOW_LINES));
        }
        self.paint_window();
    }

    fn window_key(&mut self, k: &KeyPressEvent) -> Option<Action> {
        crate::debug(|| format!("window key {}", k.detail));
        let shift = u16::from(k.state) & u16::from(KeyButMask::SHIFT) != 0;
        let ctrl = u16::from(k.state) & u16::from(KeyButMask::CONTROL) != 0;
        let w = self.window.as_mut()?;
        let n = w.buttons.len();
        // Key positions are the same on every Linux X server.
        match k.detail {
            9 => self.close_window(),
            // Tab, Left, Right
            23 | 113 | 114 => {
                w.focus = (w.focus + if shift || k.detail == 113 { n - 1 } else { 1 }) % n;
                self.paint_window();
            }
            // Enter, Space
            36 | 65 | 104 => return Some(w.buttons[w.focus].2),
            111 => self.scroll(-1),
            116 => self.scroll(1),
            112 => self.scroll(1 - WINDOW_LINES as isize),
            117 => self.scroll(WINDOW_LINES as isize - 1),
            54 if ctrl => return w.buttons.iter().find(|b| b.2 == Action::Copy).map(|b| b.2),
            _ => {}
        }
        None
    }

    fn draw_window(&mut self) -> Option<Pixmap> {
        const LINE: f32 = 23.0;
        let w = self.window.as_ref()?;
        let c = self.look.colours();
        let go = self.keys.0.clone();
        let (text, mut buttons): (Option<&str>, Vec<(&str, Action)>) = match &w.page {
            Page::LastText(t) => (Some(t), vec![(if w.copied { "Copied" } else { "Copy" }, Action::Copy), ("Quit Spee", Action::Quit)]),
            Page::NoText => (None, vec![("Quit Spee", Action::Quit)]),
            Page::NoShortcut => (Some("Spee needs a shortcut to start."), vec![("Set shortcut", Action::SetShortcut), ("Quit Spee", Action::Quit)]),
        };
        if let (Some(there), false) = (crate::sublime::added(), w.page == Page::NoShortcut) {
            let label = match (w.refused, there) {
                (true, _) => "Couldn’t add to Sublime Text",
                (_, true) => "Remove from Sublime Text",
                _ => "Add to Sublime Text",
            };
            buttons.push((label, Action::Sublime));
        }
        let block = text.map(|t| self.look.block(t, 16.0, LINE, Some(WINDOW - 36.0)));
        let lines = block.as_ref().map_or(1, |b| b.lines).max(1);
        let shown = lines.min(WINDOW_LINES);
        let row = 16.0 + shown as f32 * LINE + 14.0;
        let mut pix = self.look.canvas(WINDOW, row + 48.0);
        pix.fill(tiny_skia::Color::from_rgba8(c.surface.0, c.surface.1, c.surface.2, 255));
        let from = w.scroll.min(lines - shown);
        match &block {
            Some(b) => drop(self.look.put(&mut pix, b, 18.0, 16.0, c.ink, from..from + shown, usize::MAX)),
            None => drop(self.look.pieces(&mut pix, &[Text("No text yet. Press"), Key(&go), Text("and start speaking.")], 18.0, 17.0, c.ink)),
        }
        if lines > shown {
            let track = shown as f32 * LINE;
            let h = track * shown as f32 / lines as f32;
            let y = 16.0 + (track - h) * from as f32 / (lines - shown) as f32;
            self.look.round(&mut pix, WINDOW - 9.0, y, 4.0, h, 2.0, c.line);
        }
        // The first button is the main one, at the right end.
        let (mut x, mut placed) = (WINDOW - 18.0, vec![]);
        for (i, (label, action)) in buttons.into_iter().enumerate() {
            let n = self.look.width(label, 14.0) + 26.0;
            x -= n;
            self.look.outline(&mut pix, x, row, n, 32.0, 6.0, c.line, 1.0);
            if i == w.focus {
                self.look.outline(&mut pix, x, row, n, 32.0, 6.0, c.ink, 2.0);
            }
            self.look.text(&mut pix, label, x + 13.0, row + 6.0, 14.0, c.ink, false);
            placed.push((x, n, action));
            x -= 10.0;
        }
        let w = self.window.as_mut()?;
        (w.buttons, w.row, w.lines) = (placed, row, lines);
        Some(pix)
    }
}

fn scale(x: &RustConnection, root: Window) -> Option<f32> {
    let res = x.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16).ok()?.reply().ok()?.value;
    let dpi = String::from_utf8_lossy(&res).lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok())?;
    Some((dpi / 96.0).clamp(1.0, 4.0))
}

/// A round-ended area as a list of rectangles, one per row at the ends, so no blur shows outside the glass.
fn round_region(r: Rectangle, radius: f32) -> Vec<u32> {
    let (x, y, w, h) = (r.x as u32, r.y as u32, r.width as u32, r.height as u32);
    let n = radius as u32;
    let mut v = vec![x, y + n, w, h.saturating_sub(2 * n)];
    for i in 0..n {
        let d = radius - i as f32 - 0.5;
        let cut = (radius - (radius * radius - d * d).max(0.0).sqrt()).ceil() as u32;
        v.extend([x + cut, y + i, w - 2 * cut, 1, x + cut, y + h - 1 - i, w - 2 * cut, 1]);
    }
    v
}

/// The exact wording of.
fn problem(p: Problem, key: &str) -> (&'static str, String) {
    let (a, b) = match p {
        Problem::NotInserted => ("Couldn’t insert the text here.", "It’s on your clipboard. Paste it where you want it."),
        Problem::Password => ("This is a password field.", "Spee doesn’t type into these."),
        Problem::NoMic => return ("No microphone found.", format!("Connect one and press {key} again.")),
        Problem::MicLost => ("The microphone was disconnected.", "Everything you said before that was inserted."),
        Problem::EngineFailed => ("Speech recognition stopped.", "The words so far were inserted. Check the end."),
        Problem::ModelDamaged => ("Spee’s speech model is damaged.", "Install Spee again to fix it."),
    };
    (a, b.to_string())
}
