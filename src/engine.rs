//! Once a second, on the full second: read, draw, send. Runs on its own thread.
//! Draws the panel's picture and, while it is shown, the floating window's:
//! the desktop chosen, or its fallback while no machine answers.

use crate::claude::{self, Session};
use crate::claude_tokens;
use crate::claude_usage;
use crate::codex;
use crate::media;
use crate::desktop::{self, Desktop};
use crate::config::{Appearance, DisplayChange, DisplaySettings, FontSettings, Language, Orientation, PANEL_SIZE, ReplySettings, Store, WindowKind, WindowSettings};
use crate::feeds::{air, stocks, weather};
use crate::fleet::{Fleet, ssh};
use crate::floating;
use crate::i18n::{Lang, Strings};
use crate::layout::{self, Board, DEFAULT_SYMBOLS, Placed, Widget};
use crate::metrics::{History, Sampler};
use crate::output;
use crate::panel::models::{Encoding, Identity, Pace};
use crate::panel::{self, Found, MAX_JPEG, Panel, PanelError};
use crate::platform;
use crate::render::Canvas;
use crate::screens::{self, EditView};
use crate::theme::{Mode, Theme};
use crate::timefmt::LocalTime;
use crate::widgets::Data;
use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelState {
    Searching,
    Connected,
    Problem(PanelError),
}

/// What there is to say about the panel: how it is and, when it is connected,
/// its name and serial number where it gives them.
pub fn panel_info(t: &Strings, panel: &PanelState, identity: Option<&Identity>) -> Vec<String> {
    let state = match panel {
        PanelState::Connected => t.panel_connected.to_string(),
        PanelState::Searching => t.panel_searching.to_string(),
        PanelState::Problem(e) => e.localized(t),
    };
    let known = identity.filter(|_| *panel == PanelState::Connected);
    let name = known.map(|id| id.name());
    let serial = known.and_then(|id| id.serial.as_deref()).map(t.panel_serial);
    [Some(state), name, serial].into_iter().flatten().collect()
}

/// What the menu and the settings window show. Sent whenever it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub panel: PanelState,
    /// The panel connected, as it named itself.
    pub panel_identity: Option<Identity>,
    /// The panels plugged in, each by its ID and name, and the ID of the one in use or wanted.
    pub panels: Vec<(String, String)>,
    pub panel_id: Option<String>,
    /// The panel's picture as it is mounted, and lying down, as the floating window shows it.
    pub board: Board,
    pub strip: Board,
    /// The pictures whose layouts can be edited, each with its size in pixels:
    /// those of the panels known, the one in use first, and the square.
    pub boards: Vec<(Board, (u32, u32))>,
    /// (online, total) once the machines have been tried; (0, 0) when none are listed.
    pub fleet: Option<(usize, usize)>,
    pub orientation: Orientation,
    pub rotate_180: bool,
    /// The panel's brightness in percent.
    pub brightness: u32,
    pub language: Language,
    pub appearance: Appearance,
    pub font: FontSettings,
    /// The language in use, with `Language::Auto` resolved.
    pub lang: Lang,
    pub window: WindowSettings,
    /// The last of the floating window's own changes of size that `window` includes, by its number.
    pub window_resize: u64,
    /// The desktops by name, the one chosen, and the one shown: another while it falls back.
    pub desktops: Vec<String>,
    pub desktop: usize,
    pub showing: usize,
    /// The machines of the fleet, by the names they are shown with.
    pub units: Vec<String>,
    pub claude: ReplySettings,
    /// Minutes each desktop shows before the next one's turn, 0 for never; and which take turns, in order.
    pub rotation: u32,
    pub rotating: Vec<bool>,
    /// Which desktops are FleetStrip's own, which cannot be deleted.
    pub builtin: Vec<bool>,
    pub codex: ReplySettings,
}

/// Claude Code sessions or Codex threads that just replied, and what to do about it besides the widget.
pub struct Replies {
    pub sessions: Vec<Session>,
    /// Whether they are Codex's.
    pub codex: bool,
    pub notify: bool,
    pub sound: bool,
}

/// A picture for the floating window: premultiplied RGBA, opaque, with the
/// theme it is drawn in, for the window's border and its close button.
pub struct Frame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub theme: &'static Theme,
}

/// Which desktop to choose: one by its place, or the one so many steps on from the one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    To(usize),
    By(i32),
}

enum Command {
    Calibrate(Duration),
    /// The panel to use, by its ID.
    Panel(String),
    Orientation(Orientation),
    Rotate(bool),
    /// The panel's brightness in percent, shown at once.
    Brightness(u32),
    Language(Language),
    Appearance(Appearance),
    Font(FontSettings),
    Window(WindowKind),
    WindowSize(u32),
    /// The window took this size itself, dragged by its corner, and the number of that change.
    WindowResized(u32, u64),
    WindowEditSize(u32),
    /// How opaque the floating window is, in percent.
    WindowOpacity(u32),
    WindowMoved((i32, i32)),
    /// Pixels per point of the screen the floating window is on.
    Backing(f64),
    /// The layout being edited, shown in the floating window at this fraction of its size; None when done.
    Edit(Option<(EditView, f64)>),
    /// The desktops as edited, and which of them is chosen.
    Desktops(Vec<Desktop>, usize),
    /// Another desktop chosen from the menu, or by a swipe.
    Switch(Move),
    /// A click on the floating window, at this point of its picture.
    Click((f64, f64)),
    Claude(ReplySettings),
    Codex(ReplySettings),
    /// Minutes each desktop shows before the next one's turn; 0 for never.
    Rotation(u32),
    /// Whether the desktop at this place takes its turn.
    Rotating(usize, bool),
    /// A new name for the desktop at this place.
    RenameDesktop(usize, String),
    /// Moves the desktop at this place one place earlier (-1) or later (1).
    MoveDesktop(usize, i32),
    /// Deletes the desktop at this place, unless it is one of FleetStrip's own.
    DeleteDesktop(usize),
    Stop,
}

