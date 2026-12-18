//! Turns a drawn picture into what the panel takes: oriented, padded and JPEG-encoded.

use crate::panel::MAX_JPEG;
use std::borrow::Cow;
use tiny_skia::Pixmap;

/// Rotates by 180° and pads to `height` rows (centred, black) as the settings ask.
/// Returns RGBA bytes with the width and height; the picture itself when nothing changes.
pub fn orient(p: &Pixmap, rotate_180: bool, height: u32) -> (Cow<'_, [u8]>, u32, u32) {
    let (w, h) = (p.width(), p.height());
    if !rotate_180 && height <= h {
        return (Cow::Borrowed(p.data()), w, h);
    }
    let out_h = height.max(h);
    let mut out = vec![0u8; (w * out_h * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let top = ((out_h - h) / 2) as usize;
    let row = (w * 4) as usize;
    let src = p.data();
    for y in 0..h as usize {
        let dst = &mut out[(top + y) * row..(top + y + 1) * row];
        dst.copy_from_slice(&src[y * row..(y + 1) * row]);
    }
    if rotate_180 {
        // Reversing the bytes reverses the pixel order and each pixel's channels;
        // the second pass puts the channels back.
        out.reverse();
        for px in out.chunks_exact_mut(4) {
            px.reverse();
        }
    }
    (Cow::Owned(out), w, out_h)
}

/// Full colour resolution (4:4:4) keeps small coloured text sharp. Quality steps
/// down only if the picture would exceed what the panel accepts.
pub fn jpeg(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    for q in [95, 90, 85, 75, 60] {
        let out = encode_moz(rgba, width, height, q)?;
        if out.len() < MAX_JPEG {
            return Some(out);
        }
    }
    None
}

/// libjpeg-turbo (through mozjpeg, set to its fastest baseline profile): SIMD on
/// ARM and x86, and the C sources build without extra tools.
fn encode_moz(rgba: &[u8], width: u32, height: u32, quality: u8) -> Option<Vec<u8>> {
    use mozjpeg::{ColorSpace, Compress};
    std::panic::catch_unwind(|| {
        let mut c = Compress::new(ColorSpace::JCS_EXT_RGBA);
        c.set_fastest_defaults();
        c.set_size(width as usize, height as usize);
        c.set_quality(quality as f32);
        c.set_chroma_sampling_pixel_sizes((1, 1), (1, 1));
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
        let (v, w, h) = orient(&p, true, 3);
        assert_eq!((w, h), (2, 3));
        // Row 1 holds the picture, reversed; rows 0 and 2 are black.
        assert_eq!(&v[8..16], &[2, 2, 2, 255, 1, 1, 1, 255]);
        assert_eq!(&v[0..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn encodes_a_baseline_jpeg() {
        let rgba = vec![40u8; 1920 * 400 * 4];
        let j = jpeg(&rgba, 1920, 400).unwrap();
        assert_eq!(&j[0..2], &[0xFF, 0xD8]);
        assert!(j.len() < MAX_JPEG);
    }
}
