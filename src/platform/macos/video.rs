//! Moving pictures, read by macOS itself. Video files by AVFoundation, which
//! decodes them in hardware and scales each frame to about the size it is
//! drawn at; frames are turned upright as the file says. Animated pictures
//! (GIF, animated PNG and WebP) by ImageIO, frame by frame.

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{AVAssetReader, AVAssetReaderTrackOutput, AVMediaTypeVideo, AVURLAsset};
use objc2_core_media::{CMTime, CMTimeRange, kCMTimePositiveInfinity};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use objc2_image_io::CGImageSource;
use std::path::Path;

/// A frame: premultiplied RGBA, its width and its height.
pub type Rgba = (Vec<u8>, u32, u32);

/// A CoreFoundation string as the Foundation one it is the same object as.
fn ns(s: &'static CFString) -> &'static NSString {
    // SAFETY: CFString and NSString are toll-free bridged: one object, two names.
    unsafe { &*(s as *const CFString).cast::<NSString>() }
}

/// A video file's frames, in order.
pub struct Video {
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderTrackOutput>,
    /// Quarter turns, clockwise, that make a frame upright.
    turns: u8,
}

impl Video {
    /// Opens a video to read its frames from `from` seconds into it, at about
    /// `size` pixels: large enough to fill it, or (`fit`) to fit in it, never
    /// larger than the video's own. None if macOS cannot read it (MKV, WebM
    /// and the like).
    pub fn open(path: &Path, size: (u32, u32), fit: bool, from: f64) -> Option<Video> {
        autoreleasepool(|_| Self::open_here(path, size, fit, from))
    }

    fn open_here(path: &Path, size: (u32, u32), fit: bool, from: f64) -> Option<Video> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: no options are passed; the media type is AVFoundation's constant.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        let video = unsafe { AVMediaTypeVideo }?;
        // The synchronous form: this runs on a thread of its own, where waiting is fine.
        #[allow(deprecated)]
        let track = unsafe { asset.tracksWithMediaType(video) }.firstObject()?;
        // SAFETY: plain properties of a track.
        let (natural, t) = unsafe { (track.naturalSize(), track.preferredTransform()) };
        let turns = ((t.b.atan2(t.a).to_degrees() / 90.0).round() as i32).rem_euclid(4) as u8;
        let (nw, nh) = (natural.width.abs(), natural.height.abs());
        if nw < 1.0 || nh < 1.0 {
            return None;
        }
        // Scaled as the frame will be drawn upright, never up.
        let (uw, uh) = if turns % 2 == 1 { (nh, nw) } else { (nw, nh) };
        let (w, h) = (size.0 as f64, size.1 as f64);
        let s = if fit { (w / uw).min(h / uh) } else { (w / uw).max(h / uh) }.min(1.0);
        let even = |v: f64| (((v * s) / 2.0).round().max(1.0) * 2.0) as i32;
        let keys = [ns(unsafe { kCVPixelBufferPixelFormatTypeKey }), ns(unsafe { kCVPixelBufferWidthKey }), ns(unsafe { kCVPixelBufferHeightKey })];
        let values = [NSNumber::new_u32(kCVPixelFormatType_32BGRA), NSNumber::new_i32(even(nw)), NSNumber::new_i32(even(nh))];
        let values: Vec<&AnyObject> = values.iter().map(|v| v.as_ref()).collect();
        let settings = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
        // SAFETY: the settings are the pixel buffer attributes AVAssetReaderTrackOutput documents.
        let output = unsafe { AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(&settings)) };
        // SAFETY: the reader is made for this asset, and the output for its track.
        unsafe {
            output.setAlwaysCopiesSampleData(false);
            let reader = AVAssetReader::assetReaderWithAsset_error(&asset).ok()?;
            if !reader.canAddOutput(&output) {
                return None;
            }
            // Read from there on; AVFoundation decodes from the key frame before it.
            if from > 0.0 && from.is_finite() {
                reader.setTimeRange(CMTimeRange { start: CMTime::with_seconds(from, 600), duration: kCMTimePositiveInfinity });
            }
            reader.addOutput(&output);
            reader.startReading().then_some(Video { reader, output, turns })
        }
    }

    /// The first frame shown at or after `from` seconds, upright, and its time;
    /// the ones before it are passed over. None at the end.
    pub fn next(&mut self, from: f64) -> Option<(f64, Rgba)> {
        let _ = &self.reader;
        autoreleasepool(|_| loop {
            // SAFETY: the output was added to a reader that started reading.
            let sample = unsafe { self.output.copyNextSampleBuffer() }?;
            // SAFETY: a sample buffer the reader handed over.
            let at = unsafe { sample.presentation_time_stamp().seconds() };
            if at.is_finite() && at < from {
                continue;
            }
            let Some(image) = (unsafe { sample.image_buffer() }) else { continue };
            if let Some(frame) = upright(&image, self.turns) {
                return Some((if at.is_finite() { at } else { from }, frame));
            }
        })
    }
}

