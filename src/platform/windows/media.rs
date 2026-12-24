//! Pictures, read by Windows' own imaging component (WIC): JPEG, PNG, GIF,
//! BMP, TIFF, and HEIC, WebP and AVIF where their extensions from the Store
//! are installed. Animated GIFs are read frame by frame, and animated PNG and
//! WebP pictures, which it does not know as such, by decoders of our own. Videos by its Media
//! Foundation, which decodes them and scales each frame to about the size it is
//! drawn at.

use super::wide;
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};
use windows::Win32::Foundation::{GENERIC_READ, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Multithread};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppPRGBA, IWICBitmapDecoder, IWICBitmapSource, IWICImagingFactory,
    IWICMetadataQueryReader, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Media::MediaFoundation::{
    IMFDXGIDeviceManager, IMFMediaType, IMFSample, IMFSourceReader, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_VIDEO_ROTATION,
    MF_MT_MINIMUM_DISPLAY_APERTURE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_LITE, MFShutdown, MFStartup, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::{VT_UI1, VT_UI2, VT_UI4};
use windows::core::{GUID, Interface, PCWSTR};

/// A frame: premultiplied RGBA, its width and its height.
pub type Rgba = (Vec<u8>, u32, u32);

/// COM on this thread, for as long as this lives. Kept after what uses it, to go last.
pub(super) struct Com(bool);

impl Com {
    pub(super) fn new() -> Self {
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

/// What a frame leaves behind, for the next one to go on.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Stay,
    Clear,
    /// Back to what was there before it.
    Undo,
}

/// A frame as a file has it: a part of the picture, where it goes, whether
/// what is clear in it shows what was there before, and how long it shows.
struct Part {
    picture: Pixmap,
    at: (i32, i32),
    over: bool,
    after: After,
    seconds: f64,
}

/// A file with several frames. WIC reads those of GIFs only.
enum Frames {
    Gif(IWICBitmapDecoder, IWICImagingFactory),
    Png(PathBuf, png::Reader<BufReader<File>>),
    WebP(image_webp::WebPDecoder<BufReader<File>>),
}

/// How long a frame shows; as browsers do, a tenth of a second when its file says less than two hundredths.
fn delay(said: f64) -> f64 {
    if said < 0.02 { 0.1 } else { said }
}

/// Pixels of `each` bytes, grey or in colour, with or without how opaque they are, as premultiplied RGBA.
fn premultiplied(pixels: &[u8], each: usize) -> Vec<u8> {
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

impl Frames {
    /// The file's frames, how many there are, and the size of the picture. None for one of one frame.
    fn open(path: &Path) -> Option<(Self, usize, (u32, u32))> {
        let mut start = [0u8; 12];
        File::open(path).ok()?.read_exact(&mut start).ok()?;
        let (frames, count, size) = match &start {
            [b'G', b'I', b'F', ..] => {
                let factory = factory()?;
                let decoder = decoder(&factory, path)?;
                // SAFETY: valid objects.
                let (count, reader) = unsafe { (decoder.GetFrameCount().ok()? as usize, decoder.GetMetadataQueryReader().ok()?) };
                let size = (number(&reader, "/logscrdesc/Width")?, number(&reader, "/logscrdesc/Height")?);
                (Self::Gif(decoder, factory), count, size)
            }
            [0x89, b'P', b'N', b'G', ..] => {
                let reader = open_png(path)?;
                let count = reader.info().animation_control.as_ref()?.num_frames as usize;
                let size = reader.info().size();
                (Self::Png(path.to_path_buf(), reader), count, size)
            }
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => {
                let decoder = image_webp::WebPDecoder::new(BufReader::new(File::open(path).ok()?)).ok()?;
                if !decoder.is_animated() {
                    return None;
                }
                let (count, size) = (decoder.num_frames() as usize, decoder.dimensions());
                (Self::WebP(decoder), count, size)
            }
            _ => return None,
        };
        (count > 1).then_some((frames, count, size))
    }

    /// Goes back to the first frame.
    fn rewind(&mut self) -> Option<()> {
        match self {
            Self::Gif(..) => {}
            Self::Png(path, reader) => *reader = open_png(path)?,
            Self::WebP(decoder) => decoder.reset_animation(),
        }
        Some(())
    }

    /// Frame `i`, which is the one after the last read.
    fn read(&mut self, i: usize) -> Option<Part> {
        match self {
            Self::Gif(decoder, factory) => {
                // SAFETY: valid objects.
                let (frame, reader) = unsafe {
                    let frame = decoder.GetFrame(i as u32).ok()?;
                    let reader = frame.GetMetadataQueryReader().ok()?;
                    (frame, reader)
                };
                let of = |name: &str| number(&reader, name).unwrap_or(0);
                let after = match of("/grctlext/Disposal") {
                    2 => After::Clear,
                    3 => After::Undo,
                    _ => After::Stay,
                };
                let (data, w, h) = pixels(factory, &frame.into(), u32::MAX)?;
                Some(Part {
                    picture: Pixmap::from_vec(data, IntSize::from_wh(w, h)?)?,
                    at: (of("/imgdesc/Left") as i32, of("/imgdesc/Top") as i32),
                    over: true,
                    after,
                    // In hundredths of a second.
                    seconds: delay(of("/grctlext/Delay") as f64 / 100.0),
                })
            }
            Self::Png(_, reader) => {
                let mut data = vec![0; reader.output_buffer_size()?];
                let info = reader.next_frame(&mut data).ok()?;
                let c = *reader.info().frame_control.as_ref()?;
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
            // Put together already.
            Self::WebP(decoder) => {
                let mut data = vec![0; decoder.output_buffer_size()?];
                let ms = decoder.read_frame(&mut data).ok()?;
                let (w, h) = decoder.dimensions();
                let picture = Pixmap::from_vec(premultiplied(&data, if decoder.has_alpha() { 4 } else { 3 }), IntSize::from_wh(w, h)?)?;
                Some(Part { picture, at: (0, 0), over: false, after: After::Stay, seconds: delay(ms as f64 / 1000.0) })
            }
        }
    }
}

/// The picture as far as it was put together.
struct Drawn {
    frames: Frames,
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
    _com: Com,
}

impl Animation {
    /// None for a picture of one frame, or one of another kind.
    pub fn open(path: &Path, side: u32) -> Option<Animation> {
        let com = Com::new();
        let (frames, count, (w, h)) = Frames::open(path)?;
        Some(Animation { count, side, drawn: RefCell::new(Drawn { frames, whole: Pixmap::new(w, h)?, count: 0, last: None }), _com: com })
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

/// Media Foundation, for as long as this lives. Kept after what uses it.
struct Foundation(bool);

impl Foundation {
    fn new() -> Self {
        // SAFETY: undone as often as it is done.
        Self(unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.is_ok())
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: as above.
            let _ = unsafe { MFShutdown() };
        }
    }
}

/// Units of 100 ns, which videos count time in, in a second.
const TICKS: f64 = 1e7;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Videos with more pixels than this are decoded by the GPU. Any other the CPU
/// decodes easily, and the GPU's memory is left to those who need it.
const LARGE: u32 = 1920 * 1200;

/// A video file's frames, in order.
pub struct Video {
    reader: IMFSourceReader,
    /// A frame's size as it comes.
    size: (u32, u32),
    _foundation: Foundation,
    _com: Com,
}

/// Two numbers a media type has in one.
fn pair(of: &IMFMediaType, key: &GUID) -> Option<(u32, u32)> {
    // SAFETY: a valid key.
    unsafe { of.GetUINT64(key) }.ok().map(|v| ((v >> 32) as u32, v as u32))
}

/// The size of a video's picture, less what its frames have beside it: 1080
/// lines are often stored in 1088.
fn picture_size(of: &IMFMediaType) -> Option<(u32, u32)> {
    let whole = pair(of, &MF_MT_FRAME_SIZE).filter(|s| s.0 > 0 && s.1 > 0)?;
    // An MFVideoArea: where the picture starts, in 8 bytes, its width and its height.
    let mut area = [0u8; 16];
    // SAFETY: as much room as said.
    let known = unsafe { of.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) }.is_ok();
    let number = |at: usize| u32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]);
    Some((number(8), number(12))).filter(|(w, h)| known && (1..=whole.0).contains(w) && (1..=whole.1).contains(h)).or(Some(whole))
}

/// The GPU, for Media Foundation to decode with.
fn decoding_gpu() -> Option<IMFDXGIDeviceManager> {
    // SAFETY: valid objects, and places for those made.
    unsafe {
        let mut device = None;
        let how = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), how, None, D3D11_SDK_VERSION, Some(&mut device), None, None).ok()?;
        let device = device?;
        // It is used by threads of Media Foundation's own.
        let _ = device.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager).ok()?;
        let manager = manager?;
        manager.ResetDevice(&device, token).ok()?;
        Some(manager)
    }
}

