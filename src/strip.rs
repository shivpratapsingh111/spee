//! The strip at the bottom of the screen: an X11 window the window manager does not manage, so it can place itself and
//! never takes the keyboard focus.

use crate::clipboard::Clipboard;
use crate::core::{Problem, View};
use crate::Msg;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use std::sync::{mpsc::Sender, Arc};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Rect, Stroke, Transform};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::{randr::ConnectionExt as _, xproto::*, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

type R<T> = Result<T, Box<dyn std::error::Error>>;
type Rgb = (u8, u8, u8);

const WIDTH: f32 = 460.0;
const MARGIN: f32 = 28.0;

struct Colours {
    surface: Rgb,
    ink: Rgb,
    dim: Rgb,
    line: Rgb,
    key: Rgb,
}
const LIGHT: Colours = Colours { surface: (255, 255, 255), ink: (0x17, 0x18, 0x1a), dim: (0x5c, 0x60, 0x66), line: (0xb9, 0xbd, 0xc2), key: (0xec, 0xee, 0xf0) };
const DARK: Colours = Colours { surface: (0x17, 0x18, 0x1a), ink: (0xf5, 0xf5, 0xf3), dim: (0xa9, 0xad, 0xb2), line: (0x50, 0x55, 0x5a), key: (0x2b, 0x2e, 0x32) };

enum Piece<'a> {
    Text(&'a str),
    Key(&'a str),
}
use Piece::*;

pub struct Strip {
    x: Arc<RustConnection>,
    root: Window,
    win: Window,
    gc: Gcontext,
    scale: f32,
    fonts: FontSystem,
    glyphs: SwashCache,
    pub dark: bool,
    pub family: String,
    /// The shortcuts as the user set them.
    pub keys: (String, String),
    size: (u16, u16),
    mapped: bool,
    level: f32,
    drawn: Option<(View, [u8; 5])>,
}

impl Strip {
    pub fn new(tx: Sender<Msg>) -> R<Strip> {
        let (x, n) = x11rb::connect(None)?;
        let s = &x.setup().roots[n];
        let root = s.root;
        let visual = s.allowed_depths.iter().find(|d| d.depth == 32).and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR));
        let visual = visual.ok_or("no transparent windows")?.visual_id;
        let (map, win, gc) = (x.generate_id()?, x.generate_id()?, x.generate_id()?);
        x.create_colormap(ColormapAlloc::NONE, map, root, visual)?;
        let aux = CreateWindowAux::new()
            .override_redirect(1)
            .colormap(map)
            .border_pixel(0)
            .background_pixel(0)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_RELEASE);
        x.create_window(32, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)?;
        x.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"Spee")?;
        x.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"spee\0Spee\0")?;
        x.create_gc(gc, win, &CreateGCAux::new())?;
        x.flush()?;
        let res = x.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16)?.reply()?.value;
        let dpi = String::from_utf8_lossy(&res).lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok());
        let x = Arc::new(x);
        let events = x.clone();
        std::thread::spawn(move || {
            while let Ok(e) = events.wait_for_event() {
                let m = match e {
                    Event::ButtonRelease(b) if b.detail == 1 => Msg::Click(b.event_x as f32),
                    Event::Expose(_) => Msg::Expose,
                    Event::SelectionRequest(e) => Msg::ClipboardWanted(e),
                    Event::SelectionClear(_) => Msg::ClipboardLost,
                    _ => continue,
                };
                if tx.send(m).is_err() {
                    return;
                }
            }
        });
        Ok(Strip {
            x,
            root,
            win,
            gc,
            scale: dpi.map_or(1.0, |d| (d / 96.0).max(1.0)),
            fonts: FontSystem::new(),
            glyphs: SwashCache::new(),
            dark: false,
            family: "sans-serif".into(),
            keys: ("Super+Z".into(), "Super+Shift+Z".into()),
            size: (1, 1),
            mapped: false,
            level: 0.0,
            drawn: None,
        })
    }

    pub fn clipboard(&self) -> R<Clipboard> {
        Clipboard::new(self.x.clone(), self.win)
    }

    /// The microphone level (RMS), smoothed on the way down.
    pub fn level(&mut self, rms: f32) {
        let l = ((20.0 * rms.max(1e-6).log10() + 55.0) / 35.0).clamp(0.0, 1.0);
        self.level = l.max(self.level * 0.8);
    }

    pub fn is_cancel(&self, x: f32) -> bool {
        x > self.size.0 as f32 * 0.55 && self.drawn.is_some_and(|(v, _)| !matches!(v, View::Problem(_)))
    }

    pub fn expose(&mut self) {
        self.drawn = None;
    }

    pub fn show(&mut self, view: View) {
        if let Err(e) = self.try_show(view) {
            crate::debug(|| format!("strip: {e}"));
        }
    }

    fn try_show(&mut self, view: View) -> R<()> {
        if view == View::Hidden {
            self.level = 0.0;
            self.drawn = None;
            if self.mapped {
                self.mapped = false;
                self.x.unmap_window(self.win)?;
                self.x.flush()?;
            }
            return Ok(());
        }
        let live = matches!(view, View::Listening | View::Held);
        let bars = [0.45, 0.8, 1.0, 0.65, 0.9].map(|w| (3.0 + 17.0 * w * if live { self.level } else { 0.0 }) as u8);
        if self.drawn == Some((view, bars)) {
            return Ok(());
        }
        let pix = self.draw(view, bars);
        let (w, h) = (pix.width() as u16, pix.height() as u16);
        if !self.mapped || self.size != (w, h) {
            let (sx, sy, sw, sh) = self.screen()?;
            let y = sy + sh - h as i32 - (MARGIN * self.scale) as i32;
            let aux = ConfigureWindowAux::new().x(sx + (sw - w as i32) / 2).y(y).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE);
            self.x.configure_window(self.win, &aux)?;
        }
        if !self.mapped {
            self.x.map_window(self.win)?;
        }
        (self.size, self.mapped, self.drawn) = ((w, h), true, Some((view, bars)));
        // X11 wants blue first.
        let mut data = pix.take();
        data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let row = w as usize * 4;
        let rows = (self.x.maximum_request_bytes() - 64) / row;
        for (i, part) in data.chunks(rows * row).enumerate() {
            self.x.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, w, (part.len() / row) as u16, 0, (i * rows) as i16, 0, 32, part)?;
        }
        self.x.flush()?;
        Ok(())
    }

    /// The main screen: x, y, width, height.
    fn screen(&self) -> R<(i32, i32, i32, i32)> {
        let m = self.x.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let m = m.iter().find(|m| m.primary).or(m.first()).ok_or("no screen")?;
        Ok((m.x as i32, m.y as i32, m.width as i32, m.height as i32))
    }

    fn draw(&mut self, view: View, bars: [u8; 5]) -> Pixmap {
        let c = if self.dark { &DARK } else { &LIGHT };
        let (go, stop) = self.keys.clone();
        let s = self.scale;
        if let View::Problem(p) = view {
            let (a, b) = problem(p);
            let mut pix = panel(c, WIDTH * s, 64.0 * s, s);
            self.text(&mut pix, a, 14.0, 10.0, 15.0, c.ink, true);
            self.text(&mut pix, b, 14.0, 32.0, 15.0, c.ink, false);
            return pix;
        }
        let mut pix = panel(c, WIDTH * s, 42.0 * s, s);
        for (i, b) in bars.iter().enumerate() {
            let h = *b as f32;
            round(&mut pix, 14.0 + i as f32 * 5.0, 21.0 - h / 2.0, 3.0, h, 1.5, c.ink, s);
        }
        let hint: &[Piece] = match view {
            View::StartingMic => &[Text("Starting microphone")],
            View::Held => &[Text("Release to finish")],
            View::Countdown(_) => &[Text("Finishing. Keep talking to continue.")],
            View::Finishing => &[Text("Finishing")],
            View::Muted => &[Text("Your microphone is muted")],
            _ => &[Key(&go), Text("to finish")],
        };
        self.pieces(&mut pix, hint, 49.0, c.dim);
        let cancel = [Text("Cancel"), Key(&stop)];
        let w = self.pieces(&mut pix, &cancel, -1000.0, c.ink) + 1000.0;
        self.pieces(&mut pix, &cancel, WIDTH - 14.0 - w, c.ink);
        if let View::Countdown(left) = view {
            // Kept inside the rounded corners.
            round(&mut pix, 10.0, 38.0, (WIDTH - 20.0) * left, 3.0, 1.5, c.ink, s);
        }
        pix
    }

    /// Draws a row of words and key names; returns where it ends.
    fn pieces(&mut self, pix: &mut Pixmap, p: &[Piece], mut x: f32, ink: Rgb) -> f32 {
        let c = if self.dark { &DARK } else { &LIGHT };
        for (i, p) in p.iter().enumerate() {
            if i > 0 {
                x += 5.0;
            }
            match p {
                Text(t) => x += self.text(pix, t, x, 11.0, 14.0, ink, false),
                Key(t) => {
                    let w = self.text(pix, t, -1000.0, 0.0, 13.0, ink, false) + 12.0;
                    round(pix, x, 11.0, w, 20.0, 4.0, c.key, self.scale);
                    self.text(pix, t, x + 6.0, 12.0, 13.0, ink, false);
                    x += w;
                }
            }
        }
        x
    }

    /// Draws one line with its top at `y`; returns its width.
    fn text(&mut self, pix: &mut Pixmap, t: &str, x: f32, y: f32, size: f32, ink: Rgb, bold: bool) -> f32 {
        let s = self.scale;
        let attrs = Attrs::new().family(Family::Name(&self.family)).weight(if bold { Weight::BOLD } else { Weight::NORMAL });
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(size * s, 20.0 * s));
        b.set_size(&mut self.fonts, None, None);
        b.set_text(&mut self.fonts, t, &attrs, Shaping::Advanced);
        b.shape_until_scroll(&mut self.fonts, false);
        let width = b.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        let (ox, oy) = ((x * s).round() as i32, (y * s).round() as i32);
        let (w, h) = (pix.width() as i32, pix.height() as i32);
        let colour = cosmic_text::Color::rgb(ink.0, ink.1, ink.2);
        b.draw(&mut self.fonts, &mut self.glyphs, colour, |gx, gy, gw, gh, col| {
            let a = col.a() as u32;
            for (px, py) in (0..gh as i32).flat_map(|j| (0..gw as i32).map(move |i| (ox + gx + i, oy + gy + j))) {
                if a == 0 || px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let d = &mut pix.pixels_mut()[(py * w + px) as usize];
                let mix = |f: u8, b: u8| ((f as u32 * a + b as u32 * (255 - a)) / 255) as u8;
                *d = PremultipliedColorU8::from_rgba(mix(col.r(), d.red()), mix(col.g(), d.green()), mix(col.b(), d.blue()), 255).unwrap_or(*d);
            }
        });
        width / s
    }
}

