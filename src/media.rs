//! Pictures and videos for the media widget: a folder of them taking turns,
//! or one file, read by macOS itself. Pictures with ImageIO (JPEG, PNG, HEIC,
//! GIF, TIFF, WebP and more, animated ones frame by frame), scaled down to the
//! widget as they are read; videos with AVFoundation, which decodes them in
//! hardware and scales them to the widget, played a few frames a second, at
//! the widget's speed and without sound. Videos macOS cannot read (MKV, WebM
//! and the like) are passed over. Each widget on show has a thread of its own;
//! nothing is read for one not on show.

use crate::layout::{Fit, Speed, Widget};
use crate::render::Rect;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tiny_skia::{IntSize, Pixmap};

/// Frames a second a video is played at: the panel shows about 13 at most.
pub const FPS: u32 = 10;
/// How long one picture takes to fade into the next.
pub const FADE: Duration = Duration::from_millis(600);
/// A folder with nothing to show is looked at again this often.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

const PICTURES: &[&str] = &["jpg", "jpeg", "png", "heic", "heif", "tif", "tiff", "bmp", "webp", "avif", "gif"];
const VIDEOS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "mpg", "mpeg", "wmv", "3gp", "ts"];

/// A media widget on show: what it shows, at what size in the layout's units.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Want {
    pub path: String,
    pub seconds: u32,
    pub fit: Fit,
    pub shuffle: bool,
    pub speed: Speed,
    pub size: (u32, u32),
}

impl Want {
    /// The media widget `w`, drawn in `r`.
    pub fn of(w: &Widget, r: Rect) -> Option<Want> {
        match w {
            Widget::Media { path, seconds, fit, shuffle, speed } => Some(Want {
                path: path.trim().to_string(),
                seconds: (*seconds).max(1),
                fit: *fit,
                shuffle: *shuffle,
                speed: *speed,
                size: (r.w.round().max(2.0) as u32, r.h.round().max(2.0) as u32),
            }),
            _ => None,
        }
    }
}

/// Why nothing is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No folder or file was chosen yet.
    NotChosen,
    NotFound,
    /// The folder has no pictures or videos in it.
    Nothing,
    /// Only videos in a format macOS cannot read.
    Unsupported,
    /// None of the files could be read.
    Unreadable,
}

/// What a media widget shows now.
#[derive(Clone, Debug, Default)]
pub struct Showing {
    pub frame: Option<Arc<Pixmap>>,
    /// What was shown before, fading out after `since`.
    pub previous: Option<Arc<Pixmap>>,
    pub since: Option<Instant>,
    pub problem: Option<Problem>,
    /// A video is playing: the picture changes several times a second.
    pub playing: bool,
}

impl Showing {
    /// How far the new picture has faded in, from 0 to 1, while it does.
    pub fn fading(&self, now: Instant) -> Option<f32> {
        let since = self.since.filter(|_| self.previous.is_some())?;
        let t = now.saturating_duration_since(since).as_secs_f32() / FADE.as_secs_f32();
        (t < 1.0).then_some(t.max(0.0))
    }
}

pub type Book = HashMap<Want, Showing>;

/// One widget's thread and what it shares.
struct Player {
    shared: Arc<Mutex<Showing>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Plays what the media widgets on show want.
#[derive(Default)]
pub struct Client {
    players: HashMap<Want, Player>,
}

impl Client {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a player for each new want and stops those no longer wanted.
    pub fn set(&mut self, wants: Vec<Want>) {
        self.players.retain(|w, _| wants.contains(w));
        for want in wants {
            if self.players.contains_key(&want) {
                continue;
            }
            let player = Player { shared: Arc::default(), stop: Arc::default() };
            let (w, shared, stop) = (want.clone(), player.shared.clone(), player.stop.clone());
            let started = std::thread::Builder::new().name("media".into()).spawn(move || run(&w, &shared, &stop));
            if let Err(e) = started {
                eprintln!("FleetStrip: cannot start a media player: {e}");
                continue;
            }
            self.players.insert(want, player);
        }
    }

    pub fn book(&self) -> Book {
        self.players.iter().filter_map(|(w, p)| Some((w.clone(), p.shared.lock().ok()?.clone()))).collect()
    }

    /// Whether a picture moves: a video plays, or a picture fades into the next.
    pub fn animating(&self, now: Instant) -> bool {
        self.players.values().any(|p| p.shared.lock().is_ok_and(|s| s.playing || s.fading(now).is_some()))
    }
}

/// `~/…` as a path in the home folder.
fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

fn extension(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_video(p: &Path) -> bool {
    VIDEOS.contains(&extension(p).as_str())
}

fn is_media(p: &Path) -> bool {
    let e = extension(p);
    PICTURES.contains(&e.as_str()) || VIDEOS.contains(&e.as_str())
}

/// The pictures and videos at `path`, by name: the file itself, or those in the folder.
fn list(path: &Path) -> Result<Vec<PathBuf>, Problem> {
    if path.is_file() {
        return Ok(if is_media(path) { vec![path.to_path_buf()] } else { Vec::new() });
    }
    let entries = std::fs::read_dir(path).map_err(|_| Problem::NotFound)?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) && is_media(p))
        .collect();
    files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    Ok(files)
}