pub struct Engine {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `on_status` hears what the menu and the settings window show; `on_frame` gets the floating
    /// window's pictures; `on_reply` hears of Claude Code sessions and Codex threads that replied.
    pub fn start(
        on_status: impl Fn(Status) + Send + 'static,
        on_frame: impl Fn(Frame) + Send + 'static,
        on_reply: impl Fn(Replies) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                let mut w = Worker::new(Box::new(on_frame), Box::new(on_reply));
                let mut last: Option<Status> = None;
                let mut report = |w: &Worker| {
                    let s = w.status();
                    if last.as_ref() != Some(&s) {
                        on_status(s.clone());
                        last = Some(s);
                    }
                };
                loop {
                    // Sleep until just after the next full second, so the clock turns on time.
                    let deadline = Instant::now() + until_next_second();
                    loop {
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        // While a picture moves, pictures between the seconds too.
                        let wake = if w.repaint {
                            now
                        } else if w.frame_gap().is_some() {
                            deadline.min(w.next_frame.max(now))
                        } else {
                            deadline
                        };
                        let redraw = match rx.recv_timeout(wake - now) {
                            Ok(Command::Calibrate(d)) => {
                                w.calibrate_until = Some(Instant::now() + d);
                                true
                            }
                            Ok(Command::Panel(id)) => {
                                w.change(|s| s.display.panel = id);
                                w.next_look = Instant::now();
                                // Connected to at once rather than on the next second.
                                w.repaint = true;
                                false
                            }
                            Ok(Command::Orientation(o)) => w.change_display(DisplayChange::Orientation(o)),
                            Ok(Command::Rotate(on)) => w.change_display(DisplayChange::Rotate(on)),
                            Ok(Command::Brightness(b)) => {
                                // Sent once the commands waiting are read: a slider dragged sends many.
                                w.repaint |= w.change_display(DisplayChange::Brightness(b));
                                false
                            }
                            Ok(Command::Language(l)) => w.change(|s| s.language = l),
                            Ok(Command::Appearance(a)) => w.change(|s| s.appearance = a),
                            Ok(Command::Font(f)) => w.change(|s| s.font = f),
                            Ok(Command::Window(k)) => w.change(|s| s.window.choose(k)),
                            Ok(Command::WindowSize(n)) => w.change(|s| s.window.size = n),
                            Ok(Command::WindowResized(n, number)) => {
                                w.window_resize = number;
                                w.change(|s| s.window.size = n)
                            }
                            Ok(Command::WindowEditSize(n)) => {
                                w.change(|s| s.window.edit_size = Some(n));
                                false
                            }
                            Ok(Command::WindowOpacity(n)) => {
                                w.change(|s| s.window.opacity = n);
                                false
                            }
                            Ok(Command::WindowMoved(p)) => {
                                w.change(|s| s.window.position = Some(p));
                                false
                            }
                            Ok(Command::Backing(b)) => {
                                w.backing = b;
                                true
                            }
                            Ok(Command::Edit(e)) => {
                                w.edit_slide.next(w.edit.as_ref().map(|(v, _)| v), e.as_ref().map(|(v, _)| v), Instant::now());
                                w.edit = e;
                                w.note_switch();
                                w.want_feeds();
                                true
                            }
                            Ok(Command::Desktops(list, current)) => {
                                let name = list.get(current).map(|d| d.name.clone()).unwrap_or_default();
                                w.change(|s| {
                                    *s.desktops_mut() = list;
                                    s.current_desktop = name;
                                });
                                true
                            }
                            Ok(Command::Switch(m)) => {
                                w.switch(m);
                                true
                            }
                            Ok(Command::Rotation(minutes)) => {
                                w.change(|s| s.rotation.minutes = minutes);
                                w.next_turn = Instant::now() + w.turn_time();
                                false
                            }
                            Ok(Command::Rotating(i, on)) => {
                                w.change(|s| {
                                    if let Some(d) = s.desktops_mut().get_mut(i) {
                                        d.rotate = on;
                                    }
                                });
                                false
                            }
                            Ok(Command::RenameDesktop(i, name)) => {
                                w.rename_desktop(i, &name);
                                false
                            }
                            Ok(Command::MoveDesktop(i, by)) => {
                                w.move_desktop(i, by);
                                false
                            }
                            Ok(Command::DeleteDesktop(i)) => {
                                w.delete_desktop(i);
                                true
                            }
                            Ok(Command::Click(point)) => w.click(point),
                            Ok(Command::Claude(c)) => {
                                w.change(|s| s.claude = c);
                                w.want_feeds();
                                false
                            }
                            Ok(Command::Codex(c)) => {
                                w.change(|s| s.codex = c);
                                w.want_feeds();
                                false
                            }
                            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {
                                w.frame();
                                report(&w);
                                continue;
                            }
                            Err(RecvTimeoutError::Timeout) => break,
                        };
                        // The window answers a click at once rather than on the next second.
                        if redraw {
                            w.draw_window();
                        }
                        report(&w);
                    }
                    w.tick();
                    report(&w);
                }
            })
            .expect("start engine thread");
        Self { tx, thread: Some(thread) }
    }

    pub fn calibrate(&self, seconds: u64) {
        let _ = self.tx.send(Command::Calibrate(Duration::from_secs(seconds)));
    }

    pub fn use_panel(&self, id: String) {
        let _ = self.tx.send(Command::Panel(id));
    }

    pub fn set_orientation(&self, orientation: Orientation) {
        let _ = self.tx.send(Command::Orientation(orientation));
    }

    pub fn set_rotate(&self, on: bool) {
        let _ = self.tx.send(Command::Rotate(on));
    }

    pub fn set_brightness(&self, percent: u32) {
        let _ = self.tx.send(Command::Brightness(percent));
    }

    pub fn set_language(&self, language: Language) {
        let _ = self.tx.send(Command::Language(language));
    }

    pub fn set_appearance(&self, appearance: Appearance) {
        let _ = self.tx.send(Command::Appearance(appearance));
    }

    pub fn set_font(&self, font: FontSettings) {
        let _ = self.tx.send(Command::Font(font));
    }

    /// How many minutes each desktop shows before the next one's turn; 0 for never.
    pub fn set_rotation(&self, minutes: u32) {
        let _ = self.tx.send(Command::Rotation(minutes));
    }

    /// Whether the desktop at `index` takes its turn.
    pub fn set_rotating(&self, index: usize, on: bool) {
        let _ = self.tx.send(Command::Rotating(index, on));
    }

    /// Renames the desktop at `index`, as the editor does: a name another has gets a number.
    pub fn rename_desktop(&self, index: usize, name: String) {
        let _ = self.tx.send(Command::RenameDesktop(index, name));
    }

    /// Moves the desktop at `index` one place earlier (`by` < 0) or later.
    pub fn move_desktop(&self, index: usize, by: i32) {
        let _ = self.tx.send(Command::MoveDesktop(index, by));
    }

    /// Deletes the desktop at `index`, unless it is one of FleetStrip's own.
    pub fn delete_desktop(&self, index: usize) {
        let _ = self.tx.send(Command::DeleteDesktop(index));
    }

    pub fn set_window(&self, kind: WindowKind) {
        let _ = self.tx.send(Command::Window(kind));
    }

    pub fn set_window_size(&self, percent: u32) {
        let _ = self.tx.send(Command::WindowSize(percent));
    }

    /// The window already has this size, and `number` counts its changes of size: the status
    /// says up to which one it includes, so that an older one does not undo it.
    pub fn window_resized(&self, percent: u32, number: u64) {
        let _ = self.tx.send(Command::WindowResized(percent, number));
    }

    /// Remembers the size a layout is edited at, for the next time.
    pub fn set_window_edit_size(&self, percent: u32) {
        let _ = self.tx.send(Command::WindowEditSize(percent));
    }

    pub fn set_window_opacity(&self, percent: u32) {
        let _ = self.tx.send(Command::WindowOpacity(percent));
    }

    /// Remembers where the floating window was left.
    pub fn window_moved(&self, position: (i32, i32)) {
        let _ = self.tx.send(Command::WindowMoved(position));
    }

    pub fn set_backing_scale(&self, scale: f64) {
        let _ = self.tx.send(Command::Backing(scale));
    }

    /// Shows a layout being edited in the floating window, drawn at `fraction`
    /// of the picture's size; None to show the window as the settings say.
    pub fn edit(&self, view: Option<(EditView, f64)>) {
        let _ = self.tx.send(Command::Edit(view));
    }

    /// A click on the floating window, at this point of its picture (fractions from its top left).
    pub fn click(&self, point: (f64, f64)) {
        let _ = self.tx.send(Command::Click(point));
    }

    pub fn set_claude(&self, settings: ReplySettings) {
        let _ = self.tx.send(Command::Claude(settings));
    }

    pub fn set_codex(&self, settings: ReplySettings) {
        let _ = self.tx.send(Command::Codex(settings));
    }

    /// Keeps the desktops as edited, with the one at `current` chosen.
    pub fn set_desktops(&self, desktops: Vec<Desktop>, current: usize) {
        let _ = self.tx.send(Command::Desktops(desktops, current));
    }

    /// Chooses another desktop.
    pub fn switch(&self, m: Move) {
        let _ = self.tx.send(Command::Switch(m));
    }

    /// Stops the thread and releases the panel.
    /// Stops the engine from another thread, and returns once it has.
    pub fn stopper(&self) -> impl FnOnce() + Send + use<> {
        let tx = self.tx.clone();
        // Nobody takes commands any more once its thread is at its end.
        move || {
            while tx.send(Command::Stop).is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    pub fn stop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The time between pictures while only the wave through a working Claude Code
/// session's words moves: five a second, which it is smooth enough at.
const WAVE_FRAME: Duration = Duration::from_millis(200);
/// About how long it takes to encode a picture that moves.
const ENCODING: Duration = Duration::from_millis(4);
/// How often it is looked which panels are plugged in.
const LOOK: Duration = Duration::from_secs(5);
/// How long the picture of a desktop left takes to go as the new one comes in.
const SLIDE: Duration = Duration::from_millis(700);
/// The time between pictures while widgets of the layout being edited slide:
/// they show in the floating window only, which keeps up with 60 a second.
const EDIT_FRAME: Duration = Duration::from_millis(16);
/// How long the new desktop's name shows, the last part fading out.
const TOAST: Duration = Duration::from_millis(1600);
const TOAST_FADE: Duration = Duration::from_millis(400);
/// How long what a desktop's widgets need is read on after it is left, so
/// that going back to it finds the weather and quotes ready.
const LINGER: Duration = Duration::from_secs(300);
/// Seconds after starting in which a change of desktop is not announced: the
/// fleet first answers then.
const SETTLING: u64 = 10;

fn until_next_second() -> Duration {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_millis()).unwrap_or(0);
    Duration::from_millis((1000 - ms as u64) + 10)
}

/// The pictures on show: the panel's, while a panel is connected (`panel`),
/// and the floating window's, while it is open: `strip` or the square.
fn on_show(panel: Option<Board>, window: WindowKind, strip: Board) -> Vec<Board> {
    let mut shown: Vec<Board> = panel.into_iter().collect();
    let board = match window {
        WindowKind::Off => return shown,
        WindowKind::Strip => strip,
        WindowKind::Square => Board::Square,
    };
    if !shown.contains(&board) {
        shown.push(board);
    }
    shown
}

struct Worker {
    store: Store,
    machines: ssh::Client,
    sampler: Sampler,
    canvas: Result<Canvas, String>,
    panel: Option<Panel>,
    state: PanelState,
    /// The panels plugged in, as last looked at, and when to look again.
    found: Vec<Found>,
    next_look: Instant,
    /// The ID of the panel connected, or last connected, whose settings and shape hold.
    in_use: Option<String>,
    /// When the last second was drawn, by the clock that stops while the computer sleeps and the one that does not.
    last_tick: (Instant, SystemTime),
    calibrate_until: Option<Instant>,
    history: HashMap<String, History>,
    /// Tokens the fleet's LLM servers generate per second, over five minutes.
    llm_history: History,
    /// The machines as last read, for pictures drawn between seconds.
    machines_now: Option<Fleet>,
    fleet_shown: Option<bool>,
    fleet: Option<(usize, usize)>,
    /// The floating window's canvas, with the picture and scale it was made for.
    window: Option<((Board, u32), Canvas)>,
    backing: f64,
    /// The layout being edited, and the fraction of its size the window shows it at.
    edit: Option<(EditView, f64)>,
    /// Its widgets sliding to other cells.
    edit_slide: screens::Slide,
    /// The desktops, as the settings have them.
    desktops: Vec<Desktop>,
    /// Whether machines of the fleet answer, so a desktop shows rather than its fallback.
    fleet_answers: bool,
    /// The desktop and the pictures on show when the feeds were last chosen.
    shown: (usize, Vec<Board>),
    /// The widgets on show then.
    shown_widgets: Vec<Widget>,
    /// The widgets of desktops left, whose weather, quotes and the like are
    /// read on until then.
    lingering: Vec<(Instant, Vec<Widget>)>,
    /// The name of the desktop shown, to notice when another is.
    showing_name: Option<String>,
    /// When another desktop came on show: the old picture slides out, the new
    /// one in, and the new one's name shows.
    switched: Option<Instant>,
    /// Which way pictures slide when another desktop comes on show: 1 for the
    /// new one coming in from the right, -1 from the left; and the way asked
    /// for by the switch under way.
    slide: i32,
    slide_asked: Option<i32>,
    /// When the next desktop's turn comes, while desktops take turns.
    next_turn: Instant,
    /// Whether the screen was locked when last looked at, while desktops take turns.
    locked: bool,
    /// Whether a widget drawn last is on its way, such as a page turning, and wants pictures between the seconds.
    widgets_moving: std::cell::Cell<bool>,
    weather: weather::Client,
    stocks: stocks::Client,
    air: air::Client,
    weather_now: weather::Book,
    air_now: air::Book,
    quotes_now: stocks::Book,
    fahrenheit: bool,
    /// The day weeks start on, as the system's region has it.
    week_start: u32,
    claude: claude::Tracker,
    /// Whether anything shows or tells of Claude Code sessions, so they are read.
    claude_wanted: bool,
    usage: claude_usage::Watcher,
    /// Whether a widget shows the Claude plan's usage, so it is read.
    usage_wanted: bool,
    tokens: claude_tokens::Counter,
    tokens_now: Option<std::sync::Arc<claude_tokens::Stats>>,
    /// The same of Codex.
    codex: codex::Threads,
    codex_wanted: bool,
    codex_usage: crate::codex_usage::Watcher,
    codex_usage_wanted: bool,
    codex_tokens: claude_tokens::Counter,
    codex_tokens_now: Option<std::sync::Arc<claude_tokens::Stats>>,
    media: media::Client,
    media_now: media::Book,
    zones: crate::zones::Client,
    /// The places clocks on show tell the time of, "" for this Mac.
    zone_places: Vec<String>,
    zones_now: crate::zones::Book,
    /// When the next picture between the seconds is due, while one moves.
    next_frame: Instant,
    /// The panel's picture is to be sent again at once, as soon as no command waits.
    repaint: bool,
    /// The number of the last change of size the floating window made itself.
    window_resize: u64,
    on_reply: Box<dyn Fn(Replies) + Send>,
    on_frame: Box<dyn Fn(Frame) + Send>,
    lang: Lang,
    system_dark: bool,
    ticks: u64,
    /// For checking: every picture sent is also written to this file.
    dump: Option<std::path::PathBuf>,
    timing: bool,
}

impl Worker {
    fn new(on_frame: Box<dyn Fn(Frame) + Send>, on_reply: Box<dyn Fn(Replies) + Send>) -> Self {
        let store = Store::open();
        let machines = ssh::Client::new();
        machines.set(&store.current.machines);
        let canvas = Err("not made yet".into());
        let lang = store.current.language.resolve();
        let mut w = Self {
            store,
            machines,
            sampler: Sampler::new(),
            canvas,
            panel: None,
            state: PanelState::Searching,
            found: Vec::new(),
            next_look: Instant::now(),
            in_use: None,
            last_tick: (Instant::now(), SystemTime::now()),
            calibrate_until: None,
            history: HashMap::new(),
            llm_history: History::new(300),
            machines_now: None,
            fleet_shown: None,
            fleet: None,
            window: None,
            // Most Macs have a Retina screen; the window says otherwise once it is up.
            backing: 2.0,
            edit: None,
            edit_slide: screens::Slide::default(),
            desktops: Vec::new(),
            fleet_answers: false,
            shown: (0, Vec::new()),
            shown_widgets: Vec::new(),
            lingering: Vec::new(),
            showing_name: None,
            switched: None,
            slide: 1,
            slide_asked: None,
            next_turn: Instant::now(),
            locked: false,
            widgets_moving: std::cell::Cell::new(false),
            weather: weather::Client::new(),
            stocks: stocks::Client::new(),
            air: air::Client::new(),
            weather_now: weather::Book::new(),
            air_now: air::Book::new(),
            quotes_now: stocks::Book::new(),
            fahrenheit: false,
            week_start: platform::first_weekday(),
            claude: claude::Tracker::new(),
            claude_wanted: false,
            usage: claude_usage::Watcher::new(),
            usage_wanted: false,
            tokens: claude_tokens::Counter::new(),
            tokens_now: None,
            codex: codex::Threads::new(),
            codex_wanted: false,
            codex_usage: crate::codex_usage::Watcher::new(),
            codex_usage_wanted: false,
            codex_tokens: claude_tokens::Counter::with("codex-tokens", crate::codex_tokens::scan),
            codex_tokens_now: None,
            media: media::Client::new(),
            media_now: media::Book::new(),
            zones: crate::zones::Client::new(),
            zone_places: Vec::new(),
            zones_now: crate::zones::Book::new(),
            next_frame: Instant::now(),
            repaint: false,
            window_resize: 0,
            on_reply,
            on_frame,
            lang,
            system_dark: platform::system_dark(),
            ticks: 0,
            dump: std::env::var_os("FLEETSTRIP_DUMP").map(Into::into),
            timing: std::env::var_os("FLEETSTRIP_TIMING").is_some(),
        };
        // Layouts of an earlier version move into the desktops, written once.
        if w.store.current.has_old_layouts() {
            w.store.current.desktops_mut();
            if let Err(e) = w.store.save() {
                eprintln!("FleetStrip: settings not saved: {e}");
            }
        }
        // Until a panel is connected, the picture is that of the one chosen, or the first known.
        let s = &w.store.current;
        w.in_use = s.panel(&s.display.panel).or(s.panels.first()).map(|p| p.id.clone());
        w.desktops = w.store.current.desktops();
        w.media.set_fps(w.video_fps());
        w.fit_canvas();
        w.fahrenheit = w.store.current.weather.unit.fahrenheit();
        w.note_switch();
        w.want_feeds();
        w
    }

    /// The desktop chosen.
    fn current(&self) -> usize {
        desktop::find(&self.desktops, &self.store.current.current_desktop)
    }

    /// The desktop shown: the one chosen, or its fallback while no machine
    /// answers; always the one chosen while a layout is edited.
    fn showing(&self) -> usize {
        if self.edit.is_some() {
            return self.current();
        }
        desktop::shown(&self.desktops, self.current(), self.fleet_answers)
    }

    fn shown_layouts(&self) -> (usize, Vec<Board>) {
        let panel = self.panel.is_some().then(|| self.panel_board());
        let window = if floating::supported() { self.store.current.window.show } else { WindowKind::Off };
        (self.showing(), on_show(panel, window, self.strip_board()))
    }

    /// Chooses another desktop. Returns true if the choice changed.
    fn switch(&mut self, m: Move) -> bool {
        if self.desktops.is_empty() {
            return false;
        }
        let to = match m {
            Move::To(i) => i.min(self.desktops.len() - 1),
            Move::By(by) => {
                // A step to the next desktop comes in from the right, to the one before from the left, also round the end.
                self.slide_asked = Some(by.signum());
                desktop::step(&self.desktops, self.showing(), by, self.fleet_answers)
            }
        };
        let name = self.desktops[to].name.clone();
        let changed = self.change(|s| {
            s.desktops_mut();
            s.current_desktop = name;
        });
        self.slide_asked = None;
        changed
    }

    /// How long each desktop shows while desktops take turns, or a long time when they do not.
    fn turn_time(&self) -> Duration {
        match self.store.current.rotation.minutes {
            0 => Duration::from_secs(365 * 86_400),
            m => Duration::from_secs(m as u64 * 60),
        }
    }

    /// Brings on the next desktop when its turn comes: not while a layout is
    /// edited, nor while the one chosen does not take turns, nor while the
    /// screen is locked.
    fn take_turns(&mut self) {
        let now = Instant::now();
        let turn = self.turn_time();
        // Turns made shorter in the settings file come sooner.
        self.next_turn = self.next_turn.min(now + turn);
        if self.store.current.rotation.minutes == 0 || self.edit.is_some() {
            return;
        }
        let locked = platform::screen_locked();
        if locked != self.locked {
            eprintln!("FleetStrip: the screen is {}", if locked { "locked; no desktop takes its turn" } else { "unlocked" });
            self.locked = locked;
        }
        if !turn_comes(&mut self.next_turn, now, turn, locked) {
            return;
        }
        if let Some(to) = desktop::next_turn(&self.desktops, self.current(), self.fleet_answers) {
            self.slide_asked = Some(1);
            self.switch(Move::To(to));
        }
    }

    /// Renames the desktop at `index`. That is no other desktop coming on show:
    /// nothing slides, and no name shows.
    fn rename_desktop(&mut self, index: usize, name: &str) {
        let mut list = self.desktops.clone();
        let Some(old) = list.get(index).map(|d| d.name.clone()) else { return };
        if !desktop::rename(&mut list, index, name) {
            return;
        }
        if self.showing_name.as_ref() == Some(&old) {
            self.showing_name = Some(list[index].name.clone());
        }
        let current = list.get(self.current()).map(|d| d.name.clone()).unwrap_or_default();
        self.change(|s| {
            *s.desktops_mut() = list;
            s.current_desktop = current;
        });
    }

    /// Deletes the desktop at `index`, unless it is one of FleetStrip's own.
    /// The one chosen stays chosen; if it is this one, the one after it is.
    fn delete_desktop(&mut self, index: usize) {
        if !desktop::deletable(&self.desktops, index) {
            return;
        }
        let mut list = self.desktops.clone();
        let here = self.current();
        let kept = (here != index).then(|| list[here].name.clone());
        let next = desktop::remove(&mut list, index);
        let current = kept.unwrap_or_else(|| list[next].name.clone());
        self.change(|s| {
            *s.desktops_mut() = list;
            s.current_desktop = current;
        });
    }

    /// Moves the desktop at `index` one place earlier (`by` < 0) or later. The
    /// one chosen stays chosen, and the one shown on show.
    fn move_desktop(&mut self, index: usize, by: i32) {
        let mut list = self.desktops.clone();
        if desktop::shift(&mut list, index, by) == index {
            return;
        }
        let current = self.desktops.get(self.current()).map(|d| d.name.clone()).unwrap_or_default();
        self.change(|s| {
            *s.desktops_mut() = list;
            s.current_desktop = current;
        });
    }

    /// Notices another desktop on show: what the widgets of the one left need
    /// is read on for a while, and the old picture fades out under the new
    /// desktop's name. Not while a layout is edited, nor just after starting.
    fn note_switch(&mut self) {
        let name = self.desktops.get(self.showing()).map(|d| d.name.clone());
        if name == self.showing_name {
            return;
        }
        let first = self.showing_name.is_none();
        let before = self.showing_name.as_ref().and_then(|n| self.desktops.iter().position(|d| &d.name == n));
        self.showing_name = name;
        let now = Instant::now();
        // A desktop on show gets its full turn, however it came on.
        self.next_turn = now + self.turn_time();
        let asked = self.slide_asked.take();
        if first {
            return;
        }
        self.slide = asked.unwrap_or(match before {
            Some(b) if b > self.showing() => -1,
            _ => 1,
        });
        self.lingering.push((now + LINGER, self.shown_widgets.clone()));
        if self.edit.is_some() || self.ticks < SETTLING {
            return;
        }
        self.switched = Some(now);
        self.next_frame = now;
        if let Ok(c) = &mut self.canvas {
            c.hold();
        }
        if let Some((_, c)) = &mut self.window {
            c.hold();
        }
    }

    /// Reads what the layouts on show, the one being edited and those of
    /// desktops just left need, and nothing for widgets only in other layouts.
    fn want_feeds(&mut self) {
        self.shown = self.shown_layouts();
        let mut layouts: Vec<(Board, Vec<Placed>)> = match self.desktops.get(self.shown.0) {
            Some(d) => self.shown.1.iter().map(|&b| (b, d.get(b))).collect(),
            None => Vec::new(),
        };
        layouts.extend(self.edit.iter().map(|(v, _)| (v.board, v.items.clone())));
        self.shown_widgets = layouts.iter().flat_map(|(_, items)| items.iter().map(|p| p.widget.clone())).collect();
        let now = Instant::now();
        self.lingering.retain(|(until, _)| *until > now);
        let lingering = self.lingering.iter().flat_map(|(_, w)| w.iter().cloned());
        let widgets: Vec<Widget> = self.shown_widgets.iter().cloned().chain(lingering).collect();
        let (mut cities, mut symbols, mut places, mut airs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (c, x) = (self.store.current.claude, self.store.current.codex);
        self.claude_wanted = c.notify || c.sound;
        self.codex_wanted = x.notify || x.sound;
        (self.usage_wanted, self.codex_usage_wanted) = (false, false);
        let (mut tokens_wanted, mut codex_tokens_wanted) = (false, false);
        for w in widgets {
            match w {
                Widget::Claude => self.claude_wanted = true,
                // The sessions say when Claude is at work, and so when the usage changes.
                Widget::ClaudeUsage => (self.usage_wanted, self.claude_wanted) = (true, true),
                Widget::ClaudeTokens => tokens_wanted = true,
                Widget::Codex => self.codex_wanted = true,
                Widget::CodexUsage => (self.codex_usage_wanted, self.codex_wanted) = (true, true),
                Widget::CodexTokens => codex_tokens_wanted = true,
                // Sunrise and sunset come with the weather's forecast, and the sky's place.
                Widget::Weather { city, .. } | Widget::Sun { city } | Widget::Sky { city } => cities.push(city.trim().to_string()),
                Widget::AirQuality { city } => airs.push(city.trim().to_string()),
                Widget::Stocks { symbols: s } if s.is_empty() => symbols.extend(DEFAULT_SYMBOLS.iter().map(|s| s.to_string())),
                Widget::Stocks { symbols: s } => symbols.extend(s),
                Widget::AnalogClock { .. } | Widget::WorldClock { .. } => places.extend(w.places()),
                _ => {}
            }
        }
        places.sort();
        places.dedup();
        self.zone_places = places;
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.zones_now = self.zones.book(&self.zone_places, self.lang, unix);
        self.weather.set(cities, self.lang);
        self.air.set(airs, self.lang);
        self.stocks.set(symbols);
        self.tokens.set(tokens_wanted);
        self.codex_tokens.set(codex_tokens_wanted);
        // Pictures and videos, only on show, are read at the size their widget is drawn.
        let mut media = Vec::new();
        for (board, items) in &layouts {
            let scale = self.media_scale(*board);
            media.extend(layout::arrange(*board, items).into_iter().filter_map(|(p, r)| media::Want::of(&p.widget, r, scale)));
        }
        self.media.set(media);
    }

    /// The pixels per unit pictures and videos on `board` are read for: the
    /// panel's own, so that they are sharp there and quickly drawn. The floating
    /// window shows the same ones, at its size.
    fn media_scale(&self, board: Board) -> f32 {
        let (w, h) = self.panel_size();
        let pixels = if board.lying() { (w, h) } else { (h, w) };
        if board == Board::of(pixels.0, pixels.1) { Canvas::scale_for(board.size(), pixels) } else { 1.0 }
    }

    /// How the panel in use shows its picture.
    fn display(&self) -> DisplaySettings {
        self.store.current.display_of(self.in_use.as_deref())
    }

    /// The size in pixels, lying, of what the panel in use shows.
    fn panel_size(&self) -> (u32, u32) {
        match &self.panel {
            Some(p) => p.identity.picture(),
            None => self.in_use.as_ref().and_then(|id| self.store.current.panel(id)).map_or(PANEL_SIZE, |p| p.size()),
        }
    }

    /// The picture the panel shows, as it is mounted.
    fn panel_board(&self) -> Board {
        let (w, h) = mounted(self.panel_size(), self.display().orientation);
        Board::of(w, h)
    }

    /// The panel's picture lying down, which the floating window's strip shows.
    fn strip_board(&self) -> Board {
        let (w, h) = self.panel_size();
        Board::of(w, h)
    }

    /// Changes how the panel in use shows its picture. Returns true if that is a change.
    fn change_display(&mut self, change: DisplayChange) -> bool {
        let id = self.in_use.clone();
        self.change(|s| s.change_display(id.as_deref(), change))
    }

    /// The layout a picture shows now: the one being edited, if it is that one.
    fn items(&self, board: Board) -> Vec<Placed> {
        let showing = self.showing();
        match &self.edit {
            Some((v, _)) if v.board == board && v.desktop == showing => v.items.clone(),
            _ => self.desktops.get(showing).map(|d| d.get(board)).unwrap_or_default(),
        }
    }

    /// Makes the panel's canvas the shape the panel is mounted in, if it is not yet.
    fn fit_canvas(&mut self) {
        let pixels = mounted(self.panel_size(), self.display().orientation);
        if matches!(&self.canvas, Ok(c) if (c.pixmap.width(), c.pixmap.height()) == pixels) {
            return;
        }
        self.canvas = Canvas::sized(Board::of(pixels.0, pixels.1).size(), pixels);
        if let Err(e) = &self.canvas {
            eprintln!("FleetStrip: cannot draw: {e}");
        }
    }

    /// Changes a setting from the menu and writes the settings file. Returns true
    /// (the pictures change) unless the setting already had that value.
    fn change(&mut self, f: impl FnOnce(&mut crate::config::Settings)) -> bool {
        let before = self.store.current.clone();
        f(&mut self.store.current);
        if self.store.current == before {
            return false;
        }
        if let Err(e) = self.store.save() {
            eprintln!("FleetStrip: settings not saved: {e}");
        }
        self.settings_changed();
        true
    }

    fn settings_changed(&mut self) {
        self.media.set_fps(self.video_fps());
        self.machines.set(&self.store.current.machines);
        self.lang = self.store.current.language.resolve();
        self.fahrenheit = self.store.current.weather.unit.fahrenheit();
        self.desktops = self.store.current.desktops();
        self.fit_canvas();
        self.note_switch();
        self.want_feeds();
    }

    fn mode(&self) -> Mode {
        self.store.current.appearance.resolve(|| self.system_dark)
    }

    /// The pictures whose layouts can be edited, as `Status` has them.
    fn boards(&self) -> Vec<(Board, (u32, u32))> {
        let mut boards: Vec<(Board, (u32, u32))> = Vec::new();
        let sizes = std::iter::once(self.panel_size()).chain(self.store.current.panels.iter().map(|p| p.size()));
        for (w, h) in sizes {
            for size in [(w, h), (h, w)] {
                let board = Board::of(size.0, size.1);
                if board != Board::Square && !boards.iter().any(|(b, _)| *b == board) {
                    boards.push((board, size));
                }
            }
        }
        boards.push((Board::Square, Board::Square.size()));
        boards
    }

    fn status(&self) -> Status {
        let s = &self.store.current;
        let display = self.display();
        let name = |id: &str| s.panel(id).map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| Found::name(id));
        let wanted = self.found.iter().find(|f| f.id == s.display.panel).map(|f| f.id.clone());
        Status {
            panel: self.state.clone(),
            panel_identity: self.panel.as_ref().map(|p| p.identity.clone()),
            panels: self.found.iter().map(|f| (f.id.clone(), name(&f.id))).collect(),
            panel_id: wanted.or_else(|| self.in_use.clone()),
            board: self.panel_board(),
            strip: self.strip_board(),
            boards: self.boards(),
            fleet: self.fleet,
            orientation: display.orientation,
            rotate_180: display.rotate_180,
            brightness: display.brightness(),
            language: s.language,
            appearance: s.appearance,
            font: s.font.clone(),
            lang: self.lang,
            window: s.window.clone(),
            window_resize: self.window_resize,
            desktops: self.desktops.iter().map(|d| d.name.clone()).collect(),
            desktop: self.current(),
            showing: self.showing(),
            units: self.machines_now.iter().flat_map(|f| f.units.iter().map(|u| u.name.clone())).collect(),
            claude: s.claude,
            rotation: s.rotation.minutes,
            rotating: self.desktops.iter().map(|d| d.rotate).collect(),
            builtin: self.desktops.iter().map(|d| d.builtin).collect(),
            codex: s.codex,
        }
    }

    fn tick(&mut self) {
        let started = Instant::now();
        self.ticks += 1;
        let clocks = (started, SystemTime::now());
        let before = std::mem::replace(&mut self.last_tick, clocks);
        // A panel that does not answer may have gone black in the computer's
        // sleep without a word of it; connected to again, it shows pictures.
        if slept(before, clocks) && self.panel.as_ref().is_some_and(|p| !p.identity.acknowledges()) {
            eprintln!("FleetStrip: awake again, connecting to the panel anew");
            self.panel = None;
            self.state = PanelState::Searching;
            self.next_look = started;
        }
        if self.store.reload() {
            self.settings_changed();
        }
        // The system's appearance and languages change rarely; look every few seconds.
        if self.ticks % 5 == 0 {
            self.system_dark = platform::system_dark();
            self.week_start = platform::first_weekday();
            self.fahrenheit = self.store.current.weather.unit.fahrenheit();
            if self.store.current.language == Language::Auto {
                self.lang = Language::Auto.resolve();
            }
        }
        self.sampler.sample();
        let (fleet, counts) = (self.machines.fleet(), self.machines.counts());
        if let Some(f) = &fleet {
            self.history.retain(|id, _| f.units.iter().any(|u| &u.id == id));
            for u in &f.units {
                self.history.entry(u.id.clone()).or_default().add(u.gpu.unwrap_or(0.0));
            }
        }
        self.llm_history.add(fleet.as_ref().map_or(0.0, |f| f.llm().map(|l| l.generating).sum()));
        self.fleet = counts;
        let shows_fleet = fleet.as_ref().is_some_and(|f| !f.units.is_empty());
        if self.fleet_shown != Some(shows_fleet) {
            eprintln!("FleetStrip: showing {}", if shows_fleet { "this computer and the fleet" } else { "this computer only" });
            self.fleet_shown = Some(shows_fleet);
        }
        self.machines_now = fleet;
        self.fleet_answers = shows_fleet;
        self.note_switch();
        self.take_turns();
        if self.switched.is_some_and(|t| t.elapsed() > TOAST + 2 * self.frame_time()) {
            self.switched = None;
        }
        // A panel plugged in or out, another desktop, or one left long enough ago: other widgets want reading.
        let lingered = self.lingering.iter().any(|(until, _)| *until <= Instant::now());
        if self.shown_layouts() != self.shown || lingered {
            self.want_feeds();
        }
        self.weather_now = self.weather.book();
        self.air_now = self.air.book();
        self.quotes_now = self.stocks.book();
        if self.claude_wanted {
            self.claude.leave_out(self.usage.own_pid());
            let replied = self.claude.poll();
            let c = self.store.current.claude;
            if !replied.is_empty() && (c.notify || c.sound) {
                (self.on_reply)(Replies { sessions: replied, codex: false, notify: c.notify, sound: c.sound });
            }
        }
        if self.codex_wanted {
            let replied = self.codex.poll();
            let c = self.store.current.codex;
            if !replied.is_empty() && (c.notify || c.sound) {
                (self.on_reply)(Replies { sessions: replied, codex: true, notify: c.notify, sound: c.sound });
            }
        }
        let codex_working = self.codex.sessions().iter().any(|s| s.state == claude::State::Working);
        self.codex_usage.tick(self.codex_usage_wanted, codex_working);
        self.codex_tokens_now = self.codex_tokens.stats();
        let sessions = self.claude.sessions();
        let working = sessions.iter().any(|s| s.state == claude::State::Working);
        let pids: Vec<i32> = sessions.iter().map(|s| s.pid).collect();
        self.usage.tick(self.usage_wanted, working, &pids);
        self.tokens_now = self.tokens.stats();
        if self.calibrate_until.is_some_and(|t| Instant::now() >= t) {
            self.calibrate_until = None;
        }

        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.zones_now = self.zones.book(&self.zone_places, self.lang, unix);
        let sampled = Instant::now();
        // Another panel may have come.
        self.media.set_fps(self.video_fps());
        self.media_now = self.media.book();
        self.present((sampled - started).as_secs_f64() * 1e3);
    }

    /// How often the panel is sent pictures while one moves.
    fn pace(&self) -> Pace {
        self.panel.as_ref().map_or(Pace::USUAL, |p| p.identity.pace())
    }

    /// Frames a second while a picture moves: fewer when pictures keep full colour resolution.
    fn video_fps(&self) -> u32 {
        if self.store.current.display.smooth_video { self.pace().video } else { self.pace().sharp }
    }

    /// The time between pictures while one moves.
    fn frame_time(&self) -> Duration {
        Duration::from_millis(1000 / self.video_fps() as u64)
    }

    /// The same while a desktop comes in, whose pictures always have colour at half resolution.
    fn slide_frame(&self) -> Duration {
        Duration::from_millis(1000 / self.pace().slide as u64)
    }

    /// Whether a picture moves at full pace: a video plays, a picture fades
    /// into the next, another desktop came on show, or a widget's page turns.
    fn moving(&self) -> bool {
        self.switched.is_some_and(|t| t.elapsed() < TOAST + 2 * self.frame_time())
            || self.media.animating(Instant::now())
            || self.widgets_moving.get()
    }

    /// Whether widgets of the layout being edited are on their way to other cells.
    fn edit_sliding(&self) -> bool {
        self.edit_slide.until().is_some_and(|end| Instant::now() < end + EDIT_FRAME)
    }

    /// Whether the desktop on show is coming in, the one before going.
    fn sliding(&self) -> bool {
        self.switched.is_some_and(|t| t.elapsed() < SLIDE + self.slide_frame())
    }

    /// The time between pictures while one moves, or None: every `frame_time`
    /// while `moving`; only a wave runs through a working session's words in
    /// the Claude Code or Codex widget, every `WAVE_FRAME`.
    fn frame_gap(&self) -> Option<Duration> {
        if self.edit_sliding() {
            return Some(EDIT_FRAME);
        }
        if self.sliding() {
            return Some(self.slide_frame());
        }
        if self.moving() {
            return Some(self.frame_time());
        }
        let busy = |sessions: &[Session]| sessions.iter().any(|s| s.state == claude::State::Working);
        let working = (self.shown_widgets.contains(&Widget::Claude) && busy(self.claude.sessions()))
            || (self.shown_widgets.contains(&Widget::Codex) && busy(self.codex.sessions()));
        working.then_some(WAVE_FRAME)
    }

    /// A picture between the seconds, while one moves: nothing is read again but the moving pictures.
    fn frame(&mut self) {
        // On time, the next a frame later; behind (the panel was slow), a frame from now.
        let now = Instant::now();
        let gap = self.frame_gap().unwrap_or(self.frame_time());
        self.next_frame = if self.next_frame + gap > now { self.next_frame + gap } else { now + gap };
        self.media_now = self.media.book();
        // Widgets being edited slide in the floating window; the panel's picture stays as it is.
        if self.edit_sliding() {
            self.draw_window();
        } else {
            self.present(0.0);
        }
        if self.switched.is_some_and(|t| t.elapsed() > TOAST + 2 * self.frame_time()) {
            self.switched = None;
        }
    }

    /// Draws the floating window's picture, and the panel's, which it sends.
    /// `sample_ms` is how long the readings took, for FLEETSTRIP_TIMING.
    fn present(&mut self, sample_ms: f64) {
        self.repaint = false;
        self.widgets_moving.set(false);
        let sampled = Instant::now();
        let shared = self.draw_window();
        let window_drawn = Instant::now();
        // What the window drew is no picture for a panel that only comes now.
        let shared = !self.connect_if_needed() && shared;
        if self.panel.is_none() {
            return;
        }
        let draw_start = Instant::now();
        if !shared {
            let (board, calibrating) = (self.panel_board(), self.calibrate_until.is_some());
            let mut canvas = std::mem::replace(&mut self.canvas, Err(String::new()));
            if let Ok(c) = &mut canvas {
                self.paint(c, board, calibrating, None);
            }
            self.canvas = canvas;
        }
        let Ok(canvas) = &self.canvas else { return };
        let drawn = Instant::now();
        let Some(identity) = self.panel.as_ref().map(|p| p.identity.clone()) else { return };
        let display = self.display();
        let standing = display.orientation == Orientation::Vertical;
        // A panel that sits upside down in its case, mounted upside down, is upright.
        let over = display.rotate_180 != (identity.turn == 180);
        let height = if identity.shows_400_rows() { display.output_height() } else { identity.size.1 };
        let (mut rgba, w, h) = output::orient(&canvas.pixmap, standing, over, height);
        // The calibration picture stays at full brightness, to show every edge clearly.
        if display.brightness() < 100 && self.calibrate_until.is_none() {
            output::dim(rgba.to_mut(), display.brightness());
        }
        let (rgba, w, h) = output::turn(rgba, w, h, identity.turn);
        // While a picture moves, colour at half resolution: the panel decodes such
        // pictures twice as fast. Always while a desktop comes in, smooth video or not.
        let smooth = self.calibrate_until.is_none() && (self.sliding() || (display.smooth_video && self.moving()));
        let chroma = if smooth { output::Chroma::Half } else { output::Chroma::Full };
        let encoded = match identity.encoding {
            Encoding::Jpeg => {
                // One that moves is over before the next is due, whatever drawing it took.
                let gap = self.frame_gap().filter(|_| self.sliding() || self.moving());
                let left = |gap: Duration| gap.saturating_sub(sampled.elapsed() + ENCODING).max(gap / 2);
                output::jpeg(&rgba, w, h, chroma, gap.map_or(MAX_JPEG, |gap| identity.most_in(left(gap).as_millis() as u64)))
            }
            Encoding::Rgb565 { big_endian } => Some(output::rgb565(&rgba, big_endian)),
        };
        let Some(picture) = encoded else { return };
        let encoded = Instant::now();
        if let Some(path) = &self.dump {
            let _ = std::fs::write(path, &picture);
        }
        let result = self.panel.as_mut().map(|p| p.send(&picture));
        if self.timing {
            eprintln!(
                "FleetStrip: sample {:.1} ms, window {:.1} ms, draw {:.1} ms, encode {:.1} ms ({} KB, {}), send {:.1} ms",
                sample_ms,
                (window_drawn - sampled).as_secs_f64() * 1e3,
                (drawn - draw_start).as_secs_f64() * 1e3,
                (encoded - drawn).as_secs_f64() * 1e3,
                picture.len() / 1024,
                if identity.encoding == Encoding::Jpeg { chroma.name() } else { "RGB565" },
                encoded.elapsed().as_secs_f64() * 1e3
            );
        }
        if let Some(Err(e)) = result {
            eprintln!("FleetStrip: send failed: {e}");
            self.panel = None;
            self.state = PanelState::Searching;
            self.next_look = Instant::now() + Duration::from_secs(1);
        }
    }

    /// Draws `board` on `canvas`: the layout it shows now, the layout being
    /// edited with the editor's marks over it, or the calibration picture.
    fn paint(&self, canvas: &mut Canvas, board: Board, calibrating: bool, edit: Option<&EditView>) {
        canvas.set_theme(Theme::get(self.mode()));
        canvas.set_fonts(&self.store.current.font);
        let strings = self.lang.strings();
        if calibrating {
            screens::calibration(canvas, strings);
            return;
        }
        let now = LocalTime::now();
        let data = Data {
            local: self.sampler.now(),
            fleet: self.machines_now.as_ref(),
            history: &self.history,
            llm_history: &self.llm_history,
            now: &now,
            moment: crate::claude::now_ms(),
            weather: &self.weather_now,
            air: &self.air_now,
            quotes: &self.quotes_now,
            fahrenheit: self.fahrenheit,
            week_start: self.week_start,
            red_rises: self.store.current.stocks.rising.red(self.lang),
            claude: self.claude.sessions(),
            usage: self.usage.reading(),
            tokens: self.tokens_now.as_deref(),
            codex: self.codex.sessions(),
            codex_usage: self.codex_usage.reading(),
            codex_tokens: self.codex_tokens_now.as_deref(),
            media: &self.media_now,
            media_scale: self.media_scale(board),
            zones: &self.zones_now,
        };
        match edit {
            Some(v) => {
                let rects = self.edit_slide.rects(v, Instant::now());
                screens::draw_edit(canvas, strings, &data, v, &rects);
                screens::overlay(canvas, v, &rects);
            }
            None => {
                // While a desktop comes in, its picture as first drawn moves: it is not drawn again.
                if !(self.switched.is_some() && canvas.sliding()) {
                    let items = self.items(board);
                    screens::draw(canvas, strings, &data, board, &items);
                    if items.is_empty() {
                        screens::empty(canvas, strings);
                    }
                }
                self.paint_switch(canvas);
            }
        }
        if canvas.take_moving() {
            self.widgets_moving.set(true);
        }
    }

    /// Over a desktop just switched to: the one before going as the new one comes in, and its name.
    fn paint_switch(&self, canvas: &mut Canvas) {
        let Some(e) = self.switched.map(|t| t.elapsed()) else {
            canvas.drop_held();
            return;
        };
        // Easing in and out along a sine: gentle at both ends, and never fast.
        let p = (e.as_secs_f32() / SLIDE.as_secs_f32()).min(1.0);
        let eased = if p >= 1.0 { 1.0 } else { (1.0 - (std::f32::consts::PI * p).cos()) / 2.0 };
        canvas.slide_held(eased, self.slide);
        let index = self.showing();
        if let (true, Some(d)) = (e < TOAST, self.desktops.get(index)) {
            let opacity = (TOAST - e).as_secs_f32() / TOAST_FADE.as_secs_f32();
            screens::toast(canvas, &d.name, index, self.desktops.len(), opacity.min(1.0));
        }
    }

    /// Draws the floating window's picture at the size it is shown, if it is.
    /// Returns true if that is also the panel's picture: the strip at one pixel
    /// per unit (50% on a Retina screen), with the panel lying down, is drawn
    /// once, on the panel's canvas.
    fn draw_window(&mut self) -> bool {
        let ws = &self.store.current.window;
        let editing = self.edit.as_ref().map(|(v, f)| (v.board, *f));
        if !floating::supported() || (editing.is_none() && ws.show == WindowKind::Off) {
            self.window = None;
            return false;
        }
        // Before the first reading there is nothing to show yet.
        if self.ticks == 0 {
            return false;
        }
        let strip = self.strip_board();
        let shown = if ws.show == WindowKind::Square { Board::Square } else { strip };
        let (board, fraction) = editing.unwrap_or((shown, ws.fraction()));
        let scale = (fraction * self.backing.clamp(1.0, 4.0)) as f32;
        let shared = editing.is_none() && board == strip && scale == 1.0 && board == Board::Strip && self.panel_board() == board;
        let key = (board, scale.to_bits());
        if shared {
            self.window = None;
        } else if self.window.as_ref().map(|(k, _)| *k) != Some(key) {
            let (w, h) = board.size();
            self.window = match Canvas::scaled(w, h, scale) {
                Ok(c) => Some((key, c)),
                Err(e) => {
                    eprintln!("FleetStrip: cannot draw the window: {e}");
                    None
                }
            };
        }
        let calibrating = self.calibrate_until.is_some() && board == strip && editing.is_none();
        let edit = self.edit.as_ref().map(|(v, _)| v.clone());
        let frame = |c: &Canvas| {
            let p = &c.pixmap;
            Frame { rgba: p.data().to_vec(), width: p.width(), height: p.height(), theme: c.theme() }
        };
        let picture = if shared {
            let mut canvas = std::mem::replace(&mut self.canvas, Err(String::new()));
            let f = canvas.as_mut().ok().map(|c| {
                self.paint(c, board, calibrating, None);
                frame(c)
            });
            self.canvas = canvas;
            f
        } else {
            let mut window = self.window.take();
            let f = window.as_mut().map(|(_, c)| {
                self.paint(c, board, calibrating, edit.as_ref());
                frame(c)
            });
            self.window = window;
            f
        };
        if let Some(f) = picture {
            (self.on_frame)(f);
        }
        shared
    }

    /// A click on the floating window: on a Claude Code session, its reply
    /// counts as seen and the app it runs in comes to the front. Returns true
    /// if the picture changes.
    fn click(&mut self, (fx, fy): (f64, f64)) -> bool {
        let ws = &self.store.current.window;
        if self.edit.is_some() || ws.show == WindowKind::Off {
            return false;
        }
        let board = if ws.show == WindowKind::Square { Board::Square } else { self.strip_board() };
        let (w, h) = board.size();
        let (x, y) = (fx as f32 * w as f32, fy as f32 * h as f32);
        let items = self.items(board);
        let hit = layout::arrange(board, &items).into_iter().filter(|(_, r)| r.contains(x, y)).find_map(|(p, r)| match p.widget {
            Widget::Claude => crate::widgets::claude_session_at(self.claude.sessions(), r, x, y).map(|s| (s.clone(), false)),
            Widget::Codex => crate::widgets::claude_session_at(self.codex.sessions(), r, x, y).map(|s| (s.clone(), true)),
            _ => None,
        });
        let Some((session, of_codex)) = hit else { return false };
        if of_codex {
            self.codex.dismiss(&session.id);
            codex::bring_forward(&session);
        } else {
            self.claude.dismiss(&session.id);
            claude::bring_forward(&session);
        }
        true
    }

    /// Looks every other second at which panels are plugged in, and connects to
    /// the one to use: the one chosen, or while that is not there any that can be.
    /// Returns true if it connected to one just now.
    fn connect_if_needed(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next_look {
            return false;
        }
        self.next_look = now + LOOK;
        let listed = panel::list();
        let failed = listed.as_ref().err().cloned();
        self.found = listed.unwrap_or_default();
        let wanted = to_use(self.found.iter().map(|f| f.id.as_str()), &self.store.current.display.panel);
        if let Some(p) = &self.panel {
            let there = self.found.iter().any(|f| p.is(f));
            if failed.is_some() || (there && wanted.contains(&p.id)) {
                return false;
            }
            // It was unplugged, or another was chosen or came back. This one goes back to its logo by itself.
            eprintln!("FleetStrip: panel {} let go", p.id);
            self.panel = None;
            self.state = PanelState::Searching;
        }
        let mut problem = failed;
        for id in wanted {
            let Some(found) = self.found.iter().find(|f| f.id == id) else { continue };
            match Panel::connect(found) {
                Ok(p) => {
                    self.connected(p);
                    return true;
                }
                Err(e) => {
                    problem.get_or_insert(e);
                }
            }
        }
        let new = problem.clone().map_or(PanelState::Searching, PanelState::Problem);
        if new != self.state {
            eprintln!("FleetStrip: {}", problem.unwrap_or(PanelError::NotFound));
        }
        self.state = new;
        false
    }

    fn connected(&mut self, panel: Panel) {
        let i = &panel.identity;
        let name = i.name();
        eprintln!(
            "FleetStrip: panel {} connected, model {} kind {} ({name}), serial {}, {}x{}",
            panel.id,
            i.model,
            i.kind,
            i.serial.as_deref().unwrap_or("none"),
            i.size.0,
            i.size.1
        );
        let (id, size) = (panel.id.clone(), i.picture());
        self.in_use = Some(id.clone());
        self.panel = Some(panel);
        self.state = PanelState::Connected;
        if !self.change(|s| s.know_panel(&id, &name, size)) {
            // Known already: only its shape and settings may be others than the last one's.
            self.fit_canvas();
        }
    }
}

/// Whether the computer slept between two moments: the wall clock went on, the other one did not.
fn slept(before: (Instant, SystemTime), now: (Instant, SystemTime)) -> bool {
    let ran = now.0.saturating_duration_since(before.0);
    now.1.duration_since(before.1).is_ok_and(|passed| passed > ran + Duration::from_secs(5))
}

/// The panels to try, of those plugged in: the one chosen alone, or all while it is not there.
fn to_use<'a>(found: impl Iterator<Item = &'a str> + Clone, chosen: &str) -> Vec<String> {
    match found.clone().find(|id| *id == chosen) {
        Some(id) => vec![id.to_string()],
        None => found.map(str::to_string).collect(),
    }
}

