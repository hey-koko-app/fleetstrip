//! The app icon and the menu bar icon, drawn in code so no image files are needed.

use crate::theme::Rgba;
use crate::render::{Rect, arc, rounded};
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

/// The app icon at `px` x `px`: a wide little screen with three gauges.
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
    let fill = |pm: &mut Pixmap, r: Rect, radius: f32, a: Rgba, b: Rgba| {
        if let Some(p) = rounded(r, radius) {
            pm.fill_path(&p, &gradient(r.y, r.max_y(), a, b), FillRule::Winding, t, None);
        }
    };
    fill(&mut pm, body, 186.0, Rgba::hex(0x33415A), Rgba::hex(0x121823));
    fill(&mut pm, Rect::new(160.0, 372.0, 704.0, 280.0), 48.0, Rgba::hex(0x05070A), Rgba::hex(0x0B0E14));
    let gauges = [(Rgba::hex(0x338CED), 0.72), (Rgba::hex(0xE76624), 0.45), (Rgba::hex(0x00A888), 0.86)];
    for (i, (c, f)) in gauges.into_iter().enumerate() {
        let (cx, cy) = (290.0 + i as f32 * 222.0, 512.0);
        let stroke = Stroke { width: 30.0, line_cap: LineCap::Round, ..Default::default() };
        if let Some(p) = tiny_skia::PathBuilder::from_circle(cx, cy, 76.0) {
            pm.stroke_path(&p, &solid(c.alpha(0.25)), &stroke, t, None);
        }
        let start = -std::f32::consts::FRAC_PI_2;
        if let Some(p) = arc(cx, cy, 76.0, start, start + std::f32::consts::TAU * f) {
            pm.stroke_path(&p, &solid(c), &stroke, t, None);
        }
    }
    Some(pm)
}

/// The menu bar icon, black on transparent (macOS tints it). 36 px = 18 pt at 2x.
/// `ok` draws the gauges inside the screen; otherwise the screen is crossed out.
pub fn tray(ok: bool) -> (Vec<u8>, u32, u32) {
    let size = 36;
    let Some(mut pm) = Pixmap::new(size, size) else { return (vec![0; 4], 1, 1) };
    let black = solid(Rgba::hex(0));
    let t = Transform::identity();
    if let Some(p) = rounded(Rect::new(2.5, 9.5, 31.0, 17.0), 4.5) {
        pm.stroke_path(&p, &black, &Stroke { width: 2.6, ..Default::default() }, t, None);
    }
    if ok {
        for (i, h) in [8.0, 11.0, 6.0, 9.0].into_iter().enumerate() {
            let x = 8.0 + i as f32 * 5.5;
            if let Some(p) = rounded(Rect::new(x, 22.5 - h, 3.2, h), 1.4) {
                pm.fill_path(&p, &black, FillRule::Winding, t, None);
            }
        }
    } else {
        let mut b = tiny_skia::PathBuilder::new();
        b.move_to(9.0, 23.0);
        b.line_to(27.0, 13.0);
        if let Some(p) = b.finish() {
            pm.stroke_path(&p, &black, &Stroke { width: 2.6, line_cap: LineCap::Round, ..Default::default() }, t, None);
        }
    }
    // tiny-skia stores premultiplied colour; for black that equals straight alpha.
    (pm.data().to_vec(), size, size)
}
