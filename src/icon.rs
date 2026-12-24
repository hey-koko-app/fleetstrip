//! The app icon and the menu bar icon, drawn in code so no image files are needed.

use crate::theme::Rgba;
use crate::render::{Rect, rounded};
use tiny_skia::{
    FillRule, GradientStop, LineCap, LinearGradient, Paint, Pixmap, Point, Shader, SpreadMode, Stroke, Transform,
};

fn solid(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.color());
    p.anti_alias = true;
    p
}

fn gradient(top: f32, bottom: f32, a: Rgba, b: Rgba) -> Paint<'static> {
    let shader = LinearGradient::new(
        Point::from_xy(0.0, top),
        Point::from_xy(0.0, bottom),
        vec![GradientStop::new(0.0, a.color()), GradientStop::new(1.0, b.color())],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(a.color()));
    Paint { shader, anti_alias: true, ..Default::default() }
}

/// The menu bar icon's drawing, on its 36 x 36 canvas: a wide screen with bars in it.
const SCREEN: Rect = Rect::new(2.5, 9.5, 31.0, 17.0);
const SCREEN_RADIUS: f32 = 4.5;
const LINE: f32 = 2.6;
const BARS: [f32; 4] = [8.0, 11.0, 6.0, 9.0];
const BAR_RADIUS: f32 = 1.4;

/// The bar `i`, standing on the same line as the others.
fn bar(i: usize) -> Rect {
    let h = BARS[i];
    Rect::new(8.0 + i as f32 * 5.5, 22.5 - h, 3.2, h)
}

/// The app icon at `px` x `px`: the menu bar icon on a dark tile, its screen
/// black and its bars in the panel's colours.
pub fn app(px: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(px, px)?;
    let t = Transform::from_scale(px as f32 / 1024.0, px as f32 / 1024.0);
    let body = Rect::new(100.0, 100.0, 824.0, 824.0);
    // Soft shadow below the body.
    for i in 0..10 {
        let grow = i as f32 * 3.0;
        let r = Rect::new(body.x - grow, body.y + 12.0 - grow + 6.0, body.w + 2.0 * grow, body.h + 2.0 * grow);
        if let Some(p) = rounded(r, 186.0 + grow) {
            pm.fill_path(&p, &solid(Rgba::hex(0).alpha(0.02)), FillRule::Winding, t, None);
        }
    }
    let fill = |pm: &mut Pixmap, r: Rect, radius: f32, a: Rgba, b: Rgba, t: Transform| {
        if let Some(p) = rounded(r, radius) {
            pm.fill_path(&p, &gradient(r.y, r.max_y(), a, b), FillRule::Winding, t, None);
        }
    };
    fill(&mut pm, body, 186.0, Rgba::hex(0x33415A), Rgba::hex(0x121823), t);
    // The menu bar icon, 21 times its size, in the middle of the tile.
    let (k, middle) = (21.0, 18.0);
    let t = t.pre_concat(Transform::from_row(k, 0.0, 0.0, k, 512.0 - middle * k, 512.0 - middle * k));
    fill(&mut pm, SCREEN, SCREEN_RADIUS, Rgba::hex(0x05070A), Rgba::hex(0x0B0E14), t);
    if let Some(p) = rounded(SCREEN, SCREEN_RADIUS) {
        // Thinner than in the menu bar, where it has to hold at 18 points.
        pm.stroke_path(&p, &solid(Rgba::hex(0xE9EEF5).alpha(0.9)), &Stroke { width: 2.0, ..Default::default() }, t, None);
    }
    let colours = [0x338CED, 0xE76624, 0x00A888, 0x338CED];
    for (i, c) in colours.into_iter().enumerate() {
        if let Some(p) = rounded(bar(i), BAR_RADIUS) {
            pm.fill_path(&p, &solid(Rgba::hex(c)), FillRule::Winding, t, None);
        }
    }
    Some(pm)
}

/// The menu bar icon, black on transparent (macOS tints it). 36 px = 18 pt at 2x.
/// `ok` draws the bars inside the screen; otherwise the screen is crossed out.
pub fn tray(ok: bool) -> (Vec<u8>, u32, u32) {
    drawn(ok, 0)
}

/// The same for a taskbar, which tints no icons: white on a dark one.
pub fn taskbar(ok: bool, dark: bool) -> (Vec<u8>, u32, u32) {
    drawn(ok, if dark { 0xFFFFFF } else { 0 })
}

fn drawn(ok: bool, ink: u32) -> (Vec<u8>, u32, u32) {
    let size = 36;
    let Some(mut pm) = Pixmap::new(size, size) else { return (vec![0; 4], 1, 1) };
    let ink = solid(Rgba::hex(ink));
    let t = Transform::identity();
    if let Some(p) = rounded(SCREEN, SCREEN_RADIUS) {
        pm.stroke_path(&p, &ink, &Stroke { width: LINE, ..Default::default() }, t, None);
    }
    if ok {
        for i in 0..BARS.len() {
            if let Some(p) = rounded(bar(i), BAR_RADIUS) {
                pm.fill_path(&p, &ink, FillRule::Winding, t, None);
            }
        }
    } else {
        let mut b = tiny_skia::PathBuilder::new();
        b.move_to(9.0, 23.0);
        b.line_to(27.0, 13.0);
        if let Some(p) = b.finish() {
            pm.stroke_path(&p, &ink, &Stroke { width: 2.6, line_cap: LineCap::Round, ..Default::default() }, t, None);
        }
    }
    // tiny-skia stores premultiplied colour, icons are taken with straight alpha.
    let rgba = pm.pixels().iter().map(|p| p.demultiply()).flat_map(|p| [p.red(), p.green(), p.blue(), p.alpha()]).collect();
    (rgba, size, size)
}