/// The exact wording of mockups/states.html.
fn problem(p: Problem) -> (&'static str, &'static str) {
    match p {
        Problem::NotInserted => ("Couldn’t insert the text here.", "It’s on your clipboard. Paste it where you want it."),
        Problem::Password => ("This is a password field.", "Spee doesn’t type into these."),
        Problem::NoMic => ("No microphone found.", "Connect one and press Super+Z again."),
        Problem::MicLost => ("The microphone was disconnected.", "Everything you said before that was inserted."),
        Problem::EngineFailed => ("Speech recognition stopped.", "The words so far were inserted. Check the end."),
        Problem::ModelDamaged => ("Spee’s speech model is damaged.", "Install Spee again to fix it."),
    }
}

fn paint(c: Rgb) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color_rgba8(c.0, c.1, c.2, 255);
    p
}

fn shape(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    // Distance of the control points for a quarter circle.
    let k = r * 0.4477;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    Rect::from_xywh(x, y, w, h)?;
    p.finish()
}

fn round(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, s: f32) {
    if let Some(p) = shape(x, y, w, h, r) {
        pix.fill_path(&p, &paint(c), FillRule::Winding, Transform::from_scale(s, s), None);
    }
}

fn panel(c: &Colours, w: f32, h: f32, s: f32) -> Pixmap {
    let mut pix = Pixmap::new(w as u32, h as u32).expect("a small picture");
    let p = shape(0.5, 0.5, w - 1.0, h - 1.0, 10.0 * s).expect("a valid shape");
    pix.fill_path(&p, &paint(c.surface), FillRule::Winding, Transform::identity(), None);
    pix.stroke_path(&p, &paint(c.line), &Stroke { width: s.round(), ..Default::default() }, Transform::identity(), None);
    pix
}
