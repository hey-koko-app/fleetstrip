//! Text: picks a font per character (Latin face first, CJK face for the rest,
//! a rounded one while `rounded` is set and the system has one),
//! shapes runs with rustybuzz (tabular digits), and draws glyphs from a cache of
//! small coverage bitmaps so each one is rasterized only once.

use crate::theme::Rgba;
use crate::platform::{self, FaceSource};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Face, Feature, UnicodeBuffer, Variation};
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Medium,
    Semibold,
    Bold,
}

impl Weight {
    fn index(self) -> usize {
        self as usize
    }
}

/// Glyph positions are kept in ems so one shaping serves every size.
#[derive(Clone, Copy)]
struct Placed {
    face: u8,
    glyph: u16,
    x: f32,
    y: f32,
}

struct Shaped {
    glyphs: Vec<Placed>,
    advance: f32,
}

struct Bitmap {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    alpha: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    face: u8,
    glyph: u16,
    /// Size in 1/16 px.
    size: u32,
    /// Horizontal position in quarters of a pixel.
    sub: u8,
}

pub struct Fonts {
    /// Latin faces by weight, then CJK faces by weight, then rounded CJK
    /// faces by weight if there are any.
    faces: Vec<Face<'static>>,
    units: Vec<f32>,
    /// Whether Chinese is drawn in the rounded faces.
    pub rounded: bool,
    shaped: HashMap<(String, Weight, bool), Rc<Shaped>>,
    glyphs: HashMap<GlyphKey, Rc<Bitmap>>,
}

fn load_face(src: &FaceSource) -> Option<Face<'static>> {
    let data = platform::map_file(&src.path)?;
    let mut face = Face::from_slice(data, src.index)?;
    if let Some(w) = src.weight {
        if face.variation_axes().into_iter().any(|a| a.tag == Tag::from_bytes(b"wght")) {
            face.set_variations(&[Variation { tag: Tag::from_bytes(b"wght"), value: w }]);
        }
    }
    Some(face)
}

/// A face for each weight, another weight of the set standing in for a missing one.
/// None if the set has no usable face at all.
fn by_weight(set: &[Option<FaceSource>; 3]) -> Option<Vec<Face<'static>>> {
    (0..3).map(|w| set[w].as_ref().and_then(load_face).or_else(|| set.iter().flatten().find_map(load_face))).collect()
}

impl Fonts {
    /// Loads the faces this platform provides. Fails only if no usable font exists at all.
    pub fn load() -> Result<Self, String> {
        let set = platform::font_set();
        let mut faces = Vec::new();
        for group in [&set.latin, &set.cjk] {
            faces.extend(by_weight(group).ok_or("no usable font found")?);
        }
        faces.extend(by_weight(&set.rounded_cjk).unwrap_or_default());
        let units = faces.iter().map(|f| f.units_per_em() as f32).collect();
        Ok(Self { faces, units, rounded: false, shaped: HashMap::new(), glyphs: HashMap::new() })
    }

    fn pick(&self, c: char, weight: Weight) -> u8 {
        let latin = weight.index();
        if self.faces[latin].glyph_index(c).is_some() {
            return latin as u8;
        }
        let round = 6 + latin;
        if self.rounded && round < self.faces.len() && self.faces[round].glyph_index(c).is_some() {
            return round as u8;
        }
        (3 + latin) as u8
    }

    fn shape(&mut self, text: &str, weight: Weight) -> Rc<Shaped> {
        let key = (text.to_string(), weight, self.rounded);
        if let Some(s) = self.shaped.get(&key) {
            return s.clone();
        }
        if self.shaped.len() > 2000 {
            self.shaped.clear();
        }
        // Split into runs that one face can draw; spaces stay with the run before them.
        let mut runs: Vec<(u8, String)> = Vec::new();
        for c in text.chars() {
            let face = match (c.is_whitespace(), runs.last()) {
                (true, Some((f, _))) => *f,
                _ => self.pick(c, weight),
            };
            match runs.last_mut() {
                Some((f, s)) if *f == face => s.push(c),
                _ => runs.push((face, c.to_string())),
            }
        }
        let tnum = [Feature::new(Tag::from_bytes(b"tnum"), 1, ..)];
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        for (face, run) in runs {
            let mut buf = UnicodeBuffer::new();
            buf.push_str(&run);
            buf.guess_segment_properties();
            let out = rustybuzz::shape(&self.faces[face as usize], &tnum, buf);
            let em = self.units[face as usize];
            for (info, pos) in out.glyph_infos().iter().zip(out.glyph_positions()) {
                glyphs.push(Placed {
                    face,
                    glyph: info.glyph_id as u16,
                    x: pen + pos.x_offset as f32 / em,
                    y: pos.y_offset as f32 / em,
                });
                pen += pos.x_advance as f32 / em;
            }
        }
        let s = Rc::new(Shaped { glyphs, advance: pen });
        self.shaped.insert(key, s.clone());
        s
    }

