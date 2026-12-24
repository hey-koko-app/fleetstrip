//! Pictures and videos for the media widget: a folder of them taking turns,
//! or one file, read by the system itself; how Linux and Windows do is in
//! `platform`.
//! On macOS, pictures with ImageIO (JPEG, PNG, HEIC,
//! GIF, TIFF, WebP and more, animated ones frame by frame), scaled down to the
//! widget as they are read; videos with AVFoundation, which decodes them in
//! hardware and scales them to the widget, played a few frames a second, at
//! the widget's speed and without sound. Videos macOS cannot read (MKV, WebM
//! and the like) are passed over. Each widget on show has a thread of its own;
//! nothing is read for one not on show. Shown again, it goes on where it was.

use crate::panel::models::Pace;
use crate::layout::{Fit, Speed, Widget};
use crate::render::Rect;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tiny_skia::{IntSize, Pixmap};

/// How long one picture takes to fade into the next.
pub const FADE: Duration = Duration::from_millis(600);
/// A folder with nothing to show is looked at again this often.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

const PICTURES: &[&str] = &["jpg", "jpeg", "png", "heic", "heif", "tif", "tiff", "bmp", "webp", "avif", "gif"];
const VIDEOS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "mpg", "mpeg", "wmv", "3gp", "ts"];

