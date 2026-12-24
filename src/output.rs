//! Turns a drawn picture into what the panel takes: oriented, padded and JPEG-encoded.

use crate::panel::MAX_JPEG;
use std::borrow::Cow;
use tiny_skia::Pixmap;

/// Turns the picture the way the panel is mounted and pads it to `height` rows
/// (centred, black) as the settings ask. A `standing` picture, drawn taller than
/// wide, is turned a quarter counter-clockwise so that its top lies along the
/// panel's left edge; `rotate_180` then turns the whole upside down. Returns
/// RGBA bytes with the width and height; the picture itself when nothing changes.
pub fn orient(p: &Pixmap, standing: bool, rotate_180: bool, height: u32) -> (Cow<'_, [u8]>, u32, u32) {
    let (pw, ph) = (p.width() as usize, p.height() as usize);
    let (w, h) = if standing { (ph, pw) } else { (pw, ph) };
    if !standing && !rotate_180 && height as usize <= h {
        return (Cow::Borrowed(p.data()), w as u32, h as u32);
    }
    let out_h = (height as usize).max(h);
    let mut out = vec![0u8; w * out_h * 4];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let top = (out_h - h) / 2;
    let row = w * 4;
    let src = p.data();
    for y in 0..h {
        let dst = &mut out[(top + y) * row..(top + y + 1) * row];
        if standing {
            // The panel's row y is the picture's column pw - 1 - y, read from the top down.
            let column = pw - 1 - y;
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let i = (x * pw + column) * 4;
                px.copy_from_slice(&src[i..i + 4]);
            }
        } else {
            dst.copy_from_slice(&src[y * row..(y + 1) * row]);
        }
    }
    if rotate_180 {
        // Reversing the bytes reverses the pixel order and each pixel's channels;
        // the second pass puts the channels back.
        out.reverse();
        for px in out.chunks_exact_mut(4) {
            px.reverse();
        }
    }
    (Cow::Owned(out), w as u32, out_h as u32)
}

/// Darkens the picture to `percent` of its brightness. The panel has no control
/// of its own backlight (its maker's app does the same), so every colour value
/// is scaled: 50 looks about half as bright. Black stays as black as the panel
/// shows it.
pub fn dim(rgba: &mut [u8], percent: u32) {
    if percent >= 100 {
        return;
    }
    let scaled: [u8; 256] = std::array::from_fn(|c| ((c as u32 * percent + 50) / 100) as u8);
    for px in rgba.chunks_exact_mut(4) {
        for c in &mut px[..3] {
            *c = scaled[*c as usize];
        }
    }
}

/// Turns a picture clockwise by a quarter (90) or three (270), for panels whose
/// rows run the other way; other angles leave it as it is. Returns RGBA bytes
/// with the width and height.
pub fn turn(rgba: Cow<'_, [u8]>, w: u32, h: u32, degrees: u32) -> (Cow<'_, [u8]>, u32, u32) {
    if degrees != 90 && degrees != 270 {
        return (rgba, w, h);
    }
    let (wide, high) = (w as usize, h as usize);
    let mut out = vec![0u8; rgba.len()];
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        // The turned picture's row and column, and where that pixel was.
        let (y, x) = (i / high, i % high);
        let from = if degrees == 90 { (high - 1 - x) * wide + y } else { x * wide + wide - 1 - y };
        px.copy_from_slice(&rgba[from * 4..from * 4 + 4]);
    }
    (Cow::Owned(out), h, w)
}

/// The picture as raw pixels of 16 bits.
pub fn rgb565(rgba: &[u8], big_endian: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 2);
    for px in rgba.chunks_exact(4) {
        let v = (px[0] as u16 >> 3) << 11 | (px[1] as u16 >> 2) << 5 | px[2] as u16 >> 3;
        out.extend_from_slice(&if big_endian { v.to_be_bytes() } else { v.to_le_bytes() });
    }
    out
}

/// How finely a JPEG keeps colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chroma {
    /// 4:4:4, full resolution: small coloured text stays sharp. The panel
    /// decodes about 13 such pictures a second.
    Full,
    /// 4:2:0, half resolution each way: coloured edges soften a little, and
    /// the panel decodes about 26 a second.
    Half,
}

impl Chroma {
    /// As FLEETSTRIP_TIMING writes it.
    pub fn name(self) -> &'static str {
        match self {
            Chroma::Full => "4:4:4",
            Chroma::Half => "4:2:0",
        }
    }
}

/// Encodes the picture, keeping colour as `chroma` says. Quality steps down
/// only if the picture would have more than `most` bytes, the last step being
/// good enough unless it exceeds what the panel accepts.
pub fn jpeg(rgba: &[u8], width: u32, height: u32, chroma: Chroma, most: usize) -> Option<Vec<u8>> {
    let mut last = None;
    for q in [95, 90, 85, 75, 60] {
        let out = encode_moz(rgba, width, height, q, chroma)?;
        let enough = out.len() <= most;
        last = Some(out).filter(|o| o.len() < MAX_JPEG);
        if enough && last.is_some() {
            break;
        }
    }
    last
}

