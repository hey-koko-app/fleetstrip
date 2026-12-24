//! Animated pictures on Linux and Windows: GIF, PNG and WebP. Their frames are
//! parts of the picture, drawn here one over the other. PNG and WebP are read
//! by decoders of our own; the parts of a GIF come from the system's side.

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

#[cfg(target_os = "linux")]
use super::linux::open_gif;
#[cfg(windows)]
use super::windows::open_gif;

/// A frame: premultiplied RGBA, its width and its height.
pub type Rgba = (Vec<u8>, u32, u32);

/// What a frame leaves behind, for the next one to go on.
#[derive(Clone, Copy, PartialEq)]
pub enum After {
    Stay,
    Clear,
    /// Back to what was there before it.
    Undo,
}

/// A frame as a file has it: a part of the picture, where it goes, whether
/// what is clear in it shows what was there before, and how long it shows.
pub struct Part {
    pub picture: Pixmap,
    pub at: (i32, i32),
    pub over: bool,
    pub after: After,
    pub seconds: f64,
}

/// The frames of a file, one after the other.
pub trait Frames {
    /// Goes back to the first frame.
    fn rewind(&mut self) -> Option<()>;

    /// Frame `i`, which is the one after the last read.
    fn read(&mut self, i: usize) -> Option<Part>;
}

/// A file's frames, how many there are, and the size of the picture.
pub type Opened = (Box<dyn Frames>, usize, (u32, u32));

/// How long a frame shows; as browsers do, a tenth of a second when its file says less than two hundredths.
pub fn delay(said: f64) -> f64 {
    if said < 0.02 { 0.1 } else { said }
}

/// Pixels of `each` bytes, grey or in colour, with or without how opaque they are, as premultiplied RGBA.
pub fn premultiplied(pixels: &[u8], each: usize) -> Vec<u8> {
    let rgba = |p: &[u8]| {
        let (c, a) = match *p {
            [v] => ([v; 3], 255),
            [v, a] => ([v; 3], a),
            [r, g, b] => ([r, g, b], 255),
            [r, g, b, a, ..] => ([r, g, b], a),
            [] => ([0; 3], 0),
        };
        let by = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
        [by(c[0]), by(c[1]), by(c[2]), a]
    };
    pixels.chunks_exact(each).flat_map(rgba).collect()
}

fn open_png(path: &Path) -> Option<png::Reader<BufReader<File>>> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() && reader.info().frame_control.is_none() {
        // A picture first that is not one of the frames, for those who show only one.
        let mut passed = vec![0; reader.output_buffer_size()?];
        reader.next_frame(&mut passed).ok()?;
    }
    Some(reader)
}

struct Png {
    path: PathBuf,
    reader: png::Reader<BufReader<File>>,
}

impl Frames for Png {
    fn rewind(&mut self) -> Option<()> {
        self.reader = open_png(&self.path)?;
        Some(())
    }

    fn read(&mut self, _i: usize) -> Option<Part> {
        let mut data = vec![0; self.reader.output_buffer_size()?];
        let info = self.reader.next_frame(&mut data).ok()?;
        let c = *self.reader.info().frame_control.as_ref()?;
        let data = premultiplied(&data[..info.buffer_size()], info.color_type.samples());
        let after = match c.dispose_op {
            png::DisposeOp::None => After::Stay,
            png::DisposeOp::Background => After::Clear,
            png::DisposeOp::Previous => After::Undo,
        };
        Some(Part {
            picture: Pixmap::from_vec(data, IntSize::from_wh(info.width, info.height)?)?,
            at: (c.x_offset as i32, c.y_offset as i32),
            over: c.blend_op == png::BlendOp::Over,
            after,
            // Without a second number, the first is in hundredths.
            seconds: delay(c.delay_num as f64 / if c.delay_den == 0 { 100.0 } else { c.delay_den as f64 }),
        })
    }
}

/// Its frames come put together already.
struct WebP(image_webp::WebPDecoder<BufReader<File>>);

impl Frames for WebP {
    fn rewind(&mut self) -> Option<()> {
        self.0.reset_animation();
        Some(())
    }

