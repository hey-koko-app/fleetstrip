//! Text: picks a font per character (the one for letters and digits first,
//! then those of the languages written in Chinese characters, then what the
//! system draws the rest with),
//! shapes runs with rustybuzz (tabular digits), and draws glyphs from a cache of
//! small coverage bitmaps so each one is rasterized only once.

use crate::config::FontSettings;
use crate::theme::Rgba;
use crate::platform::{self, FaceSource, Faces};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Face, Feature, UnicodeBuffer, Variation};
use std::collections::{HashMap, HashSet};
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
    /// The fonts asked for.
    pub chosen: FontSettings,
    /// Three faces for each font, by weight: the font for letters and digits,
    /// then those for the languages, then those the system gave for
    /// characters none of these has.
    faces: Vec<Face<'static>>,
    units: Vec<f32>,
    /// What each font's faces were loaded from, so that none is loaded twice.
    sources: Vec<Faces>,
    /// Characters the system was asked for a font for, once each.
    asked: HashSet<char>,
    shaped: HashMap<(String, Weight), Rc<Shaped>>,
    glyphs: HashMap<GlyphKey, Rc<Bitmap>>,
}

/// A face of a font file, at its weight; None if its letters cannot be read,
/// as for a font made in a form this reader does not know, or for one that
/// has its letters as pictures, like emoji. One of the `probe` characters
/// must have an outline.
fn load_face(src: &FaceSource, probe: &[char]) -> Option<Face<'static>> {
    let data = platform::map_file(&src.path)?;
    let mut face = Face::from_slice(data, src.index)?;
    if let Some(w) = src.weight {
        if face.variation_axes().into_iter().any(|a| a.tag == Tag::from_bytes(b"wght")) {
            face.set_variations(&[Variation { tag: Tag::from_bytes(b"wght"), value: w }]);
        }
    }
    // Letters as pictures, such as emoji, are not drawn here.
    if face.tables().sbix.is_some() || face.tables().cbdt.is_some() {
        return None;
    }
    let probe = probe.iter().find_map(|&c| face.glyph_index(c))?;
    face.outline_glyph(probe, &mut Pen { b: PathBuilder::new(), scale: 1.0, dx: 0.0 })?;
    Some(face)
}

/// A face for each weight, another weight of the set standing in for a missing one.
/// None if the set has no usable face at all.
fn by_weight(set: &Faces, probe: &[char]) -> Option<Vec<Face<'static>>> {
    let load = |src: &FaceSource| load_face(src, probe);
    (0..3).map(|w| set[w].as_ref().and_then(load).or_else(|| set.iter().flatten().find_map(load))).collect()
}

/// Characters one of which a font chosen must be able to draw.
const PROBE: [char; 3] = ['0', 'A', '中'];

impl Fonts {
    /// Loads the faces of the fonts `chosen` names, or of the defaults where
    /// they are missing. Fails only if no usable font exists at all.
    pub fn load(chosen: &FontSettings) -> Result<Self, String> {
        let set = platform::font_set(chosen);
        let mut fonts = Self {
            chosen: chosen.clone(),
            faces: Vec::new(),
            units: Vec::new(),
            sources: Vec::new(),
            asked: HashSet::new(),
            shaped: HashMap::new(),
            glyphs: HashMap::new(),
        };
        if !fonts.add(&set.latin, &PROBE) {
            return Err("no usable font found".into());
        }
        for faces in &set.languages {
            fonts.add(faces, &PROBE);
        }
        Ok(fonts)
    }

    /// Loads the faces of a font, unless they are loaded already. False if
    /// they are, or if they cannot be read.
    fn add(&mut self, set: &Faces, probe: &[char]) -> bool {
        // Face numbers are kept in a byte.
        if self.sources.contains(set) || self.faces.len() + 3 > u8::MAX as usize {
            return false;
        }
        let Some(faces) = by_weight(set, probe) else { return false };
        self.units.extend(faces.iter().map(|f| f.units_per_em() as f32));
        self.faces.extend(faces);
        self.sources.push(set.clone());
        true
    }

    /// The face, at weight `w`, of the first font that has `c`.
    fn find(&self, c: char, w: usize) -> Option<u8> {
        (w..self.faces.len()).step_by(3).find(|&i| self.faces[i].glyph_index(c).is_some()).map(|i| i as u8)
    }

    /// The face to draw `c` with: the first font chosen that has it, or the
    /// font the system draws it with. Without either, the second font draws it
    /// as a missing character, as the first may not even have the box for that.
    fn pick(&mut self, c: char, weight: Weight) -> u8 {
        let w = weight.index();
        if let Some(face) = self.find(c, w) {
            return face;
        }
        if !c.is_control() && self.asked.insert(c) {
            if let Some(set) = platform::fallback_faces(c) {
                if self.add(&set, &[c]) {
                    if let Some(face) = self.find(c, w) {
                        return face;
                    }
                }
            }
        }
        let second = if self.faces.len() >= 6 { 3 } else { 0 };
        (second + w) as u8
    }

    fn shape(&mut self, text: &str, weight: Weight) -> Rc<Shaped> {
        let key = (text.to_string(), weight);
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


#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn characters_no_font_chosen_has_come_from_the_system() {
        let mut fonts = Fonts::load(&FontSettings::default()).unwrap();
        let chosen = fonts.sources.len();
        // Korean, Thai and Arabic: none is in the fonts chosen.
        for text in ["한국어", "ภาษาไทย", "العربية"] {
            let shaped = fonts.shape(text, Weight::Bold);
            assert!(shaped.glyphs.iter().all(|g| g.glyph != 0 && g.face as usize >= 3 * chosen), "{text}");
        }
        // Each font is loaded once, and an emoji, drawn as a picture, by none.
        fonts.shape("한글 😀", Weight::Medium);
        assert_eq!(fonts.sources.len(), chosen + 3);
        // Letters, digits and Chinese stay with the fonts chosen.
        assert!(fonts.shape("Aa 12 中文", Weight::Medium).glyphs.iter().all(|g| (g.face as usize) < 3 * chosen));
    }
}