/// Waits `d`, or less if told to stop. Returns false if told to stop.
fn wait(d: Duration, stop: &AtomicBool) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100).min(end.saturating_duration_since(Instant::now())));
    }
    !stop.load(Ordering::Relaxed)
}

fn show(shared: &Mutex<Showing>, frame: Pixmap, new: bool) {
    let Ok(mut s) = shared.lock() else { return };
    if new {
        s.previous = s.frame.take();
        s.since = Some(Instant::now());
    }
    s.frame = Some(Arc::new(frame));
    s.problem = None;
}

fn trouble(shared: &Mutex<Showing>, problem: Problem) {
    if let Ok(mut s) = shared.lock() {
        *s = Showing { problem: Some(problem), ..Showing::default() };
    }
}

/// A small random number generator, for a shuffled order: no need for more.
struct Shuffle(u64);

impl Shuffle {
    fn new() -> Self {
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Self(seed | 1)
    }

    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }

    fn apply<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.next(i + 1));
        }
    }
}

/// One widget's thread: shows each picture for its seconds and plays each
/// video to its end, then starts over, reading the folder again.
fn run(want: &Want, shared: &Mutex<Showing>, stop: &AtomicBool) {
    if want.path.is_empty() {
        trouble(shared, Problem::NotChosen);
        return;
    }
    let path = expand(&want.path);
    let mut shuffle = Shuffle::new();
    // The picture on show, so that one picture alone is not read again and again.
    let mut current: Option<(PathBuf, Option<SystemTime>)> = None;
    // Pictures are read at twice the widget's size, for a sharp floating window on a Retina screen.
    let side = 2 * want.size.0.max(want.size.1);
    while !stop.load(Ordering::Relaxed) {
        let mut items = match list(&path) {
            Ok(items) if items.is_empty() => Err(Problem::Nothing),
            other => other,
        };
        let items = match &mut items {
            Ok(items) => items,
            Err(problem) => {
                trouble(shared, *problem);
                current = None;
                if !wait(LOOK_AGAIN, stop) {
                    return;
                }
                continue;
            }
        };
        if want.shuffle {
            shuffle.apply(items);
        }
        let alone = items.len() == 1;
        let (mut shown, mut unsupported) = (false, false);
        for item in items.iter() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if is_video(item) {
                current = None;
                match play(item, want, alone, shared, stop) {
                    Some(played) => shown |= played,
                    None => unsupported = true,
                }
                continue;
            }
            if let Some(played) = animate(item, side, want, alone, shared, stop) {
                current = None;
                shown |= played;
                continue;
            }
            let stamp = (item.clone(), std::fs::metadata(item).and_then(|m| m.modified()).ok());
            if current.as_ref() != Some(&stamp) {
                let Some(frame) = picture(item, side) else { continue };
                show(shared, frame, true);
                current = Some(stamp);
            }
            shown = true;
            if !wait(Duration::from_secs(want.seconds as u64), stop) {
                return;
            }
        }
        if !shown {
            trouble(shared, if unsupported { Problem::Unsupported } else { Problem::Unreadable });
            current = None;
            if !wait(LOOK_AGAIN, stop) {
                return;
            }
        }
    }
}

/// The first picture, or a video's first frame, at once: for a snapshot.
pub fn still(want: &Want) -> Showing {
    if want.path.is_empty() {
        return Showing { problem: Some(Problem::NotChosen), ..Showing::default() };
    }
    let items = match list(&expand(&want.path)) {
        Ok(items) if items.is_empty() => return Showing { problem: Some(Problem::Nothing), ..Showing::default() },
        Ok(items) => items,
        Err(problem) => return Showing { problem: Some(problem), ..Showing::default() },
    };
    let first = items.iter().find_map(|item| {
        if !is_video(item) {
            return picture(item, 2 * want.size.0.max(want.size.1));
        }
        let (_, (data, w, h)) = crate::platform::Video::open(item, want.size, want.fit.inside())?.next(0.0)?;
        Pixmap::from_vec(data, IntSize::from_wh(w, h)?)
    });
    match first {
        Some(frame) => Showing { frame: Some(Arc::new(frame)), ..Showing::default() },
        None => Showing { problem: Some(Problem::Unreadable), ..Showing::default() },
    }
}

fn picture(path: &Path, side: u32) -> Option<Pixmap> {
    let (data, w, h) = crate::platform::decode_image(path, side)?;
    Pixmap::from_vec(data, IntSize::from_wh(w, h)?)
}

/// Waits until `at`, or less if told to stop. Returns false if told to stop.
fn wait_until(at: Instant, stop: &AtomicBool) -> bool {
    wait(at.saturating_duration_since(Instant::now()), stop)
}

/// Marks that pictures move, or no longer do.
fn moving(shared: &Mutex<Showing>, on: bool) {
    if let Ok(mut s) = shared.lock() {
        s.playing = on;
    }
}

