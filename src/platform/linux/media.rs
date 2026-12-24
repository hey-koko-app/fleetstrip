//! Pictures and videos. JPEG, PNG, WebP, GIF, BMP and TIFF are read by the
//! `image` crate; HEIC and AVIF by libheif, where it is installed. Videos, and
//! pictures neither knows, by `ffmpeg`, a program of its own that decodes and
//! scales them and hands over one frame after the other.

use super::heif;
use crate::platform::animated::{After, Frames, Opened, Part, Rgba, delay, premultiplied};
use image::imageops::{FilterType, resize, thumbnail};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, Read};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Once, OnceLock};
use tiny_skia::{IntSize, Pixmap};

/// A picture file, turned upright as its EXIF says and scaled so its longer
/// side is at most `max_side` pixels: premultiplied RGBA, its width and height.
pub fn decode_image(path: &Path, max_side: u32) -> Option<Rgba> {
    let side = max_side.clamp(16, 8192);
    if let Some((picture, orientation)) = read(path) {
        return Some(upright(picture, orientation, side));
    }
    // It comes upright.
    if let Some(picture) = heif::read(path) {
        return Some(upright(picture, Orientation::NoTransforms, side));
    }
    Some(Video::open(path, (side, side), true, 0.0)?.next(0.0)?.1)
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

/// The most frames of a video's own seconds that are asked for: as many as a panel shows.
const MOST_FRAMES: f64 = 30.0;

/// What there is to know of a video before it is decoded.
#[derive(Debug, PartialEq)]
struct Facts {
    /// How large it is drawn, upright, with square pixels.
    size: (f64, f64),
    /// Frames a second.
    rate: f64,
    /// It does not say which colours its numbers stand for.
    colours_unsaid: bool,
    /// It is brighter than a panel can show, as iPhones film.
    hdr: bool,
}

/// Brings the colours of an HDR video to those of others: ordinary white to
/// white, and what is brighter than that pressed together below it.
const TO_SDR: &str = ",zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=mobius,zscale=t=bt709:m=bt709:r=full";

/// "30000/1001" or "4:3" as a number. None for "0/0" and the like.
fn ratio(text: &str) -> Option<f64> {
    let (a, b) = text.split_once(['/', ':'])?;
    let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

/// What `ffprobe` wrote of a file's first video.
fn facts(json: &[u8]) -> Option<Facts> {
    let all: serde_json::Value = serde_json::from_slice(json).ok()?;
    let s = all["streams"].get(0)?;
    let text = |name: &str| s[name].as_str().unwrap_or("");
    let (w, h) = (s["width"].as_f64()?, s["height"].as_f64()?);
    // Pixels may be wider than high, or the other way round.
    let w = w * ratio(text("sample_aspect_ratio")).unwrap_or(1.0);
    let turned = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64()).unwrap_or(0.0);
    let sideways = (turned / 90.0).round() as i64 % 2 != 0;
    let known = |v: &str| !["", "unknown", "reserved"].contains(&v);
    (w >= 1.0 && h >= 1.0).then(|| Facts {
        size: if sideways { (h, w) } else { (w, h) },
        rate: ratio(text("avg_frame_rate")).or_else(|| ratio(text("r_frame_rate"))).unwrap_or(MOST_FRAMES).min(MOST_FRAMES),
        colours_unsaid: !known(text("color_space")),
        // HLG and PQ, by the names ffmpeg has for them.
        hdr: ["arib-std-b67", "smpte2084"].contains(&text("color_transfer")),
    })
}

/// `program` of ffmpeg's, to read `path`, and nothing a file may point to on the network.
fn command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.args(["-v", "error", "-protocol_whitelist", "file"]).stdin(Stdio::null()).stderr(Stdio::null());
    c
}

/// Whether this ffmpeg has the filter `TO_SDR` takes; some are built without.
fn has_zscale() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    let ask = || Command::new("ffmpeg").args(["-v", "error", "-filters"]).stdin(Stdio::null()).output();
    *HAS.get_or_init(|| ask().is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(" zscale ")))
}

/// A path that is not taken for an address or an option.
fn file(path: &Path) -> OsString {
    let mut name = OsString::from("file:");
    name.push(path);
    name
}

/// A video file's frames, in order.
pub struct Video {
    ffmpeg: Child,
    frames: ChildStdout,
    /// A frame's size as it comes.
    size: (u32, u32),
    from: f64,
    rate: f64,
    /// How many came.
    count: u64,
}