    pub fn width(&mut self, text: &str, size: f32, weight: Weight) -> f32 {
        self.shape(text, weight).advance * size
    }

    fn bitmap(&mut self, key: GlyphKey) -> Option<Rc<Bitmap>> {
        if let Some(b) = self.glyphs.get(&key) {
            return Some(b.clone());
        }
        if self.glyphs.len() > 6000 {
            self.glyphs.clear();
        }
        let face = &self.faces[key.face as usize];
        let scale = key.size as f32 / 16.0 / self.units[key.face as usize];
        let mut pen = Pen { b: PathBuilder::new(), scale, dx: key.sub as f32 / 4.0 };
        face.outline_glyph(GlyphId(key.glyph), &mut pen);
        let bitmap = match pen.b.finish() {
            Some(path) => {
                let r = path.bounds();
                let (left, top) = (r.left().floor() as i32 - 1, r.top().floor() as i32 - 1);
                let (width, height) = (r.right().ceil() as i32 + 1 - left, r.bottom().ceil() as i32 + 1 - top);
                let mut pm = Pixmap::new(width.max(1) as u32, height.max(1) as u32)?;
                let mut paint = Paint::default();
                paint.set_color_rgba8(255, 255, 255, 255);
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, FillRule::Winding, Transform::from_translate(-left as f32, -top as f32), None);
                let alpha = pm.data().chunks_exact(4).map(|p| p[3]).collect();
                Bitmap { left, top, width, height, alpha }
            }
            None => Bitmap { left: 0, top: 0, width: 0, height: 0, alpha: Vec::new() },
        };
        let b = Rc::new(bitmap);
        self.glyphs.insert(key, b.clone());
        Some(b)
    }

    /// Draws `text` with its baseline at `y`, starting at `x`.
    pub fn draw(&mut self, pm: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, weight: Weight, color: Rgba) {
        self.draw_by(pm, text, x, y, size, weight, &|_| color);
    }

    /// Like `draw`, each glyph in the colour `ink` gives for how far its middle
    /// is from `x`, in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_by(&mut self, pm: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, weight: Weight, ink: &dyn Fn(f32) -> Rgba) {
        let shaped = self.shape(text, weight);
        let baseline = y.round() as i32;
        for g in &shaped.glyphs {
            let gx = x + g.x * size;
            let mut ix = gx.floor() as i32;
            let mut sub = ((gx - gx.floor()) * 4.0).round() as u8;
            if sub == 4 {
                ix += 1;
                sub = 0;
            }
            let key = GlyphKey { face: g.face, glyph: g.glyph, size: (size * 16.0).round() as u32, sub };
            if let Some(b) = self.bitmap(key) {
                let middle = ix as f32 + b.left as f32 + b.width as f32 / 2.0 - x;
                blit(pm, &b, ix, baseline - (g.y * size).round() as i32, ink(middle));
            }
        }
    }
}

struct Pen {
    b: PathBuilder,
    scale: f32,
    dx: f32,
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.b.move_to(x * self.scale + self.dx, -y * self.scale);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.b.line_to(x * self.scale + self.dx, -y * self.scale);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.scale;
        self.b.quad_to(x1 * s + self.dx, -y1 * s, x * s + self.dx, -y * s);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.scale;
        self.b.cubic_to(x1 * s + self.dx, -y1 * s, x2 * s + self.dx, -y2 * s, x * s + self.dx, -y * s);
    }
    fn close(&mut self) {
        self.b.close();
    }
}

/// Paints a coverage bitmap in one colour onto a premultiplied RGBA pixmap.
fn blit(pm: &mut Pixmap, b: &Bitmap, x: i32, y: i32, color: Rgba) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    let (cr, cg, cb, ca) = (color.r * 255.0, color.g * 255.0, color.b * 255.0, color.a);
    for row in 0..b.height {
        let py = y + b.top + row;
        if py < 0 || py >= ph {
            continue;
        }
        for col in 0..b.width {
            let px = x + b.left + col;
            if px < 0 || px >= pw {
                continue;
            }
            let a = b.alpha[(row * b.width + col) as usize];
            if a == 0 {
                continue;
            }
            let cov = a as f32 / 255.0 * ca;
            let keep = 1.0 - cov;
            let i = ((py * pw + px) * 4) as usize;
            data[i] = (cr * cov + data[i] as f32 * keep + 0.5) as u8;
            data[i + 1] = (cg * cov + data[i + 1] as f32 * keep + 0.5) as u8;
            data[i + 2] = (cb * cov + data[i + 2] as f32 * keep + 0.5) as u8;
            data[i + 3] = (255.0 * cov + data[i + 3] as f32 * keep + 0.5) as u8;
        }
    }
}