/// libjpeg-turbo (through mozjpeg, set to its fastest baseline profile): SIMD on
/// ARM and x86, and the C sources build without extra tools.
fn encode_moz(rgba: &[u8], width: u32, height: u32, quality: u8, chroma: Chroma) -> Option<Vec<u8>> {
    use mozjpeg::{ColorSpace, Compress};
    std::panic::catch_unwind(|| {
        let mut c = Compress::new(ColorSpace::JCS_EXT_RGBA);
        c.set_fastest_defaults();
        c.set_size(width as usize, height as usize);
        c.set_quality(quality as f32);
        let side = if chroma == Chroma::Half { 2 } else { 1 };
        c.set_chroma_sampling_pixel_sizes((side, side), (side, side));
        let mut c = c.start_compress(Vec::with_capacity(512 * 1024)).ok()?;
        c.write_scanlines(rgba).ok()?;
        c.finish().ok()
    })
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_and_padding() {
        let mut p = Pixmap::new(2, 1).unwrap();
        p.data_mut().copy_from_slice(&[1, 1, 1, 255, 2, 2, 2, 255]);
        let (v, w, h) = orient(&p, false, true, 3);
        assert_eq!((w, h), (2, 3));
        // Row 1 holds the picture, reversed; rows 0 and 2 are black.
        assert_eq!(&v[8..16], &[2, 2, 2, 255, 1, 1, 1, 255]);
        assert_eq!(&v[0..4], &[0, 0, 0, 255]);
    }

    /// A picture 2 wide and 3 high, each pixel's red its number, row by row.
    fn standing_picture() -> Pixmap {
        let mut p = Pixmap::new(2, 3).unwrap();
        for (n, px) in p.data_mut().chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[n as u8, 0, 0, 255]);
        }
        p
    }

    fn reds(v: &[u8]) -> Vec<u8> {
        v.chunks_exact(4).map(|px| px[0]).collect()
    }

    #[test]
    fn a_standing_picture_lies_with_its_top_on_the_left() {
        let p = standing_picture();
        // 0 1      1 3 5
        // 2 3  ->  0 2 4
        // 4 5
        let (v, w, h) = orient(&p, true, false, 2);
        assert_eq!((w, h), (3, 2));
        assert_eq!(reds(&v), [1, 3, 5, 0, 2, 4]);
        // Upside down, its top is on the right; padded, it keeps to the middle rows.
        let (v, w, h) = orient(&p, true, true, 4);
        assert_eq!((w, h), (3, 4));
        assert_eq!(reds(&v), [0, 0, 0, 4, 2, 0, 5, 3, 1, 0, 0, 0]);
    }

    #[test]
    fn a_picture_turns_clockwise() {
        // 0 1 2      3 0      2 5
        // 3 4 5  ->  4 1  or  1 4
        //            5 2      0 3
        let p: Vec<u8> = (0..6).flat_map(|n| [n, 0, 0, 255]).collect();
        let turned = |degrees| {
            let (v, w, h) = turn(Cow::Borrowed(&p), 3, 2, degrees);
            (reds(&v), w, h)
        };
        assert_eq!(turned(90), (vec![3, 0, 4, 1, 5, 2], 2, 3));
        assert_eq!(turned(270), (vec![2, 5, 1, 4, 0, 3], 2, 3));
        assert_eq!(turned(0), (vec![0, 1, 2, 3, 4, 5], 3, 2));
    }

    #[test]
    fn raw_pixels_keep_five_six_and_five_bits() {
        let px = [0xFF, 0, 0, 255, 0, 0xFF, 0, 255, 0, 0, 0xFF, 255];
        assert_eq!(rgb565(&px, true), [0xF8, 0x00, 0x07, 0xE0, 0x00, 0x1F]);
        assert_eq!(rgb565(&px, false), [0x00, 0xF8, 0xE0, 0x07, 0x1F, 0x00]);
    }

    #[test]
    fn dimming_scales_colours_and_keeps_alpha() {
        let mut px = [200, 100, 1, 255, 255, 0, 50, 128];
        dim(&mut px, 50);
        assert_eq!(px, [100, 50, 1, 255, 128, 0, 25, 128]);
        let mut px = [200, 100, 1, 255];
        dim(&mut px, 100);
        assert_eq!(px, [200, 100, 1, 255]);
    }

    /// The sampling factors of each component in a baseline JPEG's frame header.
    fn sampling(j: &[u8]) -> Vec<u8> {
        let at = j.windows(2).position(|w| w == [0xFF, 0xC0]).expect("baseline frame header");
        let components = j[at + 9] as usize;
        (0..components).map(|i| j[at + 11 + 3 * i]).collect()
    }

    #[test]
    fn encodes_a_baseline_jpeg_with_the_colour_asked_for() {
        let rgba = vec![40u8; 1920 * 400 * 4];
        let full = jpeg(&rgba, 1920, 400, Chroma::Full, MAX_JPEG).unwrap();
        assert_eq!(&full[0..2], &[0xFF, 0xD8]);
        assert!(full.len() < MAX_JPEG);
        assert_eq!(sampling(&full), [0x11, 0x11, 0x11]);
        // Half: the brightness sampled twice as finely as the colour, each way.
        let half = jpeg(&rgba, 1920, 400, Chroma::Half, MAX_JPEG).unwrap();
        assert_eq!(sampling(&half), [0x22, 0x11, 0x11]);
        // A picture full of detail is made smaller where time is short, but is there however little there is.
        let noise: Vec<u8> = (0..320 * 240 * 4u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let of = |most| jpeg(&noise, 320, 240, Chroma::Half, most).unwrap().len();
        let (whole, less) = (of(MAX_JPEG), of(60_000));
        assert!(less <= 60_000 && less < whole, "{less} of {whole}");
        assert!(of(10) < less && of(10) > 10);
    }
}