/// Whether the next desktop's turn has come by `now`, and if so when the one
/// after comes. None comes while nobody can see the desktops, as when the
/// screen is locked: the desktop left on show gets a full turn once they can.
fn turn_comes(next: &mut Instant, now: Instant, turn: Duration, unseen: bool) -> bool {
    if !unseen && now < *next {
        return false;
    }
    *next = now + turn;
    !unseen
}

/// The size of the picture of a panel of `size`, as the panel is mounted.
fn mounted((w, h): (u32, u32), orientation: Orientation) -> (u32, u32) {
    match orientation {
        Orientation::Horizontal => (w, h),
        Orientation::Vertical => (h, w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_layouts_on_show_count() {
        use Board::*;
        // Nothing connected, no window: nothing to read for.
        assert!(on_show(None, WindowKind::Off, Strip).is_empty());
        // The panel standing and the square window: both.
        assert_eq!(on_show(Some(Standing), WindowKind::Square, Strip), [Standing, Square]);
        // The window showing the panel's picture: once.
        assert_eq!(on_show(Some(Strip), WindowKind::Strip, Strip), [Strip]);
        // No panel, but the window open.
        assert_eq!(on_show(None, WindowKind::Strip, Strip), [Strip]);
    }

    #[test]
    fn the_panel_chosen_is_used_and_another_only_while_it_is_not_there() {
        let both = ["0416:5408", "0416:5302"];
        assert_eq!(to_use(both.into_iter(), "0416:5302"), ["0416:5302"]);
        assert_eq!(to_use(both.into_iter(), ""), both);
        assert_eq!(to_use(both[..1].iter().copied(), "0416:5302"), ["0416:5408"]);
        assert!(to_use([].into_iter(), "0416:5302").is_empty());
    }

    #[test]
    fn sleep_shows_in_the_difference_of_the_clocks() {
        let (i, s) = (Instant::now(), SystemTime::now());
        let after = |ran, passed| (i + Duration::from_secs(ran), s + Duration::from_secs(passed));
        assert!(!slept((i, s), after(1, 1)));
        // Busy for long, but awake.
        assert!(!slept((i, s), after(60, 60)));
        assert!(slept((i, s), after(1, 3600)));
        // The clock set back is no sleep.
        assert!(!slept(after(0, 3600), after(1, 0)));
    }

    #[test]
    fn no_turns_while_the_screen_is_locked() {
        let turn = Duration::from_secs(300);
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut next = at(300);
        assert!(!turn_comes(&mut next, at(299), turn, false));
        // Locked when the turn would come, and for an hour: none comes.
        assert!(!turn_comes(&mut next, at(300), turn, true));
        assert!(!turn_comes(&mut next, at(3600), turn, true));
        // Unlocked: the desktop left on show gets a full turn first.
        assert!(!turn_comes(&mut next, at(3601), turn, false));
        assert!(!turn_comes(&mut next, at(3899), turn, false));
        assert!(turn_comes(&mut next, at(3900), turn, false));
        // And the next a full turn later.
        assert!(!turn_comes(&mut next, at(4199), turn, false));
        assert!(turn_comes(&mut next, at(4200), turn, false));
    }
}