/// A reader of a file's video alone, decoded by `gpu` if there is one.
fn video_reader(path: &Path, gpu: Option<&IMFDXGIDeviceManager>) -> Option<IMFSourceReader> {
    // SAFETY: valid objects, and values of the kind each key takes.
    unsafe {
        let mut wishes = None;
        MFCreateAttributes(&mut wishes, 3).ok()?;
        let wishes = wishes?;
        // The reader is to turn frames into RGB, and to scale them.
        wishes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).ok()?;
        if let Some(gpu) = gpu {
            wishes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, gpu).ok()?;
            wishes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).ok()?;
        }
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide(path).as_ptr()), &wishes).ok()?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
        reader.SetStreamSelection(VIDEO, true).ok()?;
        Some(reader)
    }
}

impl Video {
    /// Opens a video to read its frames from `from` seconds into it, at about
    /// `size` pixels: large enough to fill it, or (`fit`) to fit in it, never
    /// larger than the video's own. None if Windows cannot read it.
    pub fn open(path: &Path, size: (u32, u32), fit: bool, from: f64) -> Option<Video> {
        let (com, foundation) = (Com::new(), Foundation::new());
        // SAFETY: valid objects, keys and values of the kind each key takes.
        unsafe {
            let mut reader = video_reader(path, None)?;
            let native = reader.GetNativeMediaType(VIDEO, 0).ok()?;
            let (nw, nh) = picture_size(&native)?;
            if nw * nh > LARGE {
                if let Some(faster) = decoding_gpu().and_then(|gpu| video_reader(path, Some(&gpu))) {
                    reader = faster;
                }
            }
            // Pixels may be wider than high, or the other way round.
            let (px, py) = pair(&native, &MF_MT_PIXEL_ASPECT_RATIO).filter(|p| p.0 > 0 && p.1 > 0).unwrap_or((1, 1));
            let (nw, nh) = (nw as f64 * px as f64 / py as f64, nh as f64);
            // Turned upright, as the file says, by the reader: it is asked for frames that need no turning.
            let turned = matches!(native.GetUINT32(&MF_MT_VIDEO_ROTATION), Ok(90 | 270));
            let (nw, nh) = if turned { (nh, nw) } else { (nw, nh) };
            // Never larger than it is.
            let (w, h) = (size.0 as f64, size.1 as f64);
            let k = if fit { (w / nw).min(h / nh) } else { (w / nw).max(h / nh) }.min(1.0);
            let even = |v: f64| (((v * k) / 2.0).round().max(1.0) * 2.0) as u32;
            let (w, h) = (even(nw), even(nh));

            let wanted = MFCreateMediaType().ok()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            wanted.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64).ok()?;
            wanted.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1).ok()?;
            wanted.SetUINT32(&MF_MT_VIDEO_ROTATION, 0).ok()?;
            wanted.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).ok()?;
            // Rows from the top down.
            wanted.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4).ok()?;
            reader.SetCurrentMediaType(VIDEO, None, &wanted).ok()?;
            // It goes on from the key frame before.
            if from > 0.0 && from.is_finite() {
                reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((from * TICKS) as i64)).ok()?;
            }
            Some(Video { reader, size: (w, h), _foundation: foundation, _com: com })
        }
    }

    /// The first frame shown at or after `from` seconds, upright, and its time;
    /// the ones before it are passed over. None at the end.
    pub fn next(&mut self, from: f64) -> Option<(f64, Rgba)> {
        loop {
            let (mut told, mut at, mut sample) = (0, 0, None);
            // SAFETY: places for each of what it gives.
            unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut told), Some(&mut at), Some(&mut sample)) }.ok()?;
            if told & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return None;
            }
            let at = at as f64 / TICKS;
            // There may be none yet, as after a change of the stream.
            let Some(sample) = sample.filter(|_| at >= from) else { continue };
            return Some((at, self.pixels(&sample)?));
        }
    }

    /// A frame as RGBA, as it comes.
    fn pixels(&self, sample: &IMFSample) -> Option<Rgba> {
        let (w, h) = self.size;
        let whole = w as usize * h as usize * 4;
        // SAFETY: locked, the buffer has as many bytes as it says; it is unlocked after they are copied.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().ok()?;
            let (mut data, mut long) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut long)).ok()?;
            let out = (!data.is_null() && long as usize >= whole).then(|| {
                let bgrx = std::slice::from_raw_parts(data, whole);
                bgrx.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()
            });
            let _ = buffer.Unlock();
            Some((out?, w, h))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