/// Plays a video as macOS reads it, at the widget's speed, `FPS` frames a
/// second at most; over and over if it is all there is. None if macOS cannot
/// read it; else whether any frame was shown.
fn play(file: &Path, want: &Want, again: bool, shared: &Mutex<Showing>, stop: &AtomicBool) -> Option<bool> {
    let mut video = crate::platform::Video::open(file, want.size, want.fit.inside())?;
    let speed = want.speed.times();
    // The video's seconds from one frame shown to the next.
    let step = speed / FPS as f64;
    let mut frames = 0u64;
    let (mut start, mut from) = (Instant::now(), 0.0);
    while !stop.load(Ordering::Relaxed) {
        let Some((at, (data, w, h))) = video.next(from) else {
            // The end: again from the start, if it is all there is.
            match (again && frames > 0).then(|| crate::platform::Video::open(file, want.size, want.fit.inside())).flatten() {
                Some(v) => {
                    video = v;
                    (start, from) = (Instant::now(), 0.0);
                    continue;
                }
                None => break,
            }
        };
        if !wait_until(start + Duration::from_secs_f64((at / speed).max(0.0)), stop) {
            break;
        }
        let Some(frame) = IntSize::from_wh(w, h).and_then(|s| Pixmap::from_vec(data, s)) else { break };
        show(shared, frame, frames == 0);
        if frames == 0 {
            moving(shared, true);
        }
        frames += 1;
        // The next frame a step on; behind (a slow decoder), the one due now.
        from = (at + step).max(start.elapsed().as_secs_f64() * speed) - 0.001;
    }
    moving(shared, false);
    Some(frames > 0)
}

/// Plays an animated picture, such as a GIF, at the pace it says times the
/// widget's speed: through at least once and for at least `want.seconds`, or
/// for ever if it is all there is. None for a picture of one frame.
fn animate(file: &Path, side: u32, want: &Want, alone: bool, shared: &Mutex<Showing>, stop: &AtomicBool) -> Option<bool> {
    let animation = crate::platform::Animation::open(file, side)?;
    let started = Instant::now();
    // Frames are kept once read, while they take little room.
    let keep = animation.len() * (side as usize).pow(2) * 4 <= 64 << 20;
    let mut kept: Vec<Option<(Arc<Pixmap>, f64)>> = vec![None; animation.len()];
    let (mut shown, mut first) = (false, true);
    let mut due = Instant::now();
    'playing: loop {
        for i in 0..animation.len() {
            let frame = match &kept[i] {
                Some(f) => Some(f.clone()),
                None => animation.frame(i).and_then(|((data, w, h), delay)| {
                    let p = Arc::new(Pixmap::from_vec(data, IntSize::from_wh(w, h)?)?);
                    if keep {
                        kept[i] = Some((p.clone(), delay));
                    }
                    Some((p, delay))
                }),
            };
            let Some((pixmap, delay)) = frame else { continue };
            if !wait_until(due, stop) {
                break 'playing;
            }
            if let Ok(mut s) = shared.lock() {
                if first {
                    s.previous = s.frame.take();
                    s.since = Some(Instant::now());
                }
                s.frame = Some(pixmap);
                s.problem = None;
                s.playing = true;
            }
            (shown, first) = (true, false);
            due = Instant::now().max(due) + Duration::from_secs_f64(delay / want.speed.times());
        }
        if !shown || (!alone && started.elapsed() >= Duration::from_secs(want.seconds as u64)) {
            break;
        }
    }
    // The last frame shows out its time.
    wait_until(due, stop);
    moving(shared, false);
    Some(shown)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_list_pictures_and_videos_by_name() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["b.JPG", "a.mov", ".hidden.png", "notes.txt", "c.heic"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = list(&dir).unwrap().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.mov", "b.JPG", "c.heic"]);
        assert_eq!(list(&dir.join("b.JPG")).unwrap().len(), 1);
        assert!(list(&dir.join("notes.txt")).unwrap().is_empty());
        assert_eq!(list(&dir.join("missing")), Err(Problem::NotFound));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shuffle_keeps_every_item() {
        let mut items: Vec<u32> = (0..20).collect();
        Shuffle::new().apply(&mut items);
        let mut sorted = items.clone();
        sorted.sort();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn a_new_picture_fades_in() {
        let t = Instant::now();
        let s = Showing { previous: Some(Arc::new(Pixmap::new(1, 1).unwrap())), since: Some(t), ..Showing::default() };
        assert_eq!(s.fading(t), Some(0.0));
        assert!(s.fading(t + FADE / 2).is_some_and(|f| (f - 0.5).abs() < 0.01));
        assert_eq!(s.fading(t + FADE), None);
        // The first picture has nothing to fade from.
        assert_eq!(Showing { since: Some(t), ..Showing::default() }.fading(t), None);
    }

    #[test]
    fn home_is_expanded() {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
        assert_eq!(expand("~/Pictures"), home.join("Pictures"));
        assert_eq!(expand("/tmp/x"), PathBuf::from("/tmp/x"));
    }
}
