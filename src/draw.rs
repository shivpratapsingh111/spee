//! Drawing for the strip and the window: text, key names and rounded shapes, in a light or dark palette.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use tiny_skia::{Color as Rgba, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, PremultipliedColorU8, SpreadMode, Stroke, Transform};

pub type Rgb = (u8, u8, u8);

pub struct Colours {
    pub surface: Rgb,
    pub ink: Rgb,
    pub key: Rgb,
}
const LIGHT: Colours = Colours { surface: (255, 255, 255), ink: (0x17, 0x18, 0x1a), key: (0xec, 0xee, 0xf0) };
const DARK: Colours = Colours { surface: (0x17, 0x18, 0x1a), ink: (0xf5, 0xf5, 0xf3), key: (0x2b, 0x2e, 0x32) };

/// Room around the strip for its shadow.
pub const SHADOW: f32 = 14.0;
/// How solid the glass is, light and dark: clearer with only the bars on it. Whatever is behind, bars keep a contrast of
/// 3 to 1 and text 4.5 to 1. Where the desktop cannot blur, other text shining through would disturb the words, so that
/// takes more.
#[derive(Clone, Copy, PartialEq)]
pub enum Glass {
    Clear,
    Text,
    Window,
}
const CLEAR: (f32, f32) = (0.50, 0.55);
const TEXT: (f32, f32) = (0.90, 0.90);
const TEXT_BLURRED: (f32, f32) = (0.64, 0.70);
/// Spee's window has much more to read, and lies on more.
const WINDOW: (f32, f32) = (0.955, 0.94);
const WINDOW_BLURRED: (f32, f32) = (0.82, 0.86);

