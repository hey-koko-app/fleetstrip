//! Pictures. JPEG, PNG, WebP, GIF, BMP and TIFF are read by the `image` crate;
//! HEIC and AVIF by libheif, where it is installed.

use super::heif;
use crate::platform::animated::{After, Frames, Opened, Part, Rgba, delay, premultiplied};
use image::imageops::{FilterType, resize, thumbnail};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use tiny_skia::{IntSize, Pixmap};

/// A picture file, turned upright as its EXIF says and scaled so its longer
/// side is at most `max_side` pixels: premultiplied RGBA, its width and height.
pub fn decode_image(path: &Path, max_side: u32) -> Option<Rgba> {
    let side = max_side.clamp(16, 8192);
    if let Some((picture, orientation)) = read(path) {
        return Some(upright(picture, orientation, side));
    }
    // It comes upright.
    Some(upright(heif::read(path)?, Orientation::NoTransforms, side))
}

fn read(path: &Path) -> Option<(RgbaImage, Orientation)> {
    let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((DynamicImage::from_decoder(decoder).ok()?.into_rgba8(), orientation))
}

/// `picture`, its colours not yet premultiplied, made no larger than `side` and turned.
fn upright(mut picture: RgbaImage, orientation: Orientation, side: u32) -> Rgba {
    if picture.pixels().any(|p| p[3] < 255) {
        let (w, h) = picture.dimensions();
        picture = RgbaImage::from_raw(w, h, premultiplied(&picture, 4)).unwrap_or(picture);
    }
    let (w, h) = picture.dimensions();
    let k = side as f64 / w.max(h) as f64;
    if k < 1.0 {
        let of = |v: u32| ((v as f64 * k).round() as u32).max(1);
        if k < 0.5 {
            // Roughly first, which takes little time and memory also for a large photograph.
            picture = thumbnail(&picture, 2 * of(w), 2 * of(h));
        }
        picture = resize(&picture, of(w), of(h), FilterType::Triangle);
    }
    let mut picture = DynamicImage::ImageRgba8(picture);
    picture.apply_orientation(orientation);
    let (w, h) = (picture.width(), picture.height());
    (picture.into_rgba8().into_raw(), w, h)
}

/// A GIF, read from its first frame to its last.
struct Gif {
    path: PathBuf,
    decoder: gif::Decoder<BufReader<File>>,
}

fn gif_decoder(path: &Path, skip: bool) -> Option<gif::Decoder<BufReader<File>>> {
    let mut how = gif::DecodeOptions::new();
    how.set_color_output(gif::ColorOutput::RGBA);
    how.skip_frame_decoding(skip);
    how.read_info(BufReader::new(File::open(path).ok()?)).ok()
}

/// The frames of the GIF at `path`.
pub fn open_gif(path: &Path) -> Option<Opened> {
    let mut all = gif_decoder(path, true)?;
    let mut count = 0;
    // One cut short has those before the cut.
    while let Ok(Some(_)) = all.next_frame_info() {
        count += 1;
    }
    let decoder = gif_decoder(path, false)?;
    let size = (decoder.width() as u32, decoder.height() as u32);
    Some((Box::new(Gif { path: path.to_path_buf(), decoder }), count, size))
}

impl Frames for Gif {
    fn rewind(&mut self) -> Option<()> {
        self.decoder = gif_decoder(&self.path, false)?;
        Some(())
    }

    fn read(&mut self, _i: usize) -> Option<Part> {
        let f = self.decoder.read_next_frame().ok()??;
        Some(Part {
            picture: Pixmap::from_vec(premultiplied(&f.buffer, 4), IntSize::from_wh(f.width as u32, f.height as u32)?)?,
            at: (f.left as i32, f.top as i32),
            over: true,
            after: match f.dispose {
                gif::DisposalMethod::Background => After::Clear,
                gif::DisposalMethod::Previous => After::Undo,
                _ => After::Stay,
            },
            // In hundredths of a second.
            seconds: delay(f.delay as f64 / 100.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_picture_is_premultiplied_and_shrunk() {
        let half = RgbaImage::from_pixel(400, 100, image::Rgba([255, 100, 0, 128]));
        let (data, w, h) = upright(half, Orientation::Rotate90, 100);
        assert_eq!((w, h), (25, 100));
        assert!(data.chunks_exact(4).all(|p| p == [128, 50, 0, 128]), "{:?}", &data[..4]);
    }
}
