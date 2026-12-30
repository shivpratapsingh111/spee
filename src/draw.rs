//! Drawing for the strip and the window: text, key names and rounded shapes, in a light or dark palette.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

pub type Rgb = (u8, u8, u8);

pub struct Colours {
    pub surface: Rgb,
    pub ink: Rgb,
    pub dim: Rgb,
    pub line: Rgb,
    pub key: Rgb,
}
const LIGHT: Colours = Colours { surface: (255, 255, 255), ink: (0x17, 0x18, 0x1a), dim: (0x5c, 0x60, 0x66), line: (0xb9, 0xbd, 0xc2), key: (0xec, 0xee, 0xf0) };
const DARK: Colours = Colours { surface: (0x17, 0x18, 0x1a), ink: (0xf5, 0xf5, 0xf3), dim: (0xa9, 0xad, 0xb2), line: (0x50, 0x55, 0x5a), key: (0x2b, 0x2e, 0x32) };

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
}

/// Wrapped text, ready to draw.
pub struct Block {
    buf: Buffer,
    pub lines: usize,
    line: f32,
    /// Where each line starts in the text.
    pub starts: Vec<usize>,
}

impl Look {
    pub fn new(scale: f32) -> Look {
        Look { fonts: FontSystem::new(), glyphs: SwashCache::new(), dark: false, family: "sans-serif".into(), scale }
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
        let starts: Vec<usize> = buf.layout_runs().map(|r| paragraphs[r.line_i] + r.glyphs.first().map_or(0, |g| g.start)).collect();
        Block { lines: starts.len(), buf, line, starts }
    }

    /// Draws lines `from..to` of a block at x, y. Text from byte `loose` on may still change: it is dimmer and has a
    /// dotted underline.
    pub fn put(&mut self, pix: &mut Pixmap, b: &Block, x: f32, y: f32, ink: Rgb, lines: std::ops::Range<usize>, loose: usize) -> f32 {
        let s = self.scale;
        let dim = self.colours().dim;
        let (w, h) = (pix.width() as i32, pix.height() as i32);
        let mut widest = 0f32;
        for (n, run) in b.buf.layout_runs().enumerate().filter(|(n, _)| lines.contains(n)) {
            widest = widest.max(run.line_w / s);
            let base = y * s + run.line_y - lines.start as f32 * b.line * s;
            let first = run.glyphs.first().map_or(0, |g| g.start);
            for g in run.glyphs {
                let soft = b.starts[n] + g.start - first >= loose;
                let c = if soft { dim } else { ink };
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
                        fill(pix, dot, base + 5.0 * s, 1.6 * s, 1.6 * s, 0.8 * s, dim);
                        dot += step;
                    }
                }
            }
        }
        widest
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

    /// The strip's empty surface.
    pub fn panel(&self, w: f32, h: f32) -> Pixmap {
        let c = self.colours();
        let mut pix = self.canvas(w, h);
        self.round(&mut pix, 0.5, 0.5, w - 1.0, h - 1.0, 10.0, c.surface);
        self.outline(&mut pix, 0.5, 0.5, w - 1.0, h - 1.0, 10.0, c.line, 1.0);
        pix
    }

    pub fn canvas(&self, w: f32, h: f32) -> Pixmap {
        Pixmap::new((w * self.scale).max(1.0) as u32, (h * self.scale).max(1.0) as u32).expect("a small picture")
    }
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