    fn read(&mut self, _i: usize) -> Option<Part> {
        let mut data = vec![0; self.0.output_buffer_size()?];
        let ms = self.0.read_frame(&mut data).ok()?;
        let (w, h) = self.0.dimensions();
        let picture = Pixmap::from_vec(premultiplied(&data, if self.0.has_alpha() { 4 } else { 3 }), IntSize::from_wh(w, h)?)?;
        Some(Part { picture, at: (0, 0), over: false, after: After::Stay, seconds: delay(ms as f64 / 1000.0) })
    }
}

/// The frames of the file at `path`. None for a picture of one frame, or one of another kind.
fn open(path: &Path) -> Option<Opened> {
    let mut start = [0u8; 12];
    File::open(path).ok()?.read_exact(&mut start).ok()?;
    let opened: Opened = match &start {
        [b'G', b'I', b'F', ..] => open_gif(path)?,
        [0x89, b'P', b'N', b'G', ..] => {
            let reader = open_png(path)?;
            let count = reader.info().animation_control.as_ref()?.num_frames as usize;
            let size = reader.info().size();
            (Box::new(Png { path: path.to_path_buf(), reader }), count, size)
        }
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => {
            let decoder = image_webp::WebPDecoder::new(BufReader::new(File::open(path).ok()?)).ok()?;
            if !decoder.is_animated() {
                return None;
            }
            let (count, size) = (decoder.num_frames() as usize, decoder.dimensions());
            (Box::new(WebP(decoder)), count, size)
        }
        _ => return None,
    };
    (opened.1 > 1).then_some(opened)
}

/// The picture as far as it was put together.
struct Drawn {
    frames: Box<dyn Frames>,
    whole: Pixmap,
    /// How many frames are in it.
    count: usize,
    /// What the last one covered, what is to happen to that, and what was there before.
    last: Option<((i32, i32, u32, u32), After, Pixmap)>,
}

/// An animated GIF, PNG or WebP. Its frames are parts drawn one over the other.
pub struct Animation {
    count: usize,
    side: u32,
    drawn: RefCell<Drawn>,
}

impl Animation {
    /// None for a picture of one frame, or one of another kind.
    pub fn open(path: &Path, side: u32) -> Option<Animation> {
        let (frames, count, (w, h)) = open(path)?;
        Some(Animation { count, side, drawn: RefCell::new(Drawn { frames, whole: Pixmap::new(w, h)?, count: 0, last: None }) })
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
        if drawn.count > i {
            // Round again, from the first.
            drawn.frames.rewind()?;
            drawn.whole.fill(tiny_skia::Color::TRANSPARENT);
            (drawn.count, drawn.last) = (0, None);
        }
        let mut seconds = 0.0;
        while drawn.count <= i {
            seconds = drawn.draw_next()?;
        }
        Some((shrunk(&drawn.whole, self.side)?, seconds))
    }
}

