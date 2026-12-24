//! Drawing primitives on a CPU pixmap. Coordinates have their origin at the top left.

pub mod text;

use crate::config::FontSettings;
use crate::layout::Fit;
use crate::theme::{DARK, Rgba, Theme};
use crate::metrics::History;
pub use text::Weight;
use text::Fonts;
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint,
    Point, RadialGradient, Shader, SpreadMode, Stroke, Transform,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn max_x(&self) -> f32 {
        self.x + self.w
    }
    pub fn max_y(&self) -> f32 {
        self.y + self.h
    }
    pub fn mid_x(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn mid_y(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.max_x() && y >= self.y && y < self.max_y()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    fn skia(&self) -> Option<tiny_skia::Rect> {
        tiny_skia::Rect::from_xywh(self.x, self.y, self.w, self.h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How a line of text looks.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub size: f32,
    pub weight: Weight,
    /// None: the theme's primary ink.
    pub color: Option<Rgba>,
    pub align: Align,
}

impl Style {
    pub fn new(size: f32) -> Self {
        Self { size, weight: Weight::Medium, color: None, align: Align::Left }
    }
    pub fn semibold(mut self) -> Self {
        self.weight = Weight::Semibold;
        self
    }
    pub fn bold(mut self) -> Self {
        self.weight = Weight::Bold;
        self
    }
    pub fn color(mut self, c: Rgba) -> Self {
        self.color = Some(c);
        self
    }
    pub fn center(mut self) -> Self {
        self.align = Align::Center;
        self
    }
    pub fn right(mut self) -> Self {
        self.align = Align::Right;
        self
    }
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.color());
    p.anti_alias = true;
    p
}

fn shaded(shader: Shader<'static>) -> Paint<'static> {
    Paint { shader, anti_alias: true, ..Default::default() }
}

fn vertical(top: f32, bottom: f32, a: Rgba, b: Rgba) -> Option<Shader<'static>> {
    LinearGradient::new(
        Point::from_xy(0.0, top),
        Point::from_xy(0.0, bottom.max(top + 0.01)),
        vec![GradientStop::new(0.0, a.color()), GradientStop::new(1.0, b.color())],
        SpreadMode::Pad,
        Transform::identity(),
    )
}

pub fn rounded(r: Rect, radius: f32) -> Option<Path> {
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if rad <= 0.0 {
        return Some(PathBuilder::from_rect(r.skia()?));
    }
    let k = 0.552_284_8 * rad;
    let (x0, y0, x1, y1) = (r.x, r.y, r.max_x(), r.max_y());
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}

/// An arc from `start` to `end` (radians, clockwise on screen from the +x axis).
pub fn arc(cx: f32, cy: f32, r: f32, start: f32, end: f32) -> Option<Path> {
    let total = end - start;
    if total.abs() < 1e-4 {
        return None;
    }
    let n = (total.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let d = total / n as f32;
    let k = 4.0 / 3.0 * (d / 4.0).tan();
    let mut pb = PathBuilder::new();
    pb.move_to(cx + r * start.cos(), cy + r * start.sin());
    for i in 0..n {
        let a0 = start + d * i as f32;
        let a1 = a0 + d;
        let (c0, s0, c1, s1) = (a0.cos(), a0.sin(), a1.cos(), a1.sin());
        pb.cubic_to(
            cx + r * (c0 - k * s0),
            cy + r * (s0 + k * c0),
            cx + r * (c1 + k * s1),
            cy + r * (s1 - k * c1),
            cx + r * c1,
            cy + r * s1,
        );
    }
    pb.finish()
}

/// A soft copy of `image`, its colours washed together and a part `veil` of
/// the way to that colour: the average of each of 12 blocks along its longer
/// side, then of each with its neighbours, drawn four times larger. Drawn
/// large again, it is a blurred wash of the picture.
fn blurred(image: &Pixmap, veil: Rgba) -> Option<Pixmap> {
    const BLOCKS: usize = 12;
    const LARGER: f32 = 4.0;
    let (iw, ih) = (image.width() as usize, image.height() as usize);
    let f = iw.max(ih).div_ceil(BLOCKS).max(1);
    let (w, h) = (iw.div_ceil(f), ih.div_ceil(f));
    // Red, green, blue, alpha (premultiplied, so averaged as they are) and how
    // many, from every pixel or for a large picture every few: plenty for an average.
    let step = (f / 8).max(1);
    let mut blocks = vec![[0u32; 5]; w * h];
    for (y, row) in image.data().chunks_exact(iw * 4).enumerate().step_by(step) {
        let line = &mut blocks[(y / f) * w..(y / f + 1) * w];
        for (x, p) in row.chunks_exact(4).enumerate().step_by(step) {
            let b = &mut line[x / f];
            for c in 0..4 {
                b[c] += p[c] as u32;
            }
            b[4] += 1;
        }
    }
    let mut small = Pixmap::new(w as u32, h as u32)?;
    let over = [veil.r, veil.g, veil.b, 1.0].map(|v| v * veil.a * 255.0);
    for (i, px) in small.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        let mut sum = [0u32; 5];
        for ny in y.saturating_sub(1)..(y + 2).min(h) {
            for nx in x.saturating_sub(1)..(x + 2).min(w) {
                for (s, v) in sum.iter_mut().zip(blocks[ny * w + nx]) {
                    *s += v;
                }
            }
        }
        for c in 0..4 {
            let mean = sum[c] as f32 / sum[4].max(1) as f32;
            px[c] = (mean * (1.0 - veil.a) + over[c]).round().clamp(0.0, 255.0) as u8;
        }
    }
    // Smoothed larger here, where it is small, so that it can be drawn large without bicubic's cost.
    let mut out = Pixmap::new((w as f32 * LARGER) as u32, (h as f32 * LARGER) as u32)?;
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, small.as_ref(), &paint, Transform::from_scale(LARGER, LARGER), None);
    Some(out)
}

pub struct Canvas {
    pub pixmap: Pixmap,
    fonts: Fonts,
    theme: &'static Theme,
    /// Pixels per unit of the layout: 1 for the panel, other values for the
    /// floating window, which draws the same layout at the size it is shown.
    scale: f32,
    width: f32,
    height: f32,
    /// Background and cards of the current layout, kept so that a frame only
    /// redraws what changes. Cards never overlap, so each one is copied here
    /// right after it is drawn, before anything is drawn on top of it.
    base: Option<Pixmap>,
    base_key: String,
    reuse_base: bool,
    /// The picture as it was before a switch to another, and the new one as
    /// it was first drawn, while the one goes and the other comes.
    held: Option<Pixmap>,
    incoming: Option<Pixmap>,
    /// Where the pixmap's top left corner is in the layout: not (0, 0) while
    /// drawing on a layer, which covers only part of it.
    origin: (f32, f32),
    /// Drawing on a layer: cards are drawn whatever the base holds, and not kept in it.
    in_layer: bool,
    /// Whether something drawn is on its way and wants the next picture soon.
    moving: bool,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        Self::scaled(width, height, 1.0)
    }

    /// A canvas for a layout of `width` x `height` units, drawn at `scale` pixels per unit.
    pub fn scaled(width: u32, height: u32, scale: f32) -> Result<Self, String> {
        let px = |n: u32| (n as f32 * scale).round().max(1.0) as u32;
        Self::made((width, height), (px(width), px(height)), scale)
    }

    /// A canvas for a layout of `units`, of exactly `pixels`: for a panel, which
    /// takes no other size, and whose shape the layout's units only come near to.
    pub fn sized(units: (u32, u32), pixels: (u32, u32)) -> Result<Self, String> {
        Self::made(units, pixels, Self::scale_for(units, pixels))
    }

    /// The pixels per unit of a canvas for `units` of exactly `pixels`.
    pub fn scale_for(units: (u32, u32), pixels: (u32, u32)) -> f32 {
        let across = pixels.0 as f32 / units.0.max(1) as f32;
        let down = pixels.1 as f32 / units.1.max(1) as f32;
        across.min(down)
    }

    fn made((width, height): (u32, u32), (w, h): (u32, u32), scale: f32) -> Result<Self, String> {
        let pixmap = Pixmap::new(w, h).ok_or("invalid canvas size")?;
        Ok(Self {
            pixmap,
            fonts: Fonts::load(&FontSettings::default())?,
            theme: &DARK,
            scale,
            width: width as f32,
            height: height as f32,
            base: None,
            base_key: String::new(),
            reuse_base: false,
            held: None,
            incoming: None,
            origin: (0.0, 0.0),
            in_layer: false,
            moving: false,
        })
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn transform(&self) -> Transform {
        let k = self.scale;
        Transform::from_row(k, 0.0, 0.0, k, -self.origin.0 * k, -self.origin.1 * k)
    }

    /// Asks for the next picture soon, for something on its way.
    pub fn keep_moving(&mut self) {
        self.moving = true;
    }

    /// Whether anything drawn since asked asked for the next picture soon.
    pub fn take_moving(&mut self) -> bool {
        std::mem::take(&mut self.moving)
    }

    /// Draws what `draw` draws on a layer of its own, then lays the part of it
    /// within `clip` on the picture, moved `dx` across and cut to `clip`.
    pub fn layer(&mut self, clip: Rect, dx: f32, draw: impl FnOnce(&mut Canvas)) {
        let k = self.scale;
        // The layer's edges on whole pixels of the picture.
        let (x0, y0) = (((clip.x - self.origin.0) * k).floor(), ((clip.y - self.origin.1) * k).floor());
        let (x1, y1) = (((clip.max_x() - self.origin.0) * k).ceil(), ((clip.max_y() - self.origin.1) * k).ceil());
        let Some(layer) = Pixmap::new((x1 - x0).max(1.0) as u32, (y1 - y0).max(1.0) as u32) else { return };
        let picture = std::mem::replace(&mut self.pixmap, layer);
        let kept = (self.origin, self.in_layer);
        (self.origin, self.in_layer) = ((self.origin.0 + x0 / k, self.origin.1 + y0 / k), true);
        draw(self);
        (self.origin, self.in_layer) = kept;
        let layer = std::mem::replace(&mut self.pixmap, picture);
        // Only where the moved layer and the clip overlap: beyond the layer's edge there is nothing.
        let shift = (dx * k).round();
        let (left, right) = (x0.max(x0 + shift), x1.min(x1 + shift));
        let (Some(area), true) = (tiny_skia::Rect::from_ltrb(left, y0, right, y1), left < right) else { return };
        let shader = Pattern::new(layer.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, Transform::from_translate(x0 + shift, y0));
        self.pixmap.fill_rect(area, &Paint { shader, ..Default::default() }, Transform::identity(), None);
    }

    pub fn theme(&self) -> &'static Theme {
        self.theme
    }

    pub fn set_theme(&mut self, theme: &'static Theme) {
        self.theme = theme;
    }

    /// Starts a frame. `layout` names everything that decides where cards are and
    /// how their borders look; while it and the theme stay the same, cards are not redrawn.
    pub fn begin(&mut self, layout: &str) {
        let layout = format!("{:?} {layout}", self.theme.mode);
        if let Some(base) = self.base.as_ref().filter(|_| self.base_key == layout) {
            self.pixmap.data_mut().copy_from_slice(base.data());
            self.reuse_base = true;
            return;
        }
        self.reuse_base = false;
        self.background();
        let base = self.base.get_or_insert_with(|| self.pixmap.clone());
        base.data_mut().copy_from_slice(self.pixmap.data());
        self.base_key = layout;
    }

    /// Keeps the picture as it is now, to take it away as the next one comes.
    pub fn hold(&mut self) {
        self.held = Some(self.pixmap.clone());
        self.incoming = None;
    }

    /// Lets go of a held picture, and of the new one kept.
    pub fn drop_held(&mut self) {
        (self.held, self.incoming) = (None, None);
    }

    /// Whether a held picture is going while a new one, already drawn once, comes.
    pub fn sliding(&self) -> bool {
        self.held.is_some() && self.incoming.is_some()
    }

    /// Takes the held picture away as the new one comes, `k` of the way from 0
    /// to 1: the held one moves a quarter of the width aside and fades, then
    /// the new one moves in from as far the other side and comes up. For
    /// `way` 1 the held one goes to the left and the new one comes from the
    /// right; for -1 the other way round. Small moves and fades look smooth
    /// at the panel's few pictures a second, as a whole width sliding by
    /// would not. The new picture is the one drawn when this is first called,
    /// kept, so that later steps need not draw it again. At 1, lets both go
    /// and leaves the new one.
    pub fn slide_held(&mut self, k: f32, way: i32) {
        let same = |p: &Pixmap| p.width() == self.pixmap.width() && p.height() == self.pixmap.height();
        if self.held.as_ref().is_none_or(|h| !same(h)) {
            (self.held, self.incoming) = (None, None);
            return;
        }
        if self.incoming.as_ref().is_none_or(|p| !same(p)) {
            self.incoming = Some(self.pixmap.clone());
        }
        let (Some(held), Some(incoming)) = (self.held.take(), self.incoming.take()) else { return };
        if k >= 1.0 {
            self.pixmap.data_mut().copy_from_slice(incoming.data());
            return;
        }
        let k = k.max(0.0);
        let travel = self.pixmap.width() as f32 / 4.0 * if way < 0 { -1.0 } else { 1.0 };
        // Little of either half way: the two pictures hardly show through each other.
        let going = (1.0 - k / 0.55).clamp(0.0, 1.0);
        let coming = ((k - 0.45) / 0.55).clamp(0.0, 1.0);
        self.background();
        let mut paint = PixmapPaint { quality: FilterQuality::Nearest, ..Default::default() };
        if going > 0.0 {
            paint.opacity = going;
            self.pixmap.draw_pixmap((-travel * k).round() as i32, 0, held.as_ref(), &paint, Transform::identity(), None);
        }
        if coming > 0.0 {
            paint.opacity = coming;
            self.pixmap.draw_pixmap((travel * (1.0 - k)).round() as i32, 0, incoming.as_ref(), &paint, Transform::identity(), None);
        }
        (self.held, self.incoming) = (Some(held), Some(incoming));
    }

    /// Forgets the kept cards, for a picture drawn without `begin`.
    pub fn end_layout(&mut self) {
        self.base_key.clear();
        self.reuse_base = false;
    }

    fn keep_in_base(&mut self, r: Rect) {
        let Some(base) = self.base.as_mut() else { return };
        let (w, h, k) = (self.pixmap.width() as i32, self.pixmap.height() as i32, self.scale);
        let x0 = ((r.x * k - 2.0).floor() as i32).clamp(0, w);
        let x1 = ((r.max_x() * k + 2.0).ceil() as i32).clamp(0, w);
        let y0 = ((r.y * k - 2.0).floor() as i32).clamp(0, h);
        let y1 = ((r.max_y() * k + 2.0).ceil() as i32).clamp(0, h);
        let stride = (w * 4) as usize;
        let src = self.pixmap.data();
        let dst = base.data_mut();
        for y in y0..y1 {
            let a = y as usize * stride + x0 as usize * 4;
            let b = y as usize * stride + x1 as usize * 4;
            dst[a..b].copy_from_slice(&src[a..b]);
        }
    }

    /// Width of the layout, in its own units.
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    // MARK: Text

    /// Writes in the fonts `fonts` names from now on; kept as they are if none of them loads.
    pub fn set_fonts(&mut self, fonts: &FontSettings) {
        if self.fonts.chosen == *fonts {
            return;
        }
        match Fonts::load(fonts) {
            Ok(f) => self.fonts = f,
            Err(e) => eprintln!("FleetStrip: fonts {fonts:?}: {e}"),
        }
    }

    pub fn text_width(&mut self, s: &str, size: f32, weight: Weight) -> f32 {
        self.fonts.width(s, size, weight)
    }

    /// Draws one line with its baseline at `y`; returns the width used.
    pub fn text(&mut self, s: &str, x: f32, y: f32, st: Style) -> f32 {
        let w = self.fonts.width(s, st.size, st.weight);
        self.draw_text(s, w, x, y, st)
    }

    /// Like `text`, on a soft edge of `halo` about `width` wide around every
    /// letter, so that it reads over a busy picture: lines and dots behind it
    /// stop short of it.
    pub fn text_halo(&mut self, s: &str, x: f32, y: f32, st: Style, halo: Rgba, width: f32) -> f32 {
        let w = self.fonts.width(s, st.size, st.weight);
        let edge = st.color(halo);
        const AROUND: usize = 12;
        for i in 0..AROUND {
            let a = i as f32 * std::f32::consts::TAU / AROUND as f32;
            self.draw_text(s, w, x + width * a.cos(), y + width * a.sin(), edge);
        }
        self.draw_text(s, w, x, y, st)
    }

    /// Like `text`, but cut off with "…" so it is no wider than `max`.
    pub fn text_max(&mut self, s: &str, x: f32, y: f32, st: Style, max: f32) -> f32 {
        let color = st.color.unwrap_or(self.theme.ink);
        self.text_max_by(s, x, y, st, max, &|_| color)
    }

    /// Like `text_max`, each letter in the colour `ink` gives for how far its
    /// middle is from the start of the text, in layout units.
    pub fn text_max_by(&mut self, s: &str, x: f32, y: f32, st: Style, max: f32, ink: &dyn Fn(f32) -> Rgba) -> f32 {
        let w = self.fonts.width(s, st.size, st.weight);
        if w <= max {
            return self.draw_text_by(s, w, x, y, st, ink);
        }
        let chars: Vec<char> = s.chars().collect();
        for n in (0..chars.len()).rev() {
            let cut = format!("{}…", chars[..n].iter().collect::<String>().trim_end());
            let cw = self.fonts.width(&cut, st.size, st.weight);
            if cw <= max || n == 0 {
                return self.draw_text_by(&cut, cw, x, y, st, ink);
            }
        }
        0.0
    }

    fn draw_text(&mut self, s: &str, w: f32, x: f32, y: f32, st: Style) -> f32 {
        let color = st.color.unwrap_or(self.theme.ink);
        self.draw_text_by(s, w, x, y, st, &|_| color)
    }

    fn draw_text_by(&mut self, s: &str, w: f32, x: f32, y: f32, st: Style, ink: &dyn Fn(f32) -> Rgba) -> f32 {
        let left = match st.align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let k = self.scale;
        let (ox, oy) = self.origin;
        self.fonts.draw_by(&mut self.pixmap, s, (left - ox) * k, (y - oy) * k, st.size * k, st.weight, &|px| ink(px / k));
        w
    }

    /// A number with its smaller unit behind it, both on one baseline. Returns the width.
    #[allow(clippy::too_many_arguments)]
    pub fn value(&mut self, number: &str, unit: &str, x: f32, y: f32, size: f32, unit_size: f32, color: Rgba, align: Align) -> f32 {
        let gap = if unit.is_empty() { 0.0 } else { size * 0.08 };
        let nw = self.fonts.width(number, size, Weight::Semibold);
        let uw = if unit.is_empty() { 0.0 } else { self.fonts.width(unit, unit_size, Weight::Semibold) };
        let total = nw + gap + uw;
        let left = match align {
            Align::Left => x,
            Align::Center => x - total / 2.0,
            Align::Right => x - total,
        };
        self.text(number, left, y, Style::new(size).semibold().color(color));
        if !unit.is_empty() {
            self.text(unit, left + nw + gap, y, Style::new(unit_size).semibold().color(self.theme.ink2));
        }
        total
    }

    /// The width `value` would take.
    pub fn value_width(&mut self, number: &str, unit: &str, size: f32, unit_size: f32) -> f32 {
        let gap = if unit.is_empty() { 0.0 } else { size * 0.08 };
        let uw = if unit.is_empty() { 0.0 } else { self.fonts.width(unit, unit_size, Weight::Semibold) };
        self.fonts.width(number, size, Weight::Semibold) + gap + uw
    }

    /// Like `value`, at the first of `sizes` (number size, unit size) whose width fits in `max`.
    #[allow(clippy::too_many_arguments)]
    pub fn value_fit(&mut self, number: &str, unit: &str, x: f32, y: f32, sizes: &[(f32, f32)], max: f32, color: Rgba, align: Align) -> f32 {
        let gap = |size: f32| if unit.is_empty() { 0.0 } else { size * 0.08 };
        let fits = sizes.iter().copied().find(|&(n, u)| {
            let unit_w = if unit.is_empty() { 0.0 } else { self.fonts.width(unit, u, Weight::Semibold) };
            self.fonts.width(number, n, Weight::Semibold) + gap(n) + unit_w <= max
        });
        let (n, u) = fits.or(sizes.last().copied()).unwrap_or((24.0, 14.0));
        self.value(number, unit, x, y, n, u, color, align)
    }

    // MARK: Shapes

    pub fn fill_rect(&mut self, r: Rect, c: Rgba) {
        if let Some(rect) = r.skia() {
            self.pixmap.fill_rect(rect, &paint(c), self.transform(), None);
        }
    }

    pub fn background(&mut self) {
        // To the last pixel, where the picture is a little larger than the layout in it.
        let whole = |units: f32, pixels: u32| units.max(pixels as f32 / self.scale);
        let r = Rect::new(0.0, 0.0, whole(self.width, self.pixmap.width()), whole(self.height, self.pixmap.height()));
        if let (Some(rect), Some(shader)) =
            (r.skia(), vertical(0.0, r.h, self.theme.background_top, self.theme.background_bottom))
        {
            self.pixmap.fill_rect(rect, &shaded(shader), self.transform(), None);
        }
    }

    pub fn card(&mut self, r: Rect, border: Rgba, line_width: f32) {
        if self.in_layer {
            self.draw_card(r, border, line_width);
            return;
        }
        if self.reuse_base {
            return;
        }
        self.draw_card(r, border, line_width);
        self.keep_in_base(r);
    }

    fn draw_card(&mut self, r: Rect, border: Rgba, line_width: f32) {
        if let (Some(path), Some(shader)) = (rounded(r, 22.0), vertical(r.y, r.max_y(), self.theme.card_top, self.theme.card_bottom)) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }
        if let Some(path) = rounded(r.inset(line_width / 2.0, line_width / 2.0), 21.0) {
            let stroke = Stroke { width: line_width, ..Default::default() };
            self.pixmap.stroke_path(&path, &paint(border), &stroke, self.transform(), None);
        }
    }

    pub fn plain_card(&mut self, r: Rect) {
        self.card(r, self.theme.border, 1.5);
    }

    pub fn pill(&mut self, r: Rect, c: Rgba, radius: Option<f32>) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        if let Some(path) = rounded(r, radius.unwrap_or(r.h / 2.0)) {
            self.pixmap.fill_path(&path, &paint(c), FillRule::Winding, self.transform(), None);
        }
    }

    fn glow(&mut self, x: f32, y: f32, radius: f32, c: Rgba, strength: f32) {
        let outer = radius + 10.0;
        let stops = vec![
            GradientStop::new(0.0, c.alpha(strength).color()),
            GradientStop::new(radius / outer, c.alpha(strength).color()),
            GradientStop::new(1.0, c.alpha(0.0).color()),
        ];
        let center = Point::from_xy(x, y);
        if let (Some(shader), Some(path)) = (
            RadialGradient::new(center, 0.0, center, outer, stops, SpreadMode::Pad, Transform::identity()),
            PathBuilder::from_circle(x, y, outer),
        ) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }
    }

    /// A disc of `radius` shaded from its middle out: `stops` are (0 to 1 of the radius, colour).
    pub fn shaded_dot(&mut self, x: f32, y: f32, radius: f32, stops: &[(f32, Rgba)]) {
        let stops = stops.iter().map(|&(at, c)| GradientStop::new(at, c.color())).collect();
        let center = Point::from_xy(x, y);
        if let (Some(shader), Some(path)) = (
            RadialGradient::new(center, 0.0, center, radius, stops, SpreadMode::Pad, Transform::identity()),
            PathBuilder::from_circle(x, y, radius),
        ) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }
    }

    /// A circle's line.
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, width: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.stroke(&path, c, width, LineCap::Butt);
        }
    }

    pub fn dot(&mut self, x: f32, y: f32, radius: f32, c: Rgba, glow: bool) {
        if glow {
            self.glow(x, y, radius, c, self.theme.glow);
        }
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.pixmap.fill_path(&path, &paint(c), FillRule::Winding, self.transform(), None);
        }
    }

    pub fn rule(&mut self, x: f32, y: f32, w: f32) {
        self.fill_rect(Rect::new(x, y, w, 1.5), self.theme.border);
    }

    pub fn meter(&mut self, r: Rect, percent: Option<f64>, c: Rgba) {
        self.pill(r, c.alpha(0.18), None);
        if let Some(p) = percent.filter(|p| *p > 0.0) {
            let w = (r.w * p.min(100.0) as f32 / 100.0).max(r.h);
            self.pill(Rect::new(r.x, r.y, w, r.h), c, None);
        }
    }

    fn stroke(&mut self, path: &Path, c: Rgba, width: f32, cap: LineCap) {
        let s = Stroke { width, line_cap: cap, line_join: LineJoin::Round, ..Default::default() };
        self.pixmap.stroke_path(path, &paint(c), &s, self.transform(), None);
    }

    pub fn ring(&mut self, cx: f32, cy: f32, radius: f32, line: f32, percent: Option<f64>, c: Rgba) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        if let Some(track) = PathBuilder::from_circle(cx, cy, radius) {
            self.stroke(&track, c.alpha(0.18), line, LineCap::Butt);
        }
        let Some(p) = percent.filter(|p| *p >= 0.5) else { return };
        let end = -FRAC_PI_2 + TAU * p.min(100.0) as f32 / 100.0;
        let Some(path) = arc(cx, cy, radius, -FRAC_PI_2, end) else { return };
        if p > 5.0 {
            let k = self.theme.glow / 0.55;
            for (extra, a) in [(12.0, 0.06), (7.0, 0.10), (3.0, 0.16)] {
                self.stroke(&path, c.alpha(a * k), line + extra, LineCap::Round);
            }
        }
        self.stroke(&path, c, line, LineCap::Round);
    }

    /// History chart: newest value at the right edge, `top` is the value at full height.
    pub fn area(&mut self, r: Rect, h: &History, top: f64, c: Rgba, line: f32, grid: bool) {
        if grid {
            for f in [0.0, 0.5, 1.0] {
                self.fill_rect(Rect::new(r.x, r.y + r.h * f - 0.5, r.w, 1.0), self.theme.grid);
            }
        }
        if h.len() < 2 || top <= 0.0 {
            return;
        }
        let step = r.w / (h.capacity() - 1) as f32;
        let x0 = r.max_x() - step * (h.len() - 1) as f32;
        let pts: Vec<(f32, f32)> = h
            .values()
            .enumerate()
            .map(|(i, v)| (x0 + step * i as f32, r.max_y() - r.h * (v / top).clamp(0.0, 1.0) as f32))
            .collect();

        let mut fill = PathBuilder::new();
        fill.move_to(pts[0].0, r.max_y());
        for &(x, y) in &pts {
            fill.line_to(x, y);
        }
        fill.line_to(r.max_x(), r.max_y());
        fill.close();
        if let (Some(path), Some(shader)) = (fill.finish(), vertical(r.y, r.max_y(), c.alpha(0.45), c.alpha(0.03))) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }

        let mut stroke = PathBuilder::new();
        stroke.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            stroke.line_to(x, y);
        }
        if let Some(path) = stroke.finish() {
            self.stroke(&path, c, line, LineCap::Round);
        }
        let (lx, ly) = pts[pts.len() - 1];
        self.dot(lx - 1.0, ly, line + 1.5, c, true);
    }

    /// A rounded bar split into coloured parts, each with a 2 px gap after it.
    pub fn segmented(&mut self, r: Rect, radius: f32, track: Rgba, parts: &[(f32, Rgba)]) {
        let (Some(path), Some(mut mask)) = (rounded(r, radius), Mask::new(self.pixmap.width(), self.pixmap.height())) else {
            return;
        };
        let ts = self.transform();
        mask.fill_path(&path, FillRule::Winding, true, ts);
        let fill = |pm: &mut Pixmap, rect: Rect, c: Rgba| {
            if let Some(rr) = rect.skia() {
                pm.fill_rect(rr, &paint(c), ts, Some(&mask));
            }
        };
        fill(&mut self.pixmap, r, track);
        let mut x = r.x;
        for &(w, c) in parts {
            if w > 2.0 {
                fill(&mut self.pixmap, Rect::new(x, r.y, w - 2.0, r.h), c);
            }
            x += w;
        }
    }

    /// A pill shading from `left` to `right`.
    pub fn gradient_pill(&mut self, r: Rect, left: Rgba, right: Rgba) {
        let shader = LinearGradient::new(
            Point::from_xy(r.x, 0.0),
            Point::from_xy(r.max_x().max(r.x + 0.01), 0.0),
            vec![GradientStop::new(0.0, left.color()), GradientStop::new(1.0, right.color())],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let (Some(path), Some(shader)) = (rounded(r, r.h / 2.0), shader) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }
    }

    /// A rounded rectangle's outline, drawn inside it.
    /// A picture in `r` with rounded corners: filling it and cut to it, or
    /// (`fit`) whole and centred in it. `opacity` from 0 to 1, to fade it in.
    /// Draws `image` in `r` as `fit` says, its corners rounded by `radius`, at `opacity`.
    pub fn picture(&mut self, r: Rect, radius: f32, image: &Pixmap, fit: Fit, opacity: f32) {
        let (iw, ih) = (image.width() as f32, image.height() as f32);
        if iw < 1.0 || ih < 1.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        if fit == Fit::Blur {
            // Dimmed toward the card, so that the picture itself stands out.
            if let Some(wash) = blurred(image, self.theme.card_bottom.alpha(0.3)) {
                let s = (r.w / wash.width() as f32).max(r.h / wash.height() as f32);
                let (x, y) = (r.x + (r.w - wash.width() as f32 * s) / 2.0, r.y + (r.h - wash.height() as f32 * s) / 2.0);
                self.pattern(r, radius, &wash, Transform::from_row(s, 0.0, 0.0, s, x, y), FilterQuality::Bilinear, opacity);
            }
        }
        let (sx, sy) = match fit {
            Fit::Fill => ((r.w / iw).max(r.h / ih), (r.w / iw).max(r.h / ih)),
            Fit::Whole | Fit::Blur => ((r.w / iw).min(r.h / ih), (r.w / iw).min(r.h / ih)),
            Fit::Stretch => (r.w / iw, r.h / ih),
        };
        let (w, h) = (iw * sx, ih * sy);
        let (x, y) = (r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0);
        let shape = if fit.inside() { Rect::new(x, y, w, h) } else { r };
        // One pixel of the picture to one of the canvas, as a video's frames are made: no filtering.
        // As good as one to one where it is out by less than a pixel from side to side.
        let same = |drawn: f32, pixels: f32| (drawn * self.scale - pixels).abs() < 0.75;
        let exact = same(w, iw) && same(h, ih);
        let quality = if exact { FilterQuality::Nearest } else { FilterQuality::Bicubic };
        self.pattern(shape, radius, image, Transform::from_row(sx, 0.0, 0.0, sy, x, y), quality, opacity);
    }

    /// Fills `shape`, its corners rounded by `radius`, with `image` placed by `place`.
    fn pattern(&mut self, shape: Rect, radius: f32, image: &Pixmap, place: Transform, quality: FilterQuality, opacity: f32) {
        let Some(path) = rounded(shape, radius.min(shape.w / 2.0).min(shape.h / 2.0)) else { return };
        let shader = Pattern::new(image.as_ref(), SpreadMode::Pad, quality, opacity.clamp(0.0, 1.0), place);
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, self.transform(), None);
    }

    pub fn outline(&mut self, r: Rect, radius: f32, c: Rgba, width: f32) {
        if let Some(path) = rounded(r.inset(width / 2.0, width / 2.0), (radius - width / 2.0).max(0.0)) {
            let stroke = Stroke { width, ..Default::default() };
            self.pixmap.stroke_path(&path, &paint(c), &stroke, self.transform(), None);
        }
    }

    /// Part of a circle's line, from `start` to `end` (radians, clockwise from the right), with round ends.
    pub fn arc_line(&mut self, cx: f32, cy: f32, radius: f32, start: f32, end: f32, width: f32, c: Rgba) {
        if let Some(path) = arc(cx, cy, radius, start, end) {
            self.stroke(&path, c, width, LineCap::Round);
        }
    }

    /// A straight line with round ends.
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            self.stroke(&path, c, width, LineCap::Round);
        }
    }

    /// Many discs of one colour, (x, y, radius) each, filled at once.
    pub fn dots(&mut self, dots: &[(f32, f32, f32)], c: Rgba) {
        let mut pb = PathBuilder::new();
        for &(x, y, r) in dots {
            pb.push_circle(x, y, r);
        }
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(&path, &paint(c), FillRule::Winding, self.transform(), None);
        }
    }

    /// Many straight lines of one colour, (x0, y0, x1, y1) each, drawn at once with round ends.
    pub fn lines(&mut self, lines: &[(f32, f32, f32, f32)], width: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        for &(x0, y0, x1, y1) in lines {
            pb.move_to(x0, y0);
            pb.line_to(x1, y1);
        }
        if let Some(path) = pb.finish() {
            self.stroke(&path, c, width, LineCap::Round);
        }
    }

    /// A filled shape through `points`.
    pub fn polygon(&mut self, points: &[(f32, f32)], c: Rgba) {
        let Some((&(x0, y0), rest)) = points.split_first() else { return };
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        for &(x, y) in rest {
            pb.line_to(x, y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(&path, &paint(c), FillRule::Winding, self.transform(), None);
        }
    }

    /// A day of prices: `points` are (0 to 1 across the day, price). A dashed
    /// line marks `base`, the price the day is measured from.
    pub fn price_line(&mut self, r: Rect, points: &[(f32, f64)], base: f64, c: Rgba) {
        let lo = points.iter().map(|p| p.1).fold(base, f64::min);
        let hi = points.iter().map(|p| p.1).fold(base, f64::max);
        let span = (hi - lo).max(hi.abs() * 1e-4).max(1e-9);
        let y = |v: f64| r.max_y() - r.h * ((v - lo) / span) as f32;
        let by = y(base);
        let mut x = r.x;
        while x < r.max_x() {
            self.fill_rect(Rect::new(x, by - 0.75, 3.0f32.min(r.max_x() - x), 1.5), self.theme.ink3.alpha(0.7));
            x += 7.0;
        }
        if points.len() < 2 {
            return;
        }
        let pts: Vec<(f32, f32)> = points.iter().map(|&(f, v)| (r.x + r.w * f, y(v))).collect();
        let mut fill = PathBuilder::new();
        fill.move_to(pts[0].0, by);
        for &(x, y) in &pts {
            fill.line_to(x, y);
        }
        fill.line_to(pts[pts.len() - 1].0, by);
        fill.close();
        let (top, bottom) = (r.y.min(by - 0.01), r.max_y().max(by + 0.01));
        let above = by > r.y + 1.0;
        let shader = LinearGradient::new(
            Point::from_xy(0.0, top),
            Point::from_xy(0.0, bottom),
            vec![
                GradientStop::new(0.0, c.alpha(if above { 0.32 } else { 0.0 }).color()),
                GradientStop::new(((by - top) / (bottom - top)).clamp(0.0, 1.0), c.alpha(0.0).color()),
                GradientStop::new(1.0, c.alpha(if by < r.max_y() - 1.0 { 0.32 } else { 0.0 }).color()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let (Some(path), Some(shader)) = (fill.finish(), shader) {
            self.pixmap.fill_path(&path, &shaded(shader), FillRule::Winding, self.transform(), None);
        }
        let mut stroke = PathBuilder::new();
        stroke.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            stroke.line_to(x, y);
        }
        if let Some(path) = stroke.finish() {
            self.stroke(&path, c, 2.0, LineCap::Round);
        }
    }

    pub fn stroke_rect(&mut self, r: Rect, c: Rgba, width: f32) {
        if let Some(rect) = r.skia() {
            let path = PathBuilder::from_rect(rect);
            let s = Stroke { width, line_join: LineJoin::Miter, ..Default::default() };
            self.pixmap.stroke_path(&path, &paint(c), &s, self.transform(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_comes_in_as_the_one_before_goes() {
        // The one before red on its left half only, the new one blue.
        let at = |way: i32, steps: &[f32], x: u32| {
            let mut c = Canvas::new(200, 20).unwrap();
            c.pixmap.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
            c.fill_rect(Rect::new(0.0, 0.0, 100.0, 20.0), Rgba::hex(0xFF0000));
            c.hold();
            c.pixmap.fill(tiny_skia::Color::from_rgba8(0, 0, 255, 255));
            for &k in steps {
                c.slide_held(k, way);
            }
            let p = c.pixmap.pixel(x, 10).unwrap();
            (p.red(), p.blue())
        };
        // Early on, the one before, moving aside: to the left for the next desktop, to the right for the one before.
        assert!(at(1, &[0.2], 40).0 > 150);
        assert!(at(1, &[0.2], 95).0 < 60, "{:?}", at(1, &[0.2], 95));
        assert!(at(-1, &[0.2], 105).0 > 150);
        // Late on, the new one, drawn once at the start and kept.
        assert!(at(1, &[0.0, 0.9], 40).1 > 200);
        // At the end, the new one alone, and nothing held.
        let mut c = Canvas::new(200, 20).unwrap();
        c.hold();
        c.pixmap.fill(tiny_skia::Color::from_rgba8(0, 0, 255, 255));
        c.slide_held(0.5, 1);
        c.slide_held(1.0, 1);
        assert_eq!(c.pixmap.pixel(10, 10).unwrap().blue(), 255);
        assert!(!c.sliding());
    }

    #[test]
    fn fonts_not_installed_fall_back_to_the_defaults() {
        let mut c = Canvas::new(120, 120).unwrap();
        let width = c.text_width("12 月 Sky 星空", 20.0, Weight::Medium);
        c.set_fonts(&FontSettings { chinese: "No Such Font".into(), latin: "Nor This One".into() });
        assert_eq!(c.text_width("12 月 Sky 星空", 20.0, Weight::Medium), width);
        assert!(width > 0.0);
    }

    #[test]
    fn pictures_fill_their_card_as_chosen() {
        // A red picture twice as wide as high, in a square on a black canvas.
        let mut red = Pixmap::new(80, 40).unwrap();
        red.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let r = Rect::new(10.0, 10.0, 100.0, 100.0);
        let at = |fit: Fit, x: u32, y: u32| {
            let mut c = Canvas::new(120, 120).unwrap();
            c.pixmap.fill(tiny_skia::Color::BLACK);
            c.picture(r, 0.0, &red, fit, 1.0);
            let p = c.pixmap.pixel(x, y).unwrap();
            (p.red(), p.green(), p.blue())
        };
        let (middle, top) = ((60, 60), (60, 15));
        for fit in Fit::ALL {
            assert_eq!(at(fit, middle.0, middle.1), (255, 0, 0), "{fit:?}");
        }
        // Filling or stretched, the picture reaches the top; whole, it does not.
        assert_eq!(at(Fit::Fill, top.0, top.1), (255, 0, 0));
        assert_eq!(at(Fit::Stretch, top.0, top.1), (255, 0, 0));
        assert_eq!(at(Fit::Whole, top.0, top.1), (0, 0, 0));
        // On a blur, its colour washes over the rest of the card, dimmed toward the card's.
        let (r, g, b) = at(Fit::Blur, top.0, top.1);
        assert!(r > 120 && r < 255 && g < 60 && b < 60, "{:?}", (r, g, b));
    }
}
