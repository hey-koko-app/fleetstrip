//! Pictures, read by Windows' own imaging component (WIC): JPEG, PNG, GIF,
//! BMP, TIFF, and HEIC, WebP and AVIF where their extensions from the Store
//! are installed. Animated GIFs are read frame by frame.

use super::wide;
use std::cell::RefCell;
use std::path::Path;
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatGif, GUID_ContainerFormatJpeg, GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppPRGBA, IWICBitmapDecoder, IWICBitmapSource, IWICImagingFactory,
    IWICMetadataQueryReader, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::{VT_UI1, VT_UI2, VT_UI4};
use windows::core::PCWSTR;

/// A frame: premultiplied RGBA, its width and its height.
pub type Rgba = (Vec<u8>, u32, u32);

/// COM on this thread, for as long as this lives. Kept after what uses it, to go last.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: undone as often as it is done. On a thread that has it in another form, that serves as well.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: as above.
            unsafe { CoUninitialize() };
        }
    }
}

fn factory() -> Option<IWICImagingFactory> {
    // SAFETY: the class and the interface belong together.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()
}

fn decoder(factory: &IWICImagingFactory, path: &Path) -> Option<IWICBitmapDecoder> {
    // SAFETY: a valid path, which outlives the call.
    unsafe { factory.CreateDecoderFromFilename(PCWSTR(wide(path).as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) }.ok()
}

/// A number in a picture's metadata.
fn number(reader: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    let mut value = PROPVARIANT::default();
    // SAFETY: a valid name and a place for a value, whose kind says which part of it was written.
    unsafe {
        reader.GetMetadataByName(PCWSTR(wide(name).as_ptr()), &mut value).ok()?;
        let v = &value.Anonymous.Anonymous;
        match v.vt {
            VT_UI1 => Some(v.Anonymous.bVal as u32),
            VT_UI2 => Some(v.Anonymous.uiVal as u32),
            VT_UI4 => Some(v.Anonymous.ulVal),
            _ => None,
        }
    }
}

/// The pixels of `source`, scaled so that its longer side is at most `side`.
fn pixels(factory: &IWICImagingFactory, source: &IWICBitmapSource, side: u32) -> Option<Rgba> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: valid objects throughout, and a buffer as large as said.
    unsafe {
        source.GetSize(&mut w, &mut h).ok()?;
        let k = (side as f64 / w.max(h).max(1) as f64).min(1.0);
        let mut source = source.clone();
        if k < 1.0 {
            (w, h) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant).ok()?;
            source = scaler.into();
        }
        let converter = factory.CreateFormatConverter().ok()?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut out = vec![0; w as usize * h as usize * 4];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut out).ok()?;
        Some((out, w, h))
    }
}

/// A picture stored the way EXIF's `orientation` says (1 to 8), turned and mirrored upright.
fn upright((data, w, h): Rgba, orientation: u32) -> Rgba {
    if !(2..=8).contains(&orientation) || data.len() != w as usize * h as usize * 4 {
        return (data, w, h);
    }
    let (sw, sh) = (w as usize, h as usize);
    let (dw, dh) = if orientation >= 5 { (sh, sw) } else { (sw, sh) };
    let mut out = vec![0; data.len()];
    for (i, pixel) in data.chunks_exact(4).enumerate() {
        let (x, y) = (i % sw, i / sw);
        let (x, y) = match orientation {
            2 => (sw - 1 - x, y),
            3 => (sw - 1 - x, sh - 1 - y),
            4 => (x, sh - 1 - y),
            5 => (y, x),
            6 => (sh - 1 - y, x),
            7 => (sh - 1 - y, sw - 1 - x),
            _ => (y, sw - 1 - x),
        };
        let at = (y * dw + x) * 4;
        out[at..at + 4].copy_from_slice(pixel);
    }
    (out, dw as u32, dh as u32)
}

/// A picture file, turned upright as its EXIF says and scaled so its longer
/// side is at most `max_side` pixels: premultiplied RGBA, its width and height.
pub fn decode_image(path: &Path, max_side: u32) -> Option<Rgba> {
    let _com = Com::new();
    let factory = factory()?;
    let decoder = decoder(&factory, path)?;
    // SAFETY: valid objects.
    let (frame, kind) = unsafe { (decoder.GetFrame(0).ok()?, decoder.GetContainerFormat().ok()?) };
    // HEIC pictures are turned already as they are read.
    let place = match kind {
        k if k == GUID_ContainerFormatJpeg => Some("/app1/ifd/{ushort=274}"),
        k if k == GUID_ContainerFormatTiff => Some("/ifd/{ushort=274}"),
        _ => None,
    };
    // SAFETY: as above.
    let orientation = place.and_then(|name| number(&unsafe { frame.GetMetadataQueryReader() }.ok()?, name)).unwrap_or(1);
    Some(upright(pixels(&factory, &frame.into(), max_side.clamp(16, 8192))?, orientation))
}

/// What a frame of a GIF leaves behind, for the next one to go on.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Stay,
    Clear,
    /// Back to what was there before it.
    Undo,
}