pub enum Piece<'a> {
    Text(&'a str),
    Key(&'a str),
}

pub struct Look {
    fonts: FontSystem,
    glyphs: SwashCache,
    pub dark: bool,
    pub family: String,
    pub scale: f32,
    /// The desktop blurs what is behind the strip.
    pub blurred: bool,
    /// The user asked for high contrast: no glass.
    pub plain: bool,
    /// The user asked for less motion.
    pub still: bool,
    /// The last glass drawn, because its shadow is the slowest part.
    glass: Option<((u32, u32, [bool; 4], u32), Pixmap)>,
    /// A text was asked for that no font here can show.
    lacking: bool,
}

/// Wrapped text, ready to draw.
pub struct Block {
    buf: Buffer,
    pub lines: usize,
    line: f32,
    /// Where each line starts in the text.
    pub starts: Vec<usize>,
    /// Where the paragraph of each line starts.
    paragraphs: Vec<usize>,
}

impl Look {
    pub fn new(scale: f32) -> Look {
        Look { fonts: FontSystem::new(), glyphs: SwashCache::new(), dark: false, family: "sans-serif".into(), scale, blurred: false, plain: false, still: false, glass: None, lacking: false }
    }

    pub fn colours(&self) -> &'static Colours {
        if self.dark { &DARK } else { &LIGHT }
    }

    /// Lays out text in lines of at most `width`, all sizes before scaling.
    pub fn block(&mut self, t: &str, size: f32, line: f32, width: Option<f32>) -> Block {
        let s = self.scale;
        let mut buf = Buffer::new(&mut self.fonts, Metrics::new(size * s, line * s));
        buf.set_size(&mut self.fonts, width.map(|w| w * s), None);
        buf.set_text(&mut self.fonts, t, &Attrs::new().family(Family::Name(&self.family)), Shaping::Advanced);
        buf.shape_until_scroll(&mut self.fonts, false);
        // Glyph positions count from their paragraph.
        let paragraphs: Vec<usize> = std::iter::once(0).chain(t.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let paragraphs: Vec<usize> = buf.layout_runs().map(|r| paragraphs[r.line_i]).collect();
        // The first letter is not the first glyph where writing goes from right to left.
        let starts: Vec<usize> = buf.layout_runs().zip(&paragraphs).map(|(r, p)| p + r.glyphs.iter().map(|g| g.start).min().unwrap_or(0)).collect();
        Block { lines: starts.len(), buf, line, starts, paragraphs }
    }

    /// Draws lines `from..to` of a block at x, y. Text from byte `loose` on may still change: it has a dotted
    /// underline.
    pub fn put(&mut self, pix: &mut Pixmap, b: &Block, x: f32, y: f32, ink: Rgb, lines: std::ops::Range<usize>, loose: usize) -> f32 {
        let s = self.scale;
        let (w, h) = (pix.width() as i32, pix.height() as i32);
        let mut widest = 0f32;
        for (n, run) in b.buf.layout_runs().enumerate().filter(|(n, _)| lines.contains(n)) {
            widest = widest.max(run.line_w / s);
            let base = y * s + run.line_y - lines.start as f32 * b.line * s;
            for g in run.glyphs {
                let soft = b.paragraphs[n] + g.start >= loose;
                let c = ink;
                let p = g.physical((x * s, base), 1.0);
                self.glyphs.with_pixels(&mut self.fonts, p.cache_key, Color::rgb(c.0, c.1, c.2), |gx, gy, col| {
                    let (px, py) = (p.x + gx, p.y + gy);
                    let a = col.a() as u32;
                    if a == 0 || px < 0 || py < 0 || px >= w || py >= h {
                        return;
                    }
                    let d = &mut pix.pixels_mut()[(py * w + px) as usize];
                    let mix = |f: u8, b: u8| ((f as u32 * a + b as u32 * (255 - a)) / 255) as u8;
                    let alpha = mix(255, d.alpha());
                    *d = PremultipliedColorU8::from_rgba(mix(col.r(), d.red()).min(alpha), mix(col.g(), d.green()).min(alpha), mix(col.b(), d.blue()).min(alpha), alpha).unwrap_or(*d);
                });
                if soft {
                    let (gx, end) = (x * s + g.x, x * s + g.x + g.w);
                    let step = 4.0 * s;
                    let mut dot = (gx / step).ceil() * step;
                    while dot < end {
                        fill(pix, dot, base + 5.0 * s, 1.6 * s, 1.6 * s, 0.8 * s, ink);
                        dot += step;
                    }
                }
            }
        }
        widest
    }

    /// A glass button or group on the glass: a little darker than its ground, or lighter in the dark, by `strength`.
    pub fn wash(&self, pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, strength: f32) {
        let (s, c) = (self.scale, self.colours().ink);
        if let Some(p) = shape(x * s, y * s, w * s, h * s, r * s) {
            let f = |v: u8| v as f32 / 255.0;
            pix.fill_path(&p, &tint(f(c.0), f(c.1), f(c.2), strength), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A group of rows: slightly raised glass that catches the light along its edge.
    pub fn card(&self, pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32) {
        const R: f32 = 16.0;
        self.wash(pix, x, y, w, h, R, if self.dark { 0.07 } else { 0.05 });
        if self.plain {
            return self.outline(pix, x, y, w, h, R, self.colours().ink, 1.0);
        }
        let s = self.scale;
        if let Some(p) = shape((x + 0.5) * s, (y + 0.5) * s, (w - 1.0) * s, (h - 1.0) * s, (R - 0.5) * s) {
            let e = if self.dark { [0.20, 0.05, 0.10] } else { [0.95, 0.45, 0.80] };
            let light = down(y * s, (y + h) * s, &[(0.0, 1.0, e[0]), (0.5, 1.0, e[1]), (1.0, 1.0, e[2])]);
            pix.stroke_path(&p, &light, &Stroke { width: s, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// Ink for what matters less, still with enough contrast to read.
    pub fn soft(&self) -> Rgb {
        let (a, b) = (self.colours().ink, self.colours().surface);
        let share = if self.plain { 1.0 } else { 0.70 };
        let f = |a: u8, b: u8| (a as f32 * share + b as f32 * (1.0 - share)) as u8;
        (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
    }

    /// Whether this computer has a font for the text.
    pub fn writes(&mut self, t: &str) -> bool {
        let yes = self.block(t, 13.0, 20.0, None).buf.layout_runs().all(|r| r.glyphs.iter().all(|g| g.glyph_id != 0));
        self.lacking |= !yes;
        yes
    }

    /// Looks for new fonts, if one was lacking.
    pub fn find_fonts(&mut self) {
        if std::mem::take(&mut self.lacking) {
            self.fonts = FontSystem::new();
            self.glyphs = SwashCache::new();
        }
    }

    /// A line through the given points, with round ends.
    pub fn line(&self, pix: &mut Pixmap, points: &[(f32, f32)], c: Rgb, thick: f32) {
        let s = self.scale;
        let mut p = PathBuilder::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 { p.move_to(x * s, y * s) } else { p.line_to(x * s, y * s) }
        }
        if let Some(p) = p.finish() {
            let line = Stroke { width: thick * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
            pix.stroke_path(&p, &paint(c), &line, Transform::identity(), None);
        }
    }

    /// Draws one line with its top at `y`; returns its width.
    pub fn text(&mut self, pix: &mut Pixmap, t: &str, x: f32, y: f32, size: f32, ink: Rgb, bold: bool) -> f32 {
        let b = self.block(t, size, 20.0, None);
        // Variable system fonts offer no separate bold face, so bold is drawn twice, slightly apart.
        if bold {
            self.put(pix, &b, x + 0.45, y, ink, 0..1, usize::MAX);
        }
        self.put(pix, &b, x, y, ink, 0..1, usize::MAX)
    }

    pub fn width(&mut self, t: &str, size: f32) -> f32 {
        self.block(t, size, 20.0, None).buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max) / self.scale
    }

    /// Draws a row of words and key names with its top at `y`; returns where it ends.
    pub fn pieces(&mut self, pix: &mut Pixmap, p: &[Piece], mut x: f32, y: f32, ink: Rgb) -> f32 {
        for (i, p) in p.iter().enumerate() {
            if i > 0 {
                x += 5.0;
            }
            match p {
                Piece::Text(t) => x += self.text(pix, t, x, y, 14.0, ink, false),
                Piece::Key(t) => {
                    let w = self.width(t, 13.0) + 12.0;
                    self.round(pix, x, y, w, 20.0, 4.0, self.colours().key);
                    self.text(pix, t, x + 6.0, y + 0.5, 13.0, ink, false);
                    x += w;
                }
            }
        }
        x
    }

    pub fn pieces_width(&mut self, p: &[Piece]) -> f32 {
        let w: f32 = p.iter().map(|p| match p { Piece::Text(t) => self.width(t, 14.0), Piece::Key(t) => self.width(t, 13.0) + 12.0 }).sum();
        w + 5.0 * (p.len() as f32 - 1.0)
    }

    pub fn round(&self, pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb) {
        let s = self.scale;
        fill(pix, x * s, y * s, w * s, h * s, r * s, c);
    }

    pub fn outline(&self, pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, thick: f32) {
        let s = self.scale;
        if let Some(p) = shape(x * s, y * s, w * s, h * s, r * s) {
            pix.stroke_path(&p, &paint(c), &Stroke { width: thick * s, ..Default::default() }, Transform::identity(), None);
        }
    }

    /// The small cross that cancels or closes, around its middle.
    pub fn cross(&self, pix: &mut Pixmap, x: f32, y: f32, c: Rgb) {
        self.cross_of(pix, x, y, 3.6, c);
    }

    /// A cross with arms of length `r`.
    pub fn cross_of(&self, pix: &mut Pixmap, x: f32, y: f32, r: f32, c: Rgb) {
        let s = self.scale;
        let mut p = PathBuilder::new();
        for d in [r, -r] {
            p.move_to((x - r) * s, (y - d) * s);
            p.line_to((x + r) * s, (y + d) * s);
        }
        if let Some(p) = p.finish() {
            let line = Stroke { width: 0.45 * r * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
            pix.stroke_path(&p, &paint(c), &line, Transform::identity(), None);
        }
    }

    /// Half the height for one row, so the ends are round.
    pub fn radius(h: f32) -> f32 {
        (h / 2.0).min(24.0)
    }

    /// The strip's empty surface: a drop of glass with its shadow around it. The size is without the shadow.
    pub fn panel(&mut self, w: f32, h: f32, glass: Glass) -> Pixmap {
        let key = (w as u32, h as u32, [self.dark, glass != Glass::Clear, glass == Glass::Window, self.plain], self.scale.to_bits());
        if let Some((k, p)) = &self.glass {
            if *k == key {
                return p.clone();
            }
        }
        let s = self.scale;
        let (m, r) = (SHADOW * s, Self::radius(h) * s);
        let mut pix = self.canvas(w + 2.0 * SHADOW, h + 2.0 * SHADOW);
        let (x, y, w, h) = (m, m, w * s, h * s);
        let id = Transform::identity();
        // The shadow: many faint layers, each a little larger, cut out under the glass so it stays clear.
        let layers = 12;
        for i in 0..layers {
            let g = (i as f32 / layers as f32) * 10.0 * s;
            if let Some(p) = shape(x - g, y - g + 3.0 * s, w + 2.0 * g, h + 2.0 * g, r + g) {
                let t = 1.0 - i as f32 / layers as f32;
                pix.fill_path(&p, &tint(0.0, 0.0, 0.0, if self.dark { 0.040 } else { 0.022 } * t), FillRule::Winding, id, None);
            }
        }
        let Some(body) = shape(x, y, w, h, r) else { return pix };
        let mut cut = tint(0.0, 0.0, 0.0, 1.0);
        cut.blend_mode = tiny_skia::BlendMode::Clear;
        pix.fill_path(&body, &cut, FillRule::Winding, id, None);
        let solid = if self.plain { (1.0, 1.0) } else if glass == Glass::Clear { CLEAR } else if glass == Glass::Window { if self.blurred { WINDOW_BLURRED } else { WINDOW } } else if self.blurred { TEXT_BLURRED } else { TEXT };
        let c = self.colours().surface;
        let f = |v: u8| v as f32 / 255.0;
        pix.fill_path(&body, &tint(f(c.0), f(c.1), f(c.2), if self.dark { solid.1 } else { solid.0 }), FillRule::Winding, id, None);
        if self.plain {
            if let Some(p) = shape(x + s, y + s, w - 2.0 * s, h - 2.0 * s, r - s) {
                pix.stroke_path(&p, &paint(self.colours().ink), &Stroke { width: 2.0 * s, ..Default::default() }, id, None);
            }
            self.glass = Some((key, pix.clone()));
            return pix;
        }
        // Light falls in from above and gathers again at the lower edge.
        let sheen = if self.dark { [0.07, 0.01, 0.0, 0.03] } else { [0.35, 0.06, 0.0, 0.18] };
        pix.fill_path(&body, &down(y, y + h, &[(0.0, 1.0, sheen[0]), (0.45, 1.0, sheen[1]), (0.55, 1.0, sheen[2]), (1.0, 1.0, sheen[3])]), FillRule::Winding, id, None);
        // The rim: a dark hairline that holds the shape on white, and inside it the bright edge of the glass.
        let hair = Stroke { width: s, ..Default::default() };
        if let Some(p) = shape(x - 0.5 * s, y - 0.5 * s, w + s, h + s, r + 0.5 * s) {
            pix.stroke_path(&p, &tint(0.0, 0.0, 0.0, if self.dark { 0.55 } else { 0.16 }), &hair, id, None);
        }
        if let Some(p) = shape(x + 0.6 * s, y + 0.6 * s, w - 1.2 * s, h - 1.2 * s, r - 0.6 * s) {
            let e = if self.dark { [0.50, 0.12, 0.08, 0.28] } else { [1.0, 0.65, 0.45, 1.0] };
            let light = down(y, y + h, &[(0.0, 1.0, e[0]), (0.35, 1.0, e[1]), (0.7, 1.0, e[2]), (1.0, 1.0, e[3])]);
            pix.stroke_path(&p, &light, &Stroke { width: 1.2 * s, ..Default::default() }, id, None);
        }
        self.glass = Some((key, pix.clone()));
        pix
    }

    /// The glass of Spee's window at height `h`, at the top of `pix`. It is made from the one of height `full`, whose
    /// middle rows are left out or repeated: much faster than painting the shadow for every picture of a motion.
    pub fn stretch(&mut self, pix: &mut Pixmap, w: f32, h: f32, full: f32) {
        let glass = self.panel(w, full, Glass::Window);
        let px = |v: f32| (v * self.scale) as usize;
        let (row, from, to) = (pix.width() as usize * 4, glass.height() as usize, px(h + 2.0 * SHADOW).min(pix.height() as usize));
        let end = px(SHADOW + 30.0).min(to / 2);
        for y in 0..to {
            let src = match y {
                y if y < end => y,
                y if y >= to - end => from - (to - y),
                y => end + (y - end) * (from - 2 * end) / (to - 2 * end),
            };
            pix.data_mut()[y * row..][..row].copy_from_slice(&glass.data()[src * row..][..row]);
        }
    }

    /// Lays `top` over the picture, moved to the side, and only where the glass of this size is.
    pub fn lay(&self, pix: &mut Pixmap, top: &Pixmap, side: f32, opacity: f32, w: f32, h: f32) {
        let s = self.scale;
        let mask = tiny_skia::Mask::new(pix.width(), pix.height()).zip(shape(SHADOW * s, SHADOW * s, w * s, h * s, Self::radius(h) * s));
        let Some((mut mask, glass)) = mask else { return };
        mask.fill_path(&glass, FillRule::Winding, true, Transform::identity());
        let how = tiny_skia::PixmapPaint { opacity, ..Default::default() };
        pix.draw_pixmap((side * s).round() as i32, 0, top.as_ref(), &how, Transform::identity(), Some(&mask));
    }

    /// The picture on its way in or out: `there` goes from 0 to 1.
    pub fn pose(&self, pix: &Pixmap, there: f32) -> Pixmap {
        let (w, h) = (pix.width() as f32, pix.height() as f32);
        let k = 0.94 + 0.06 * there;
        let at = Transform::from_row(k, 0.0, 0.0, k, w * (1.0 - k) / 2.0, h * (1.0 - k) / 2.0 + 5.0 * (1.0 - there) * self.scale);
        let how = tiny_skia::PixmapPaint { opacity: there, quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        let mut out = Pixmap::new(pix.width(), pix.height()).expect("as large as the other");
        out.draw_pixmap(0, 0, pix.as_ref(), &how, at, None);
        out
    }

    pub fn canvas(&self, w: f32, h: f32) -> Pixmap {
        Pixmap::new((w * self.scale).max(1.0) as u32, (h * self.scale).max(1.0) as u32).expect("a small picture")
    }
}

/// How far a motion that began at `since` is, from 0 to 1: quick at first, then settling.
pub fn ease(since: std::time::Instant, secs: f32) -> f32 {
    1.0 - (1.0 - (since.elapsed().as_secs_f32() / secs).min(1.0)).powi(4)
}

fn tint(r: f32, g: f32, b: f32, a: f32) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color(Rgba::from_rgba(r, g, b, a).expect("between 0 and 1"));
    p
}

/// A gradient from top to bottom: place, brightness and strength of each step.
fn down(from: f32, to: f32, steps: &[(f32, f32, f32)]) -> Paint<'static> {
    let stops = steps.iter().map(|(at, v, a)| GradientStop::new(*at, Rgba::from_rgba(*v, *v, *v, *a).expect("between 0 and 1"))).collect();
    let g = LinearGradient::new(Point::from_xy(0.0, from), Point::from_xy(0.0, to), stops, SpreadMode::Pad, Transform::identity());
    Paint { anti_alias: true, shader: g.expect("two different ends"), ..Default::default() }
}

fn paint(c: Rgb) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color_rgba8(c.0, c.1, c.2, 255);
    p
}

fn fill(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb) {
    if let Some(p) = shape(x, y, w, h, r) {
        pix.fill_path(&p, &paint(c), FillRule::Winding, Transform::identity(), None);
    }
}

/// A rounded rectangle.
fn shape(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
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
    p.finish()
}
