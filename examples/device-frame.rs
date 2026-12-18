//! Puts a snapshot inside a drawing of the panel, for the README.
//!
//! ```text
//! cargo run --release --example device-frame -- IN.png OUT.png
//! ```
//!
//! The panel is drawn face on and to scale: a 272 × 70 mm case (the size of the
//! Trofeo Vision 11.3"), black glass with an even border round the picture, and a
//! polished edge. The picture keeps its own pixels; only the case is drawn round
//! it, on a transparent background with a soft shadow. IN and OUT may be the same
//! file.

use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, Path, PathBuilder,
    Pattern, Pixmap, Point, PremultipliedColorU8, Shader, SpreadMode, Transform,
};

/// The case, in millimetres.
const CASE_W: f32 = 272.0;
const CASE_H: f32 = 70.0;
const CASE_CORNER: f32 = 6.0;
/// The polished edge round the front.
const EDGE: f32 = 0.55;
/// The corners of the lit area.
const SCREEN_CORNER: f32 = 1.0;
/// The narrowest glass border, for pictures not as wide as the case.
const MIN_BORDER: f32 = 3.0;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("usage: device-frame IN.png OUT.png");
        std::process::exit(2);
    };
    let screen = Pixmap::load_png(input).expect("read the picture");
    frame(&screen).save_png(output).expect("write the framed picture");
}

fn frame(screen: &Pixmap) -> Pixmap {
    let (sw, sh) = (screen.width() as f32, screen.height() as f32);
    let aspect = sw / sh;
    // An even border b fits the picture into the case: (W - 2b) / (H - 2b) = aspect.
    let border_mm = if aspect > CASE_W / CASE_H {
        ((aspect * CASE_H - CASE_W) / (2.0 * (aspect - 1.0))).max(MIN_BORDER)
    } else {
        MIN_BORDER
    };
    let mm = sw / (CASE_W - 2.0 * border_mm);
    let border = (border_mm * mm).round();
    let (case_w, case_h) = (sw + 2.0 * border, sh + 2.0 * border);

    let pad = (border * 0.6).round();
    let drop = (border * 0.25).round();
    let (w, h) = (case_w + 2.0 * pad, case_h + 2.0 * pad + drop);
    let mut out = Pixmap::new(w as u32, h as u32).expect("picture size");
    let (x, y) = (pad, pad);

    // Shadow: the case's outline, a little lower and narrower, blurred.
    let mut shadow = Pixmap::new(w as u32, h as u32).expect("picture size");
    let inset = border * 0.6;
    shadow.fill_path(
        &rounded(x + inset, y + drop + inset * 0.5, case_w - 2.0 * inset, case_h - inset * 0.5, CASE_CORNER * mm),
        &solid(Color::from_rgba8(0, 0, 0, 150)),
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    blur_alpha(&mut shadow, (border * 0.3) as usize);
    out.draw_pixmap(0, 0, shadow.as_ref(), &Default::default(), Transform::identity(), None);

    // Polished edge: the whole front, light at the top where it catches the light.
    let corner = CASE_CORNER * mm;
    out.fill_path(
        &rounded(x, y, case_w, case_h, corner),
        &vertical(y, case_h, &[(0.0, 0xE6E8EB), (0.08, 0xB9BCC0), (0.55, 0x7E8186), (1.0, 0x4E5156)]),
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // Glass.
    let edge = EDGE * mm;
    let glass = rounded(x + edge, y + edge, case_w - 2.0 * edge, case_h - 2.0 * edge, corner - edge);
    out.fill_path(
        &glass,
        &vertical(y, case_h, &[(0.0, 0x111214), (0.5, 0x0A0B0C), (1.0, 0x070708)]),
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    // The picture, pixel for pixel.
    let (sx, sy) = (x + border, y + border);
    let lit = rounded(sx, sy, sw, sh, SCREEN_CORNER * mm);
    let picture = Paint {
        shader: Pattern::new(
            screen.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            Transform::from_translate(sx, sy),
        ),
        anti_alias: true,
        ..Default::default()
    };
    out.fill_path(&lit, &picture, FillRule::Winding, Transform::identity(), None);

    // A faint reflection on the glass border, strongest along the top.
    let mut ring = PathBuilder::new();
    ring.push_path(&glass);
    ring.push_path(&lit);
    let ring = ring.finish().expect("glass ring");
    let shine = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x, y + border * 1.6),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 14)),
            GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("gradient");
    out.fill_path(&ring, &paint(shine), FillRule::EvenOdd, Transform::identity(), None);

    out
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    // Distance of a cubic's control points from the corner, for a quarter circle.
    let k = r * (1.0 - 0.552_284_8);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
    pb.finish().expect("rounded rectangle")
}

fn paint(shader: Shader<'static>) -> Paint<'static> {
    Paint { shader, anti_alias: true, ..Default::default() }
}

fn solid(color: Color) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.set_color(color);
    p
}

/// A top-to-bottom gradient over `top..top + height`, stops as (offset, 0xRRGGBB).
fn vertical(top: f32, height: f32, stops: &[(f32, u32)]) -> Paint<'static> {
    let stops = stops
        .iter()
        .map(|&(at, rgb)| {
            let [_, r, g, b] = rgb.to_be_bytes();
            GradientStop::new(at, Color::from_rgba8(r, g, b, 255))
        })
        .collect();
    let shader = LinearGradient::new(
        Point::from_xy(0.0, top),
        Point::from_xy(0.0, top + height),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("gradient");
    paint(shader)
}

/// Blurs a black-only pixmap: three box blurs on its alpha come close to a Gaussian.
fn blur_alpha(pixmap: &mut Pixmap, radius: usize) {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let mut alpha: Vec<u32> = pixmap.pixels().iter().map(|p| u32::from(p.alpha())).collect();
    let mut tmp = vec![0u32; alpha.len()];
    for _ in 0..3 {
        box_pass(&alpha, &mut tmp, w, h, radius, 1, w);
        box_pass(&tmp, &mut alpha, h, w, radius, w, 1);
    }
    for (p, a) in pixmap.pixels_mut().iter_mut().zip(alpha) {
        *p = PremultipliedColorU8::from_rgba(0, 0, 0, a.min(255) as u8).expect("black is premultiplied");
    }
}

/// One box blur along lines of `len` samples `step` apart; lines start `line` apart.
fn box_pass(src: &[u32], dst: &mut [u32], len: usize, lines: usize, radius: usize, step: usize, line: usize) {
    let width = (2 * radius + 1) as u32;
    for l in 0..lines {
        let at = |i: usize| l * line + i * step;
        let mut sum: u32 = (0..=radius.min(len - 1)).map(|i| src[at(i)]).sum();
        for i in 0..len {
            dst[at(i)] = (sum + width / 2) / width;
            if i + radius + 1 < len {
                sum += src[at(i + radius + 1)];
            }
            if i >= radius {
                sum -= src[at(i - radius)];
            }
        }
    }
}