impl Drawn {
    /// Draws one more frame, and tells how long it shows.
    fn draw_next(&mut self) -> Option<f64> {
        if let Some(((x, y, w, h), after, before)) = self.last.take() {
            match after {
                After::Stay => {}
                After::Clear => put(&mut self.whole, &Pixmap::new(w, h)?, x, y, true),
                After::Undo => self.whole = before,
            }
        }
        let part = self.frames.read(self.count)?;
        let before = if part.after == After::Undo { self.whole.clone() } else { Pixmap::new(1, 1)? };
        let ((x, y), (w, h)) = (part.at, (part.picture.width(), part.picture.height()));
        put(&mut self.whole, &part.picture, x, y, !part.over);
        self.last = Some(((x, y, w, h), part.after, before));
        self.count += 1;
        Some(part.seconds)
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
    use crate::platform::decode_image;

    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    const YELLOW: [u8; 3] = [255, 255, 0];

    /// A file of the test's own, gone after it.
    struct TestFile(PathBuf);

    impl TestFile {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!("fleetstrip-{}-{name}", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// Whether the four quarters of a picture, from the top left on, have about these colours.
    fn quarters((data, w, h): &Rgba, wanted: [[u8; 3]; 4]) -> bool {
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
            let f = TestFile::new(&format!("{n}.jpg"), &jpeg(n));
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
        let f = TestFile::new("not.jpg", b"no picture at all");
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
        let f = TestFile::new(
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

    /// The colours along the top row of a frame of small numbers: r, g, b, - for clear.
    fn row(a: &Animation, i: usize) -> String {
        let ((data, w, _), _) = a.frame(i).unwrap();
        let colour = |p: &[u8]| match p {
            [255, 0, 0, 255] => 'r',
            [0, 255, 0, 255] => 'g',
            [0, 0, 255, 255] => 'b',
            [_, _, _, 0] => '-',
            _ => '?',
        };
        data.chunks_exact(4).take(w as usize).map(colour).collect()
    }

    #[test]
    fn an_animated_png_is_put_together_from_its_parts() {
        let (r, g, b, clear) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0]);
        let mut file = Vec::new();
        {
            let mut e = png::Encoder::new(&mut file, 4, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_animated(4, 0).unwrap();
            e.set_frame_delay(1, 5).unwrap();
            let mut w = e.write_header().unwrap();
            w.write_image_data(&[r; 4].concat()).unwrap();
            // Two in the middle, one clear, which go again after.
            w.set_frame_dimension(2, 1).unwrap();
            w.set_frame_position(1, 0).unwrap();
            w.set_blend_op(png::BlendOp::Over).unwrap();
            w.set_dispose_op(png::DisposeOp::Previous).unwrap();
            w.write_image_data(&[g, clear].concat()).unwrap();
            // The same, but the clear one clears.
            w.set_blend_op(png::BlendOp::Source).unwrap();
            w.set_dispose_op(png::DisposeOp::Background).unwrap();
            w.write_image_data(&[b, clear].concat()).unwrap();
            w.reset_frame_position().unwrap();
            w.set_frame_dimension(1, 1).unwrap();
            w.set_dispose_op(png::DisposeOp::None).unwrap();
            w.write_image_data(&g).unwrap();
            w.finish().unwrap();
        }
        let f = TestFile::new("moving.png", &file);
        let a = Animation::open(&f.0, 100).unwrap();
        assert_eq!((a.len(), a.frame(0).unwrap().1), (4, 0.2));
        assert_eq!([0, 1, 2, 3].map(|i| row(&a, i)), ["rrrr", "rgrr", "rb-r", "g--r"]);
        assert_eq!(row(&a, 1), "rgrr");
        // One that stands still is none.
        let still = Pixmap::new(4, 1).unwrap().encode_png().unwrap();
        assert!(Animation::open(&TestFile::new("still.png", &still).0, 100).is_none());
    }

    /// Three frames of 4 x 1, without loss: red, then the second green, then only the first, in blue.
    #[rustfmt::skip]
    const MOVING_WEBP: &[u8] = &[
        0x52, 0x49, 0x46, 0x46, 0xB6, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x58, 0x0A, 0x00, 0x00, 0x00, 0x12, 0x00, 0x00, 0x00,
        0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x41, 0x4E, 0x49, 0x4D, 0x06, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x41, 0x4E, 0x4D, 0x46,
        0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC8, 0x00, 0x00, 0x02, 0x56, 0x50, 0x38, 0x4C,
        0x0F, 0x00, 0x00, 0x00, 0x2F, 0x03, 0x00, 0x00, 0x00, 0x07, 0x10, 0xFD, 0x8F, 0xFE, 0x07, 0x22, 0xA2, 0xFF, 0x01, 0x00, 0x41, 0x4E, 0x4D, 0x46,
        0x2A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC8, 0x00, 0x00, 0x00, 0x56, 0x50, 0x38, 0x4C,
        0x11, 0x00, 0x00, 0x00, 0x2F, 0x01, 0x00, 0x00, 0x10, 0x0F, 0x30, 0xFF, 0x11, 0xF3, 0x1F, 0x8C, 0x0A, 0x44, 0xF4, 0x3F, 0x00, 0x00, 0x41, 0x4E,
        0x4D, 0x46, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x32, 0x00, 0x00, 0x02, 0x56, 0x50,
        0x38, 0x4C, 0x10, 0x00, 0x00, 0x00, 0x2F, 0x03, 0x00, 0x00, 0x10, 0x0F, 0x10, 0x31, 0xFF, 0xF3, 0x1F, 0x8C, 0x8C, 0xE8, 0x7F, 0x00,
    ];

    #[test]
    fn an_animated_webp_moves() {
        let f = TestFile::new("moving.webp", MOVING_WEBP);
        let a = Animation::open(&f.0, 100).unwrap();
        assert_eq!((a.len(), a.frame(0).unwrap().1, a.frame(2).unwrap().1), (3, 0.2, 0.05));
        assert_eq!([0, 1, 2, 0].map(|i| row(&a, i)), ["rrrr", "rgrr", "b---", "rrrr"]);
    }
}