impl Video {
    /// Opens a video to read its frames from `from` seconds into it, at about
    /// `size` pixels: large enough to fill it, or (`fit`) to fit in it, never
    /// larger than the video's own. None if ffmpeg cannot read it, or is not installed.
    pub fn open(path: &Path, size: (u32, u32), fit: bool, from: f64) -> Option<Video> {
        // The first video, not the picture on its cover.
        let probe = command("ffprobe").args(["-select_streams", "V:0", "-show_streams", "-of", "json"]).arg(file(path)).output();
        let probe = probe.inspect_err(|e| missing(e)).ok()?;
        let Facts { size: (nw, nh), rate, colours_unsaid, hdr } = facts(&probe.stdout)?;
        // Never larger than it is.
        let (w, h) = (size.0 as f64, size.1 as f64);
        let k = if fit { (w / nw).min(h / nh) } else { (w / nw).max(h / nh) }.min(1.0);
        let even = |v: f64| (((v * k) / 2.0).round().max(1.0) * 2.0) as u32;
        let (w, h) = (even(nw), even(nh));
        // Those that do not say have the colours of HD television, but for the small ones of old.
        let colours = if colours_unsaid && nw.min(nh) >= 720.0 { ":in_color_matrix=bt709" } else { "" };
        // Once made small, which takes far less.
        let to_sdr = if hdr && has_zscale() { TO_SDR } else { "" };
        let from = if from.is_finite() { from.max(0.0) } else { 0.0 };
        let mut ffmpeg = command("ffmpeg")
            // More threads take more memory: 4 decode 4K several times as fast as it plays.
            .args(["-nostdin", "-threads", "4", "-ss", &format!("{from:.3}"), "-i"])
            .arg(file(path))
            // It turns them upright itself.
            .args(["-map", "0:V:0", "-an", "-vf", &format!("fps={rate:.5},scale={w}:{h}:flags=bilinear{colours}{to_sdr}")])
            .args(["-pix_fmt", "rgba", "-f", "rawvideo", "-protocol_whitelist", "pipe", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let frames = ffmpeg.stdout.take()?;
        // SAFETY: an open pipe. Made larger, as far as any user may, it takes fewer turns for a frame.
        unsafe { libc::fcntl(frames.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20) };
        Some(Video { ffmpeg, frames, size: (w, h), from, rate, count: 0 })
    }

    /// The first frame shown at or after `from` seconds, upright, and its time;
    /// the ones before it are passed over. None at the end.
    pub fn next(&mut self, from: f64) -> Option<(f64, Rgba)> {
        let (w, h) = self.size;
        let mut data = vec![0; w as usize * h as usize * 4];
        loop {
            self.frames.read_exact(&mut data).ok()?;
            let at = self.from + self.count as f64 / self.rate;
            self.count += 1;
            if at >= from {
                // Nothing shows through a video.
                data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                return Some((at, (data, w, h)));
            }
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.ffmpeg.kill();
        let _ = self.ffmpeg.wait();
    }
}

/// Says once that ffmpeg is not there: only the log tells what a server lacks.
fn missing(e: &std::io::Error) {
    static SAID: Once = Once::new();
    SAID.call_once(|| eprintln!("FleetStrip: videos need ffmpeg, and it cannot be run: {e}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probed(more: &str) -> Option<Facts> {
        facts(format!(r#"{{"streams": [{{"width": 1920, "height": 1080, {more}}}]}}"#).as_bytes())
    }

    #[test]
    fn what_ffprobe_says_of_a_video() {
        let plain = probed(r#""sample_aspect_ratio": "1:1", "avg_frame_rate": "24000/1001", "color_space": "bt709""#).unwrap();
        assert_eq!((plain.size, plain.colours_unsaid, plain.hdr), ((1920.0, 1080.0), false, false));
        assert!((plain.rate - 23.976).abs() < 0.001);
        // Held upright, by a phone: stored on its side. More frames than a panel shows are not asked for.
        let phone = r#""avg_frame_rate": "60/1", "side_data_list": [{"side_data_type": "Other"}, {"rotation": -90}]"#;
        assert_eq!(probed(phone), Some(Facts { size: (1080.0, 1920.0), rate: 30.0, colours_unsaid: true, hdr: false }));
        assert!(probed(r#""color_space": "bt2020nc", "color_transfer": "arib-std-b67""#).unwrap().hdr);
        assert_eq!(probed(r#""side_data_list": [{"rotation": 180}]"#).unwrap().size, (1920.0, 1080.0));
        // Wide pixels, and nothing said of its pace.
        let wide = probed(r#""sample_aspect_ratio": "4:3", "avg_frame_rate": "0/0", "r_frame_rate": "25/1""#).unwrap();
        assert_eq!((wide.size, wide.rate), ((2560.0, 1080.0), 25.0));
        assert_eq!(probed(r#""sample_aspect_ratio": "0:1""#).unwrap().size, (1920.0, 1080.0));
        // No video in it, or no file read.
        assert_eq!(facts(br#"{"streams": []}"#), None);
        assert_eq!(facts(b""), None);
    }

    #[test]
    fn a_clear_picture_is_premultiplied_and_shrunk() {
        let half = RgbaImage::from_pixel(400, 100, image::Rgba([255, 100, 0, 128]));
        let (data, w, h) = upright(half, Orientation::Rotate90, 100);
        assert_eq!((w, h), (25, 100));
        assert!(data.chunks_exact(4).all(|p| p == [128, 50, 0, 128]), "{:?}", &data[..4]);
    }
}