/// A 32-bit BGRA pixel buffer, turned by `turns` quarter turns clockwise, as RGBA.
fn upright(buffer: &CVPixelBuffer, turns: u8) -> Option<Rgba> {
    // SAFETY: a pixel buffer from a sample buffer, unlocked below with the same flags.
    if unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let (w, h, stride) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer), CVPixelBufferGetBytesPerRow(buffer));
    let base = CVPixelBufferGetBaseAddress(buffer) as *const u8;
    let frame = (!base.is_null() && stride >= w * 4).then(|| {
        // SAFETY: locked, the buffer's rows are `stride` bytes apart, `h` of them.
        let src = unsafe { std::slice::from_raw_parts(base, stride * h) };
        let (ow, oh) = if turns % 2 == 1 { (h, w) } else { (w, h) };
        let mut out = vec![0u8; ow * oh * 4];
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = match turns {
                    0 => (x, y),
                    1 => (h - 1 - y, x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (y, w - 1 - x),
                };
                let (s, d) = (y * stride + x * 4, (dy * ow + dx) * 4);
                out[d..d + 4].copy_from_slice(&[src[s + 2], src[s + 1], src[s], 255]);
            }
        }
        (out, ow as u32, oh as u32)
    });
    // SAFETY: locked above with these flags.
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
    frame
}

/// A picture of more than one frame, such as an animated GIF.
pub struct Animation {
    source: CFRetained<CGImageSource>,
    count: usize,
    side: u32,
}

impl Animation {
    /// None for a picture of one frame, or one ImageIO cannot read.
    pub fn open(path: &Path, side: u32) -> Option<Animation> {
        let url = objc2_core_foundation::CFURL::from_file_path(path)?;
        // SAFETY: no options are passed.
        let source = unsafe { CGImageSource::with_url(&url, None) }?;
        let count = unsafe { source.count() };
        (count > 1).then_some(Animation { source, count, side })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Frame `i`, as `decode_image` gives a picture, and how long it shows in seconds.
    pub fn frame(&self, i: usize) -> Option<(Rgba, f64)> {
        Some((super::thumbnail(&self.source, i, self.side)?, delay(&self.source, i)))
    }
}

/// How long frame `i` shows, as the file says; as browsers do, a tenth of a
/// second when it says less than two hundredths.
fn delay(source: &CGImageSource, i: usize) -> f64 {
    use objc2_image_io::{
        kCGImagePropertyAPNGDelayTime, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyGIFDelayTime,
        kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyPNGDictionary,
        kCGImagePropertyWebPDelayTime, kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime,
    };
    let said = || -> Option<f64> {
        // SAFETY: no options are passed; the keys are ImageIO's constants.
        let properties = unsafe { source.properties_at_index(i, None) }?;
        // SAFETY: an image's properties have CFString keys.
        let properties: CFRetained<CFDictionary<CFString, CFType>> = unsafe { CFRetained::cast_unchecked(properties) };
        let kinds = unsafe {
            [
                (kCGImagePropertyGIFDictionary, [kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime]),
                (kCGImagePropertyPNGDictionary, [kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime]),
                (kCGImagePropertyWebPDictionary, [kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime]),
            ]
        };
        for (kind, keys) in kinds {
            let Some(inner) = properties.get(kind) else { continue };
            let Ok(inner) = inner.downcast::<CFDictionary>() else { continue };
            // SAFETY: these dictionaries too have CFString keys.
            let inner: CFRetained<CFDictionary<CFString, CFType>> = unsafe { CFRetained::cast_unchecked(inner) };
            for key in keys {
                let seconds = inner.get(key).and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_f64());
                if let Some(s) = seconds.filter(|s| *s > 0.0) {
                    return Some(s);
                }
            }
        }
        None
    };
    said().filter(|s| *s >= 0.02).unwrap_or(0.1)
}