/// The picture as far as it was put together.
struct Drawn {
    whole: Pixmap,
    /// How many frames are in it.
    frames: usize,
    /// What the last one covered, what is to happen to that, and what was there before.
    last: Option<((i32, i32, u32, u32), After, Pixmap)>,
}

/// An animated GIF. Its frames are parts drawn one over the other.
pub struct Animation {
    decoder: IWICBitmapDecoder,
    factory: IWICImagingFactory,
    count: usize,
    side: u32,
    drawn: RefCell<Drawn>,
    _com: Com,
}

impl Animation {
    /// None for a picture of one frame, or one that is not a GIF.
    pub fn open(path: &Path, side: u32) -> Option<Animation> {
        let com = Com::new();
        let factory = factory()?;
        let decoder = decoder(&factory, path)?;
        // SAFETY: valid objects.
        unsafe {
            let count = decoder.GetFrameCount().ok()? as usize;
            if count < 2 || decoder.GetContainerFormat().ok()? != GUID_ContainerFormatGif {
                return None;
            }
            let reader = decoder.GetMetadataQueryReader().ok()?;
            let whole = Pixmap::new(number(&reader, "/logscrdesc/Width")?, number(&reader, "/logscrdesc/Height")?)?;
            Some(Animation { decoder, factory, count, side, drawn: RefCell::new(Drawn { whole, frames: 0, last: None }), _com: com })
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Frame `i`, as `decode_image` gives a picture, and how long it shows in seconds.
    pub fn frame(&self, i: usize) -> Option<(Rgba, f64)> {
        let mut drawn = self.drawn.borrow_mut();
        if drawn.frames > i {
            // Round again, from the first.
            drawn.whole.fill(tiny_skia::Color::TRANSPARENT);
            (drawn.frames, drawn.last) = (0, None);
        }
        let mut delay = 0.0;
        while drawn.frames <= i {
            delay = self.draw_next(&mut drawn)?;
        }
        Some((shrunk(&drawn.whole, self.side)?, delay))
    }

    /// Draws one more frame, and tells how long it shows.
    fn draw_next(&self, drawn: &mut Drawn) -> Option<f64> {
        if let Some(((x, y, w, h), after, before)) = drawn.last.take() {
            match after {
                After::Stay => {}
                After::Clear => put(&mut drawn.whole, &Pixmap::new(w, h)?, x, y, true),
                After::Undo => drawn.whole = before,
            }
        }
        // SAFETY: valid objects.
        let frame = unsafe { self.decoder.GetFrame(drawn.frames as u32) }.ok()?;
        let reader = unsafe { frame.GetMetadataQueryReader() }.ok()?;
        let of = |name: &str| number(&reader, name).unwrap_or(0);
        let (x, y) = (of("/imgdesc/Left") as i32, of("/imgdesc/Top") as i32);
        let after = match of("/grctlext/Disposal") {
            2 => After::Clear,
            3 => After::Undo,
            _ => After::Stay,
        };
        let (data, w, h) = pixels(&self.factory, &frame.into(), u32::MAX)?;
        let part = Pixmap::from_vec(data, IntSize::from_wh(w, h)?)?;
        let before = if after == After::Undo { drawn.whole.clone() } else { Pixmap::new(1, 1)? };
        put(&mut drawn.whole, &part, x, y, false);
        drawn.last = Some(((x, y, w, h), after, before));
        drawn.frames += 1;
        // In hundredths of a second; as browsers do, a tenth of a second when it says less than two.
        let delay = of("/grctlext/Delay");
        Some(if delay < 2 { 0.1 } else { delay as f64 / 100.0 })
    }
}

/// Puts `part` onto `whole` at (x, y): all of it, or only where it is not clear.
fn put(whole: &mut Pixmap, part: &Pixmap, x: i32, y: i32, all: bool) {
    let blend_mode = if all { tiny_skia::BlendMode::Source } else { tiny_skia::BlendMode::SourceOver };
    whole.draw_pixmap(x, y, part.as_ref(), &PixmapPaint { blend_mode, ..Default::default() }, Transform::identity(), None);
}

/// A picture scaled so that its longer side is at most `side`.
fn shrunk(p: &Pixmap, side: u32) -> Option<Rgba> {
    let k = side as f32 / p.width().max(p.height()) as f32;
    if k >= 1.0 {
        return Some((p.data().to_vec(), p.width(), p.height()));
    }
    let (w, h) = (((p.width() as f32 * k).round() as u32).max(1), ((p.height() as f32 * k).round() as u32).max(1));
    let mut out = Pixmap::new(w, h)?;
    out.draw_pixmap(0, 0, p.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(k, k), None);
    Some((out.take(), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const YELLOW: [u8; 3] = [255, 255, 0];

    /// A file of the test's own, gone after it.
    struct File(PathBuf);

    impl File {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("fleetstrip-{}-{name}", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// Whether the four quarters of a picture, from the top left on, have about these colours.
    pub(super) fn quarters((data, w, h): &Rgba, wanted: [[u8; 3]; 4]) -> bool {
        let at = |x: u32, y: u32| &data[((y * w + x) * 4) as usize..][..4];
        let places = [(w / 4, h / 4), (w * 3 / 4, h / 4), (w / 4, h * 3 / 4), (w * 3 / 4, h * 3 / 4)];
        places.iter().zip(wanted).all(|(&(x, y), c)| {
            let p = at(x, y);
            p[3] == 255 && p.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 40)
        })
    }

    /// A JPEG file of 80 x 60 with a colour in each quarter, said to be stored as `orientation` tells.
    fn jpeg(orientation: u8) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..60 {
            for x in 0..80 {
                pixels.extend([[RED, GREEN], [BLUE, YELLOW]][usize::from(y >= 30)][usize::from(x >= 40)]);
            }
        }
        let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
        c.set_size(80, 60);
        c.set_quality(95.0);
        let mut c = c.start_compress(Vec::new()).unwrap();
        c.write_scanlines(&pixels).unwrap();
        let plain = c.finish().unwrap();
        let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let long = (exif.len() + 2) as u16;
        [&plain[..2], &[0xFF, 0xE1], &long.to_be_bytes(), &exif, &plain[2..]].concat()
    }

    #[test]
    fn photographs_are_read_upright_and_no_larger_than_asked() {
        let upright = |n: u8, side: u32| {
            let f = File::new(&format!("{n}.jpg"), &jpeg(n));
            decode_image(&f.0, side).unwrap()
        };
        let p = upright(1, 1000);
        assert_eq!((p.1, p.2), (80, 60));
        assert!(quarters(&p, [RED, GREEN, BLUE, YELLOW]));
        // To be turned a quarter clockwise, as a phone held upright stores it: the left side comes on top.
        let p = upright(6, 40);
        assert_eq!((p.1, p.2), (30, 40));
        assert!(quarters(&p, [BLUE, RED, YELLOW, GREEN]));
        assert!(quarters(&upright(3, 1000), [YELLOW, BLUE, GREEN, RED]));
        assert!(quarters(&upright(8, 1000), [GREEN, YELLOW, RED, BLUE]));
        assert!(quarters(&upright(2, 1000), [GREEN, RED, YELLOW, BLUE]));
        let f = File::new("not.jpg", b"no picture at all");
        assert!(decode_image(&f.0, 100).is_none() && Animation::open(&f.0, 100).is_none());
    }

    /// A GIF of 4 x 2 in red, green, blue and clear, whose frames are given by
    /// place, size, what is left of them after, and colours.
    fn gif(frames: &[([u8; 4], u8, &[u8])]) -> Vec<u8> {
        let mut g = b"GIF89a\x04\0\x02\0\x91\0\0".to_vec();
        g.extend([255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
        for ([x, y, w, h], after, colours) in frames {
            g.extend([0x21, 0xF9, 4, after << 2 | 1, 5, 0, 3, 0]);
            g.extend([0x2C, *x, 0, *y, 0, *w, 0, *h, 0, 0]);
            // Codes of three bits, the table emptied before each colour so that they stay so.
            let (mut bits, mut n, mut data) = (0u32, 0, Vec::new());
            for code in colours.iter().flat_map(|c| [4, *c]).chain([5]) {
                bits |= (code as u32) << n;
                n += 3;
                while n >= 8 {
                    data.push(bits as u8);
                    (bits, n) = (bits >> 8, n - 8);
                }
            }
            data.push(bits as u8);
            g.push(2);
            g.push(data.len() as u8);
            g.extend(data);
            g.push(0);
        }
        g.push(0x3B);
        g
    }

    #[test]
    fn a_gif_is_put_together_from_its_parts() {
        let (r, g, b, clear) = (0u8, 1u8, 2u8, 3u8);
        let f = File::new(
            "moving.gif",
            &gif(&[
                ([0, 0, 4, 2], 1, &[r; 8]),
                // Two columns in the middle, one clear, which go again after.
                ([1, 0, 2, 2], 3, &[g, clear, g, clear]),
                ([3, 0, 1, 2], 2, &[b, b]),
                ([0, 0, 1, 1], 1, &[g]),
            ]),
        );
        let a = Animation::open(&f.0, 100).unwrap();
        let row = |i: usize, y: usize| {
            let ((data, w, _), delay) = a.frame(i).unwrap();
            assert_eq!((w, delay), (4, 0.05));
            let colour = |p: &[u8]| match p {
                [255, 0, 0, 255] => 'r',
                [0, 255, 0, 255] => 'g',
                [0, 0, 255, 255] => 'b',
                [_, _, _, 0] => '-',
                _ => '?',
            };
            data.chunks_exact(4).skip(y * 4).take(4).map(colour).collect::<String>()
        };
        assert_eq!(a.len(), 4);
        assert_eq!([row(0, 0), row(1, 0), row(2, 0), row(3, 0), row(3, 1)], ["rrrr", "rgrr", "rrrb", "grr-", "rrr-"]);
        // Round again.
        assert_eq!((row(0, 0), row(1, 1)), ("rrrr".into(), "rgrr".into()));
    }
}