/// A media widget on show: what it shows, at what size in pixels.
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
    /// The media widget `w`, drawn in `r` at `scale` pixels per unit.
    pub fn of(w: &Widget, r: Rect, scale: f32) -> Option<Want> {
        let pixels = |units: f32| (units * scale).round().max(2.0) as u32;
        match w {
            Widget::Media { path, seconds, fit, shuffle, speed } => Some(Want {
                path: path.trim().to_string(),
                seconds: (*seconds).max(1),
                fit: *fit,
                shuffle: *shuffle,
                speed: *speed,
                size: (pixels(r.w), pixels(r.h)),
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

/// Where the pictures of a folder or a file were when last on show, so that
/// they go on from there when shown again.
#[derive(Clone, Debug, Default)]
struct Mark {
    /// The order of the round, when shuffled; when by name, the folder is read again.
    order: Vec<PathBuf>,
    /// The picture or video on show.
    item: PathBuf,
    /// How far into the video, in seconds.
    at: f64,
    /// The last picture shown, to show at once when back.
    frame: Option<Arc<Pixmap>>,
}

/// The marks, by path as the widget names it, while FleetStrip runs.
type Marks = Mutex<HashMap<String, Mark>>;

/// A player's mark among the marks.
struct Place<'a> {
    marks: &'a Marks,
    key: &'a str,
}

impl Place<'_> {
    fn get(&self) -> Option<Mark> {
        self.marks.lock().ok()?.get(self.key).cloned()
    }

    /// The player is at `item` of a round in `order` (empty when by name), `at` seconds into it.
    fn item(&self, order: &[PathBuf], item: &Path, at: f64) {
        if let Ok(mut marks) = self.marks.lock() {
            let frame = marks.remove(self.key).and_then(|m| m.frame);
            marks.insert(self.key.to_string(), Mark { order: order.to_vec(), item: item.to_path_buf(), at, frame });
        }
    }

    /// The player is `at` seconds into its video.
    fn at(&self, at: f64) {
        if let Some(m) = self.marks.lock().ok().as_mut().and_then(|marks| marks.get_mut(self.key)) {
            m.at = at;
        }
    }
}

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
pub struct Client {
    players: HashMap<Want, Player>,
    marks: Arc<Marks>,
    /// Frames a second videos play at, read by the players as they go.
    fps: Arc<AtomicU32>,
}

impl Client {
    pub fn new() -> Self {
        Self { players: HashMap::new(), marks: Arc::default(), fps: Arc::new(AtomicU32::new(Pace::USUAL.video)) }
    }

    /// Sets the frames a second videos play at, also those playing.
    pub fn set_fps(&self, fps: u32) {
        self.fps.store(fps.max(1), Ordering::Relaxed);
    }

    /// Starts a player for each new want and stops those no longer wanted.
    pub fn set(&mut self, wants: Vec<Want>) {
        // Those no longer wanted stop, keeping their last picture for when they are back.
        let gone: Vec<Want> = self.players.keys().filter(|w| !wants.contains(w)).cloned().collect();
        for want in gone {
            let Some(player) = self.players.remove(&want) else { continue };
            let frame = player.shared.lock().ok().and_then(|s| s.frame.clone());
            if let (Some(frame), Ok(mut marks)) = (frame, self.marks.lock()) {
                if let Some(m) = marks.get_mut(&want.path) {
                    m.frame = Some(frame);
                }
            }
        }
        for want in wants {
            if self.players.contains_key(&want) {
                continue;
            }
            // Back where it was, its last picture shown until the next is read.
            let frame = self.marks.lock().ok().and_then(|m| m.get(&want.path)?.frame.clone());
            let player = Player { shared: Arc::new(Mutex::new(Showing { frame, ..Showing::default() })), stop: Arc::default() };
            let (w, shared, stop, marks, fps) = (want.clone(), player.shared.clone(), player.stop.clone(), self.marks.clone(), self.fps.clone());
            let started = std::thread::Builder::new()
                .name("media".into())
                .spawn(move || run(&w, &shared, &stop, &Place { marks: &marks, key: &w.path }, &fps));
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
    match (path.strip_prefix("~/"), crate::config::home()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

fn extension(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_video(p: &Path) -> bool {
    VIDEOS.contains(&extension(p).as_str())
}

/// What folders are listed by: the file's name, letter case aside.
fn by_name(p: &Path) -> Option<String> {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase())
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
    files.sort_by_key(|p| by_name(p));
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

/// Where to go on from `mark` among the `items` the folder has now: the
/// round's order, the place in it and how far into that. A shuffled round goes
/// on in its order, less the files gone; a file gone gives way to the next.
/// None when there is nothing left of the round.
fn resume(mark: &Mark, items: &[PathBuf], shuffled: bool) -> Option<(Vec<PathBuf>, usize, f64)> {
    let at = |order: &[PathBuf], i: usize| (order.get(i) == Some(&mark.item)).then_some(mark.at).unwrap_or(0.0);
    if !shuffled || mark.order.is_empty() {
        let i = items.partition_point(|p| by_name(p) < by_name(&mark.item));
        return (i < items.len()).then(|| (items.to_vec(), i, at(items, i)));
    }
    let there: HashSet<&PathBuf> = items.iter().collect();
    let k = mark.order.iter().position(|p| *p == mark.item)?;
    let order: Vec<PathBuf> = mark.order.iter().filter(|p| there.contains(p)).cloned().collect();
    let i = mark.order[..k].iter().filter(|p| there.contains(p)).count();
    (i < order.len()).then(|| (order.clone(), i, at(&order, i)))
}

/// One widget's thread: shows each picture for its seconds and plays each
/// video to its end, then starts over, reading the folder again. It starts
/// where its mark says, and keeps the mark up to date.
fn run(want: &Want, shared: &Mutex<Showing>, stop: &AtomicBool, place: &Place, fps: &AtomicU32) {
    if want.path.is_empty() {
        trouble(shared, Problem::NotChosen);
        return;
    }
    let path = expand(&want.path);
    let mut shuffle = Shuffle::new();
    let mut mark = place.get();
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
        let (items, first, mut at) = match mark.take().and_then(|m| resume(&m, items, want.shuffle)) {
            Some(went_on) => went_on,
            None => {
                if want.shuffle {
                    shuffle.apply(items);
                }
                (std::mem::take(items), 0, 0.0)
            }
        };
        let order: &[PathBuf] = if want.shuffle { &items } else { &[] };
        let alone = items.len() == 1;
        let (mut shown, mut unsupported) = (first > 0, false);
        for item in &items[first..] {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // How far into it: where the mark said, for the first; from the start for the rest.
            let from = std::mem::take(&mut at);
            place.item(order, item, from);
            if is_video(item) {
                current = None;
                match play(item, want, alone, from, place, shared, stop, fps) {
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
        let (_, (data, w, h)) = crate::platform::Video::open(item, want.size, want.fit.inside(), 0.0)?.next(0.0)?;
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

/// Plays a video as macOS reads it, from `from` seconds into it, at the
/// widget's speed, `fps` frames a second at most; over and over if it is all
/// there is. None if macOS cannot read it; else whether any frame was shown.
#[allow(clippy::too_many_arguments)]
fn play(
    file: &Path,
    want: &Want,
    again: bool,
    from: f64,
    place: &Place,
    shared: &Mutex<Showing>,
    stop: &AtomicBool,
    fps: &AtomicU32,
) -> Option<bool> {
    let open = |from: f64| crate::platform::Video::open(file, want.size, want.fit.inside(), from);
    let mut video = open(from)?;
    let speed = want.speed.times();
    let mut frames = 0u64;
    // When the video was `origin` seconds in, and the time of the next frame wanted.
    let (mut start, mut origin, mut next) = (Instant::now(), from, from);
    while !stop.load(Ordering::Relaxed) {
        let Some((at, (data, w, h))) = video.next(next) else {
            // The end: again from the start, if it is all there is.
            match (again && (frames > 0 || origin > 0.0)).then(|| open(0.0)).flatten() {
                Some(v) => {
                    video = v;
                    (start, origin, next) = (Instant::now(), 0.0, 0.0);
                    continue;
                }
                None => break,
            }
        };
        if !wait_until(start + Duration::from_secs_f64(((at - origin) / speed).max(0.0)), stop) {
            break;
        }
        let Some(frame) = IntSize::from_wh(w, h).and_then(|s| Pixmap::from_vec(data, s)) else { break };
        show(shared, frame, frames == 0);
        if frames == 0 {
            moving(shared, true);
        }
        place.at(at);
        frames += 1;
        // The next frame a step on (the video's seconds from one frame shown to
        // the next); behind (a slow decoder), the one due now.
        let step = speed / fps.load(Ordering::Relaxed).max(1) as f64;
        next = (at + step).max(origin + start.elapsed().as_secs_f64() * speed) - 0.001;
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
    fn a_player_goes_on_where_it_was() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let mark = |order: &[&str], item: &str, at: f64| Mark { order: paths(order), item: item.into(), at, frame: None };
        let by_name = paths(&["/m/a.jpg", "/m/b.mov", "/m/c.jpg", "/m/d.mov"]);
        // By name: at the video, as far into it as it was.
        assert_eq!(resume(&mark(&[], "/m/b.mov", 12.5), &by_name, false), Some((by_name.clone(), 1, 12.5)));
        // The video gone: the one after it by name, from its start.
        let without_b = paths(&["/m/a.jpg", "/m/c.jpg", "/m/d.mov"]);
        assert_eq!(resume(&mark(&[], "/m/b.mov", 12.5), &without_b, false), Some((without_b.clone(), 1, 0.0)));
        // The last one gone: nothing left of the round.
        assert_eq!(resume(&mark(&[], "/m/e.jpg", 0.0), &by_name, false), None);
        // Shuffled: the round goes on in its order, less the files gone.
        let round = ["/m/d.mov", "/m/a.jpg", "/m/b.mov", "/m/c.jpg"];
        assert_eq!(resume(&mark(&round, "/m/b.mov", 3.0), &by_name, true), Some((paths(&round), 2, 3.0)));
        assert_eq!(
            resume(&mark(&round, "/m/b.mov", 3.0), &without_b, true),
            Some((paths(&["/m/d.mov", "/m/a.jpg", "/m/c.jpg"]), 2, 0.0))
        );
        assert_eq!(resume(&mark(&round, "/m/c.jpg", 0.0), &paths(&["/m/a.jpg"]), true), None);
        // Shuffled since: by name, from the same file.
        assert_eq!(resume(&mark(&[], "/m/c.jpg", 0.0), &by_name, true), Some((by_name.clone(), 2, 0.0)));
    }

    #[test]
    fn marks_follow_the_player() {
        let marks = Marks::default();
        let place = Place { marks: &marks, key: "~/Movies" };
        assert!(place.get().is_none());
        place.item(&[], Path::new("/m/a.mov"), 0.0);
        place.at(42.0);
        let m = place.get().unwrap();
        assert_eq!((m.item, m.at), (PathBuf::from("/m/a.mov"), 42.0));
        // Other paths have marks of their own.
        assert!(Place { marks: &marks, key: "~/Pictures" }.get().is_none());
    }

    #[test]
    fn home_is_expanded() {
        let home = crate::config::home().unwrap();
        assert_eq!(expand("~/Pictures"), home.join("Pictures"));
        assert_eq!(expand("/tmp/x"), PathBuf::from("/tmp/x"));
    }

    /// Reads every file of the folder FLEETSTRIP_TEST_MEDIA, if that is set:
    /// each is to be wider than high, and red, green, blue and yellow in its
    /// quarters once upright. For kinds of files that cannot be made here.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn files_made_for_it_are_read_upright() {
        let Some(dir) = std::env::var_os("FLEETSTRIP_TEST_MEDIA") else { return };
        for file in list(Path::new(&dir)).unwrap() {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let started = Instant::now();
            let (frames, first) = if is_video(&file) {
                let Some(mut video) = crate::platform::Video::open(&file, (640, 360), false, 0.0) else {
                    println!("{name}: cannot be read here");
                    continue;
                };
                let first = video.next(0.0);
                let mut frames = 1;
                while video.next(0.0).is_some() {
                    frames += 1;
                }
                // From the middle on.
                let (at, _) = crate::platform::Video::open(&file, (640, 360), false, 1.0).unwrap().next(1.0).unwrap();
                assert!((1.0..1.2).contains(&at), "{name}: {at}");
                (frames, first.map(|f| f.1))
            } else {
                (1, crate::platform::decode_image(&file, 640))
            };
            let took = started.elapsed().as_secs_f64() * 1000.0 / frames as f64;
            let Some((data, w, h)) = first else {
                println!("{name}: cannot be read here");
                continue;
            };
            let at = |x: u32, y: u32| [0, 1, 2].map(|i| data[((y * w + x) * 4 + i) as usize]);
            let quarters = [at(w / 4, h / 4), at(w * 3 / 4, h / 4), at(w / 4, h * 3 / 4), at(w * 3 / 4, h * 3 / 4)];
            println!("{name}: {w} x {h}, {frames} frames, {took:.1} ms each, {quarters:?}");
            for (q, wanted) in quarters.iter().zip([[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]]) {
                assert!(q.iter().zip(wanted).all(|(a, b): (&u8, u8)| a.abs_diff(b) < 70), "{name}: {quarters:?}");
            }
            assert!(w > h, "{name}");
            // To its very edges, without a line of another colour.
            assert!(at(0, h - 1)[2] > 150 && at(w - 1, 0)[1] > 150, "{name}: {:?} {:?}", at(0, h - 1), at(w - 1, 0));
        }
    }
}
