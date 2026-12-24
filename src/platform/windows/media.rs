//! Pictures, read by Windows' own imaging component (WIC): JPEG, PNG, GIF,
//! BMP, TIFF, and HEIC, WebP and AVIF where their extensions from the Store
//! are installed, and the frames of GIFs; other animated pictures are read in
//! `animated`. Videos by its Media Foundation, which decodes them and scales
//! each frame to about the size it is drawn at.

use super::wide;
use crate::platform::animated::{After, Frames, Opened, Part, Rgba, delay};
use std::path::Path;
use tiny_skia::{IntSize, Pixmap};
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

/// A GIF, whose frames WIC reads one by one.
struct Gif {
    decoder: IWICBitmapDecoder,
    factory: IWICImagingFactory,
    _com: Com,
}

/// The frames of the GIF at `path`.
pub fn open_gif(path: &Path) -> Option<Opened> {
    let com = Com::new();
    let factory = factory()?;
    let decoder = decoder(&factory, path)?;
    // SAFETY: valid objects.
    let (count, reader) = unsafe { (decoder.GetFrameCount().ok()? as usize, decoder.GetMetadataQueryReader().ok()?) };
    let size = (number(&reader, "/logscrdesc/Width")?, number(&reader, "/logscrdesc/Height")?);
    Some((Box::new(Gif { decoder, factory, _com: com }), count, size))
}

impl Frames for Gif {
    fn rewind(&mut self) -> Option<()> {
        Some(())
    }

    fn read(&mut self, i: usize) -> Option<Part> {
        // SAFETY: valid objects.
        let (frame, reader) = unsafe {
            let frame = self.decoder.GetFrame(i as u32).ok()?;
            let reader = frame.GetMetadataQueryReader().ok()?;
            (frame, reader)
        };
        let of = |name: &str| number(&reader, name).unwrap_or(0);
        let after = match of("/grctlext/Disposal") {
            2 => After::Clear,
            3 => After::Undo,
            _ => After::Stay,
        };
        let (data, w, h) = pixels(&self.factory, &frame.into(), u32::MAX)?;
        Some(Part {
            picture: Pixmap::from_vec(data, IntSize::from_wh(w, h)?)?,
            at: (of("/imgdesc/Left") as i32, of("/imgdesc/Top") as i32),
            over: true,
            after,
            // In hundredths of a second.
            seconds: delay(of("/grctlext/Delay") as f64 / 100.0),
        })
    }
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
