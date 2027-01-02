//! What Spee shows: the strip at the bottom of the screen, and the small window opened from the app menu.
//! The strip is an X11 window the window manager does not manage, so it can place itself and never takes the focus.

use crate::core::{Problem, View};
use crate::draw::{ease, Glass, Look, Piece::*, SHADOW};
use crate::keys::{Keys, Pressed};
use crate::window::{self, Action, Key as Press, Top};
use crate::{languages, Msg, Setting};
use std::sync::{mpsc::Sender, Arc};
use std::time::Instant;
use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification::UserSpecified};
use x11rb::protocol::{randr::ConnectionExt as _, shape, shape::ConnectionExt as _, xproto::*, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type R<T> = Result<T, Box<dyn std::error::Error>>;

/// The strip while listening: just high enough for the bars.
const PILL: f32 = 40.0;
const BARS: usize = 7;
/// Width of a bar, and from one to the next.
const BAR: f32 = 3.5;
const STEP: f32 = 6.0;
/// Space between the glass's round ends and what is on it.
const SIDE: f32 = 18.0;
/// Room for the cross at the right end.
const CROSS: f32 = 32.0;
const CAPTION: f32 = 560.0;
const MARGIN: f32 = 28.0;
const CAPTION_LINES: usize = 3;
/// How long the strip takes to come and to go (s).
const COME: f32 = 0.2;
const GO: f32 = 0.16;
/// How long the cross takes to light up under the mouse (s).
const GLOW: f32 = 0.14;

struct Open {
    id: Window,
    gc: Gcontext,
    size: (u16, u16),
    /// Height of the glass in it.
    glass: u16,
    /// Height the desktop was told, which leaves out the empty room below the glass.
    told: u16,
    /// Where it opens.
    at: (i32, i32),
    /// The keyboard is ours while the user presses a new shortcut, or whoever has those keys would get them.
    grabbed: bool,
    in_it: window::Window,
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
    /// Where it ends on the screen.
    right: i32,
    mapped: bool,
    level: f32,
    drawn: Option<(View, [u8; BARS], String, usize)>,
    cancel_from: f32,
    /// The mouse is on the strip's cross since, and holds it down.
    over: Option<Instant>,
    held: bool,
    /// The cross was still lighting up in the last picture.
    glowing: bool,
    /// First byte of the caption that is still on show. It only moves on by whole lines, so words stay put.
    caption_from: usize,
    /// When the strip came, until it is in place, and when it began to go.
    coming: Option<Instant>,
    going: Option<Instant>,
    /// Its last picture.
    face: Option<Pixmap>,
    /// No compositing: what should be clear would be black.
    opaque: bool,
    window: Option<Open>,
    /// When the window's last moving picture was drawn.
    ticked: Instant,
    pub languages: window::Languages,
    visual: Visualid,
    map: Colormap,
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
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::ENTER_WINDOW | EventMask::LEAVE_WINDOW);
        x.create_window(32, strip, screen.root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)?;
        x.change_property8(PropMode::REPLACE, strip, AtomEnum::WM_NAME, AtomEnum::STRING, b"Spee")?;
        x.change_property8(PropMode::REPLACE, strip, AtomEnum::WM_CLASS, AtomEnum::STRING, b"spee\0Spee\0")?;
        // Sway and its relatives give the keyboard to a window like this one unless it says what it is. The app must keep it.
        let kind = x.intern_atom(false, b"_NET_WM_WINDOW_TYPE")?.reply()?.atom;
        let notice = x.intern_atom(false, b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?.reply()?.atom;
        x.change_property32(PropMode::REPLACE, strip, kind, AtomEnum::ATOM, &[notice])?;
        x.change_property32(PropMode::REPLACE, strip, AtomEnum::WM_HINTS, AtomEnum::WM_HINTS, &[1, 0, 0, 0, 0, 0, 0, 0, 0])?;
        x.create_gc(gc, strip, &CreateGCAux::new())?;
        let delete = x.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        let protocols = x.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        // KDE, and window effects programs on X11, blur the region named here.
        let blur = x.intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION")?.reply()?.atom;
        let blurred = x.list_properties(screen.root)?.reply()?.atoms.contains(&blur);
        let composer = x.intern_atom(false, format!("_NET_WM_CM_S{n}").as_bytes())?.reply()?.atom;
        let opaque = std::env::var_os("WAYLAND_DISPLAY").is_none() && x.get_selection_owner(composer)?.reply()?.owner == x11rb::NONE;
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
            right: 0,
            mapped: false,
            level: 0.0,
            drawn: None,
            cancel_from: 0.0,
            over: None,
            held: false,
            glowing: false,
            caption_from: 0,
            coming: None,
            going: None,
            face: None,
            opaque,
            window: None,
            ticked: Instant::now(),
            languages: window::Languages { newer: crate::update::Newer::Unknown, chosen: languages::chosen(), coming: vec![], failed: None },
            visual,
            map,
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
                self.point((b.event_x, b.event_y), false);
                self.over.map(|_| Action::Cancel)
            }
            Event::ButtonPress(b) if b.event == self.strip => {
                self.point((b.event_x, b.event_y), b.detail == 1);
                None
            }
            Event::MotionNotify(m) if m.event == self.strip => {
                self.point((m.event_x, m.event_y), self.held);
                None
            }
            Event::EnterNotify(m) if m.event == self.strip => {
                self.point((m.event_x, m.event_y), self.held);
                None
            }
            Event::LeaveNotify(m) if m.event == self.strip => {
                // A press also reports this, although the mouse is still there. While it is held, its moves tell.
                if m.mode == NotifyMode::NORMAL && !self.held {
                    self.point((-1, -1), false);
                }
                None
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
                        let a = w.in_it.click(b.event_x as f32 / scale, b.event_y as f32 / scale);
                        return self.pressed(a, Some(b));
                    }
                    4 | 5 => w.in_it.scroll(if b.detail == 5 { 2 } else { -2 }),
                    _ => return None,
                }
                self.paint_window();
                None
            }
            Event::MotionNotify(m) => {
                if self.window.as_mut()?.in_it.hover(m.event_x as f32 / scale, m.event_y as f32 / scale) {
                    self.paint_window();
                }
                None
            }
            Event::LeaveNotify(_) => {
                if self.window.as_mut()?.in_it.hover(-1.0, -1.0) {
                    self.paint_window();
                }
                None
            }
            // Our own grab reports this too.
            Event::FocusOut(f) if ![NotifyMode::GRAB, NotifyMode::UNGRAB].contains(&f.mode) => {
                let w = self.window.as_mut()?;
                if w.in_it.listening() {
                    w.in_it.stop_listening();
                    self.paint_window();
                }
                None
            }
            Event::KeyPress(k) => self.window_key(k),
            _ => None,
        }
    }

    /// The mouse is at this place on the strip, or outside it.
    fn point(&mut self, (x, y): (i16, i16), held: bool) {
        let inside = (0..self.size.0 as i16).contains(&x) && (0..self.size.1 as i16).contains(&y);
        let on = inside && self.cancel_from > 0.0 && x as f32 >= self.cancel_from * self.look.scale;
        let over = on.then(|| self.over.unwrap_or_else(Instant::now));
        if (over, held && on) != (self.over, self.held) {
            (self.over, self.held) = (over, held && on);
            // So that `show` draws it.
            self.drawn = None;
        }
    }

    pub fn shown(&self) -> bool {
        self.mapped && self.going.is_none()
    }

    /// Something is moving, so `tick` has to be called for every picture.
    pub fn moving(&self) -> bool {
        self.coming.is_some() || self.going.is_some() || self.mapped && self.glowing || self.window.as_ref().is_some_and(|w| w.in_it.moving)
    }

    /// Draws the window's next picture. The strip gets its own from `show`.
    pub fn tick(&mut self) {
        // A mouse can report a thousand times a second; more pictures than the screen shows would only pile up.
        if self.window.as_ref().is_some_and(|w| w.in_it.moving) && self.ticked.elapsed().as_millis() >= 10 {
            let t = Instant::now();
            let w = self.window.as_mut().expect("just checked");
            let pix = w.in_it.next(&mut self.look, &self.keys.0, &self.languages);
            self.put_window(pix);
            self.ticked = Instant::now();
            crate::debug(|| format!("motion picture took {:.1} ms", t.elapsed().as_secs_f32() * 1e3));
        }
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
            (self.cancel_from, self.over, self.held, self.glowing) = (0.0, None, false, false);
            self.coming = None;
            if self.mapped {
                let left = 1.0 - ease(*self.going.get_or_insert_with(Instant::now), GO);
                if let (Some(face), true) = (&self.face, left > 0.0 && !self.look.still) {
                    return self.blit(self.strip, self.gc, 32, self.look.pose(face, left));
                }
                (self.going, self.face) = (None, None);
                self.mapped = false;
                self.x.unmap_window(self.strip)?;
                self.x.flush()?;
            }
            return Ok(());
        }
        // Back before it was gone.
        self.going = None;
        let live = matches!(view, View::Listening | View::Held);
        // With reduced motion there are only three levels.
        let level = if self.look.still { (self.level * 2.0).round() / 2.0 } else { self.level };
        let bars = [0.35, 0.7, 0.5, 1.0, 0.6, 0.85, 0.4].map(|w| (3.5 + 18.5 * w * if live { level } else { 0.0 }) as u8);
        // Without motion the line does not shrink, so there is nothing new to draw either.
        let view = match view {
            View::Countdown(_, n) if self.look.still => View::Countdown(1.0, n),
            v => v,
        };
        if !self.mapped {
            self.rescale();
        }
        if self.coming.is_none() && !self.glowing && self.drawn.as_ref().is_some_and(|d| (d.0, d.1, d.2.as_str(), d.3) == (view, bars, words.0, words.1)) {
            return Ok(());
        }
        let pix = self.draw(view, bars, words);
        let (w, h) = (pix.width() as u16, pix.height() as u16);
        if !self.mapped || self.size != (w, h) {
            let (sx, sy, sw, sh) = self.monitor()?;
            let y = sy + sh - h as i32 - ((MARGIN - SHADOW) * self.look.scale) as i32;
            // In the middle, but the cross does not slip away from under the mouse.
            self.right = if self.mapped && self.over.is_some() { self.right } else { sx + (sw + w as i32) / 2 };
            let aux = ConfigureWindowAux::new().x(self.right - w as i32).y(y).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE);
            self.x.configure_window(self.strip, &aux)?;
            self.shape(self.strip, (w, h))?;
        }
        let first = !self.mapped;
        if first {
            self.coming = (!self.look.still).then(Instant::now);
            self.x.map_window(self.strip)?;
        }
        (self.size, self.mapped, self.drawn) = ((w, h), true, Some((view, bars, words.0.to_string(), words.1)));
        let there = self.coming.map_or(1.0, |t| ease(t, COME));
        // It can be seen from its first picture on.
        let shown = if there < 1.0 { self.look.pose(&pix, 0.35 + 0.65 * there) } else { pix.clone() };
        self.coming = self.coming.filter(|_| there < 1.0);
        self.face = Some(pix);
        self.blit(self.strip, self.gc, 32, shown)?;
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
            View::Problem(p) => Some(problem(p, &go, self.languages.chosen)),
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
        let wave = BARS as f32 * STEP - (STEP - BAR);
        let (mut pix, width, middle) = if words.is_empty() {
            let text = if label.is_empty() { 0.0 } else { self.look.width(&label, 14.0) + 12.0 };
            let w = SIDE + wave + text + CROSS + 4.0;
            (self.look.panel(w, PILL, if label.is_empty() { Glass::Clear } else { Glass::Text }), w, SHADOW + PILL / 2.0)
        } else {
            self.caption(words, sure)
        };
        let left = SHADOW + SIDE;
        for (i, b) in bars.iter().enumerate() {
            let h = *b as f32;
            self.look.round(&mut pix, left + i as f32 * STEP, middle - h / 2.0, BAR, h, BAR / 2.0, ink);
        }
        if !label.is_empty() {
            self.look.text(&mut pix, &label, left + wave + 12.0, middle - 10.5, 14.0, ink, false);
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
        let x = right - 20.0;
        let at = self.over.map_or(0.0, |t| if self.look.still { 1.0 } else { ease(t, GLOW) });
        self.glowing = at > 0.0 && at < 1.0;
        // A round button comes up under the mouse, and darkens when it is pressed.
        let r = if self.held { 12.0 } else { 11.0 + 2.0 * at };
        self.look.wash(pix, x - r, y - r, 2.0 * r, 2.0 * r, r, at * if self.held { 0.34 } else { 0.18 });
        self.look.cross_of(pix, x, y, 4.0 + 0.6 * at, self.look.colours().ink);
        self.cancel_from = x - 16.0;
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
    pub fn open_window(&mut self, top: Top, startup: &str) {
        self.close_window();
        if let Err(e) = self.try_open(top, startup) {
            crate::debug(|| format!("window: {e}"));
        }
    }

    fn try_open(&mut self, top: Top, startup: &str) -> R<()> {
        self.rescale();
        self.look.find_fonts();
        let (id, gc) = (self.x.generate_id()?, self.x.generate_id()?);
        let events = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::KEY_PRESS | EventMask::POINTER_MOTION | EventMask::LEAVE_WINDOW | EventMask::FOCUS_CHANGE;
        let aux = CreateWindowAux::new().colormap(self.map).border_pixel(0).background_pixel(0).event_mask(events);
        self.x.create_window(32, id, self.screen.root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, self.visual, &aux)?;
        self.x.create_gc(gc, id, &CreateGCAux::new())?;
        let screen = self.monitor()?;
        let mut in_it = window::Window::new(top);
        in_it.room = screen.3 as f32 / self.look.scale;
        self.window = Some(Open { id, gc, size: (0, 0), glass: 0, told: 0, at: (0, 0), grabbed: false, in_it });
        let x = self.x.clone();
        let atom = |n: &[u8]| -> R<Atom> { Ok(x.intern_atom(false, n)?.reply()?.atom) };
        self.x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, b"Spee")?;
        self.x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, b"org.spee.Spee\0org.spee.Spee\0")?;
        self.x.change_property32(PropMode::REPLACE, id, self.protocols, AtomEnum::ATOM, &[self.delete])?;
        // The glass has its own head, so no frame from the desktop, which must also know how much is only shadow.
        let motif = atom(b"_MOTIF_WM_HINTS")?;
        self.x.change_property32(PropMode::REPLACE, id, motif, motif, &[2, 0, 0, 0, 0])?;
        if !startup.is_empty() {
            self.x.change_property8(PropMode::REPLACE, id, atom(b"_NET_STARTUP_ID")?, atom(b"UTF8_STRING")?, startup.as_bytes())?;
        }
        let pix = self.draw_window().ok_or("no window")?;
        // The glass goes in the middle of the screen, not the room below it.
        let o = self.window.as_mut().expect("just opened");
        let h = ((o.in_it.glass + 2.0 * SHADOW) * self.look.scale) as i32;
        o.at = (screen.0 + (screen.2 - pix.width() as i32) / 2, screen.1 + (screen.3 - h) / 2);
        self.x.configure_window(id, &ConfigureWindowAux::new().x(o.at.0).y(o.at.1))?;
        self.fit_window((pix.width() as u16, pix.height() as u16))?;
        self.x.map_window(id)?;
        // The user just asked for this window, so it may take the focus.
        self.ask_desktop(id, atom(b"_NET_ACTIVE_WINDOW")?, [2, 0, 0, 0, 0])?;
        Ok(())
    }

    fn ask_desktop(&self, id: Window, what: Atom, how: [u32; 5]) -> R<()> {
        let ask = ClientMessageEvent::new(32, id, what, how);
        self.x.send_event(false, self.screen.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ask)?;
        self.x.flush()?;
        Ok(())
    }

    /// Gives the window the size of its picture.
    fn fit_window(&mut self, (w, h): (u16, u16)) -> R<()> {
        let Some(o) = &mut self.window else { return Ok(()) };
        let glass = ((o.in_it.glass + 2.0 * SHADOW) * self.look.scale) as u16;
        let (id, new) = (o.id, o.size != (w, h));
        if new {
            o.size = (w, h);
            let size = Some((w as i32, h as i32));
            WmSizeHints { min_size: size, max_size: size, position: Some((UserSpecified, o.at.0, o.at.1)), ..Default::default() }.set_normal_hints(&self.x, id)?;
            self.x.configure_window(id, &ConfigureWindowAux::new().width(w as u32).height(h as u32))?;
        }
        // Where the glass will end, for everything the desktop puts next to a window, such as the icon in GNOME's overview.
        let ends = ((o.in_it.tall + 2.0 * SHADOW) * self.look.scale) as u16;
        if std::mem::replace(&mut o.told, ends) != ends || new {
            let m = (SHADOW * self.look.scale) as u32;
            let extents = self.x.intern_atom(false, b"_GTK_FRAME_EXTENTS")?.reply()?.atom;
            self.x.change_property32(PropMode::REPLACE, id, extents, AtomEnum::CARDINAL, &[m, m, m, m + h.saturating_sub(ends) as u32])?;
        }
        if std::mem::replace(&mut o.glass, glass) != glass || new {
            self.shape(id, (w, glass))?;
        }
        Ok(())
    }

    /// Clicks on the shadow belong to whatever is below it, and only the glass blurs what is behind it.
    fn shape(&self, id: Window, (w, h): (u16, u16)) -> R<()> {
        let m = (SHADOW * self.look.scale) as i16;
        let glass = Rectangle { x: m, y: m, width: w - 2 * m as u16, height: h - 2 * m as u16 };
        self.x.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[glass])?;
        let region = round_region(glass, Look::radius(glass.height as f32 / self.look.scale) * self.look.scale);
        self.x.change_property32(PropMode::REPLACE, id, self.blur, AtomEnum::CARDINAL, &region)?;
        if self.opaque {
            let rows: Vec<Rectangle> = region.chunks_exact(4).map(|r| Rectangle { x: r[0] as i16, y: r[1] as i16, width: r[2] as u16, height: r[3] as u16 }).collect();
            self.x.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING, ClipOrdering::UNSORTED, id, 0, 0, &rows)?;
        }
        Ok(())
    }

    /// The user takes the window by its head.
    fn drag(&self, id: Window, b: &ButtonPressEvent) -> R<()> {
        self.x.ungrab_pointer(x11rb::CURRENT_TIME)?;
        let how = self.x.intern_atom(false, b"_NET_WM_MOVERESIZE")?.reply()?.atom;
        self.ask_desktop(id, how, [b.root_x as u32, b.root_y as u32, 8, 1, 1])
    }

    pub fn close_window(&mut self) {
        if let Some(w) = self.window.take() {
            let _ = self.x.destroy_window(w.id);
            let _ = self.x.flush();
        }
    }

    pub fn copied(&mut self) {
        self.window.iter_mut().for_each(|w| w.in_it.copied());
        self.paint_window();
    }

    /// Whether Sublime Text's add-on could be written.
    pub fn sublime(&mut self, ok: bool) {
        self.window.iter_mut().for_each(|w| w.in_it.refused(!ok));
        self.paint_window();
    }

    /// What came of the new shortcut: its names, or why not.
    pub fn keys_set(&mut self, keys: (String, String)) {
        self.keys = keys;
        // The strip may be naming the old ones.
        self.drawn = None;
        self.window.iter_mut().for_each(|w| w.in_it.keys_set());
        self.paint_window();
    }

    pub fn keys_taken(&mut self, name: &str) {
        self.window.iter_mut().for_each(|w| w.in_it.keys_taken(name));
        self.paint_window();
    }

    pub fn keys_refused(&mut self) {
        self.window.iter_mut().for_each(|w| w.in_it.keys_refused());
        self.paint_window();
    }

    pub fn window_open(&self) -> bool {
        self.window.is_some()
    }

    /// The window only says that a shortcut is missing.
    pub fn needs_shortcut(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.in_it.needs_shortcut())
    }

    pub fn paint_window(&mut self) {
        if let Some(w) = self.window.as_mut().filter(|w| w.grabbed != w.in_it.listening()) {
            w.grabbed = !w.grabbed;
            let _ = if w.grabbed {
                self.x.grab_keyboard(false, w.id, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).map(|c| c.reply()).map(drop)
            } else {
                self.x.ungrab_keyboard(x11rb::CURRENT_TIME).map(drop)
            };
            let _ = self.x.flush();
        }
        if let Some(pix) = self.draw_window() {
            self.put_window(pix);
        }
    }

    fn put_window(&mut self, pix: Pixmap) {
        let _ = self.fit_window((pix.width() as u16, pix.height() as u16));
        if let Some(w) = &self.window {
            let _ = self.blit(w.id, w.gc, 32, pix);
        }
    }

    fn draw_window(&mut self) -> Option<Pixmap> {
        Some(self.window.as_mut()?.in_it.draw(&mut self.look, &self.keys.0, &self.languages))
    }

    /// Something in the window was pressed. Returns what the main thread has to do.
    fn pressed(&mut self, a: Option<Action>, b: Option<&ButtonPressEvent>) -> Option<Action> {
        match (a, b) {
            (Some(Action::Close), _) => {
                self.close_window();
                None
            }
            (Some(Action::Drag), Some(b)) => {
                let _ = self.drag(self.window.as_ref()?.id, b);
                None
            }
            (a, _) => {
                self.paint_window();
                a
            }
        }
    }

    fn window_key(&mut self, k: &KeyPressEvent) -> Option<Action> {
        crate::debug(|| format!("window key {}", k.detail));
        if self.window.as_ref()?.in_it.listening() {
            let syms = self.x.get_keyboard_mapping(k.detail, 1).ok()?.reply().ok()?.keysyms;
            // Of a key with Cyrillic and Latin letters, the Latin one: desktops know its name.
            let known = syms.iter().find(|s| matches!(Keys::pressed(k.state.into(), **s), Pressed::Good(_)));
            let a = self.window.as_mut()?.in_it.keys(k.state.into(), *known.or(syms.first())?);
            return self.pressed(a, None);
        }
        let held = |m: KeyButMask| u16::from(k.state) & u16::from(m) != 0;
        let (shift, ctrl) = (held(KeyButMask::SHIFT), held(KeyButMask::CONTROL));
        // Key positions are the same on every Linux X server.
        let press = match k.detail {
            9 => Press::Escape,
            23 if shift => Press::Previous,
            23 => Press::Next,
            36 | 104 => Press::Press,
            22 => Press::Erase,
            119 => Press::Remove,
            111 => Press::Up,
            116 => Press::Down,
            112 => Press::PageUp,
            117 => Press::PageDown,
            54 if ctrl => Press::Copy,
            code => Press::Letter(self.letter(code, shift)?),
        };
        let a = self.window.as_mut()?.in_it.key(press);
        self.pressed(a, None)
    }

    /// What the key writes, for the letters X names by their Unicode or Latin number.
    fn letter(&self, code: u8, shift: bool) -> Option<char> {
        let m = self.x.get_keyboard_mapping(code, 1).ok()?.reply().ok()?;
        let sym = m.keysyms.get(usize::from(shift)).filter(|s| **s != 0).or(m.keysyms.first())?;
        match sym {
            0x20..=0x7e | 0xa0..=0xff => char::from_u32(*sym),
            0x0100_0100..=0x0110_ffff => char::from_u32(sym - 0x0100_0000),
            _ => None,
        }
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
fn problem(p: Problem, key: &str, l: &languages::Language) -> (&'static str, String) {
    let (a, b) = match p {
        Problem::NotInserted => ("Couldn’t insert the text here.", "It’s on your clipboard. Paste it where you want it."),
        Problem::Password => ("This is a password field.", "Spee doesn’t type into these."),
        Problem::NoMic => return ("No microphone found.", format!("Connect one and press {key} again.")),
        Problem::MicLost => ("The microphone was disconnected.", "Everything you said before that was inserted."),
        Problem::EngineFailed => ("Speech recognition stopped.", "The words so far were inserted. Check the end."),
        Problem::ModelDamaged if !l.comes_with_spee() => return ("This language needs to be downloaded again.", format!("Open Spee and pick {}.", l.name)),
        Problem::ModelDamaged => ("Spee’s speech model is damaged.", "Install Spee again to fix it."),
    };
    (a, b.to_string())
}
