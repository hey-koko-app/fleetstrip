//! Once a second, on the full second: read, draw, send. Runs on its own thread.

use crate::config::{Appearance, FleetSource, Language, Store};
use crate::fleet::{sparkdash, ssh};
use crate::i18n::Lang;
use crate::metrics::{History, Sampler};
use crate::output;
use crate::panel::PanelError;
use crate::panel::trofeo::TrofeoPanel;
use crate::platform;
use crate::render::Canvas;
use crate::screens;
use crate::theme::{Mode, Theme};
use crate::timefmt::LocalTime;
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

/// What the menu shows. Sent whenever it changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub panel: PanelState,
    /// (online, total) while sparkDash answers, or once the machines have been tried.
    pub fleet: Option<(usize, usize)>,
    pub source: FleetSource,
    pub rotate_180: bool,
    pub language: Language,
    pub appearance: Appearance,
    /// The language in use, with `Language::Auto` resolved.
    pub lang: Lang,
}

enum Command {
    Calibrate(Duration),
    Rotate(bool),
    Language(Language),
    Appearance(Appearance),
    Stop,
}

pub struct Engine {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start(on_status: impl Fn(Status) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                let mut w = Worker::new();
                let mut last: Option<Status> = None;
                loop {
                    // Sleep until just after the next full second, so the clock turns on time.
                    let deadline = Instant::now() + until_next_second();
                    loop {
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        match rx.recv_timeout(deadline - now) {
                            Ok(Command::Calibrate(d)) => w.calibrate_until = Some(Instant::now() + d),
                            Ok(Command::Rotate(on)) => w.change(|s| s.display.rotate_180 = on),
                            Ok(Command::Language(l)) => w.change(|s| s.language = l),
                            Ok(Command::Appearance(a)) => w.change(|s| s.appearance = a),
                            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                    w.tick();
                    let s = w.status();
                    if last.as_ref() != Some(&s) {
                        on_status(s.clone());
                        last = Some(s);
                    }
                }
            })
            .expect("start engine thread");
        Self { tx, thread: Some(thread) }
    }

    pub fn calibrate(&self, seconds: u64) {
        let _ = self.tx.send(Command::Calibrate(Duration::from_secs(seconds)));
    }

    pub fn set_rotate(&self, on: bool) {
        let _ = self.tx.send(Command::Rotate(on));
    }

    pub fn set_language(&self, language: Language) {
        let _ = self.tx.send(Command::Language(language));
    }

    pub fn set_appearance(&self, appearance: Appearance) {
        let _ = self.tx.send(Command::Appearance(appearance));
    }

    /// Stops the thread and releases the panel.
    pub fn stop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn until_next_second() -> Duration {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_millis()).unwrap_or(0);
    Duration::from_millis((1000 - ms as u64) + 10)
}

struct Worker {
    store: Store,
    sparkdash: sparkdash::Client,
    machines: ssh::Client,
    sampler: Sampler,
    canvas: Result<Canvas, String>,
    panel: Option<TrofeoPanel>,
    state: PanelState,
    next_attempt: Instant,
    calibrate_until: Option<Instant>,
    history: HashMap<String, History>,
    fleet_shown: Option<bool>,
    fleet: Option<(usize, usize)>,
    lang: Lang,
    system_dark: bool,
    ticks: u64,
    /// For checking: every picture sent is also written to this file.
    dump: Option<std::path::PathBuf>,
    timing: bool,
}

impl Worker {
    fn new() -> Self {
        let store = Store::open();
        let sparkdash = sparkdash::Client::start(store.current.sparkdash_address());
        let machines = ssh::Client::new();
        machines.set(&store.current.machines);
        let canvas = Canvas::new(screens::WIDTH, screens::HEIGHT);
        if let Err(e) = &canvas {
            eprintln!("FleetStrip: cannot draw: {e}");
        }
        let lang = store.current.language.resolve();
        Self {
            store,
            sparkdash,
            machines,
            sampler: Sampler::new(),
            canvas,
            panel: None,
            state: PanelState::Searching,
            next_attempt: Instant::now(),
            calibrate_until: None,
            history: HashMap::new(),
            fleet_shown: None,
            fleet: None,
            lang,
            system_dark: platform::system_dark(),
            ticks: 0,
            dump: std::env::var_os("FLEETSTRIP_DUMP").map(Into::into),
            timing: std::env::var_os("FLEETSTRIP_TIMING").is_some(),
        }
    }

    /// Changes a setting from the menu and writes the settings file.
    fn change(&mut self, f: impl FnOnce(&mut crate::config::Settings)) {
        f(&mut self.store.current);
        if let Err(e) = self.store.save() {
            eprintln!("FleetStrip: settings not saved: {e}");
        }
        self.settings_changed();
    }

    fn settings_changed(&mut self) {
        self.sparkdash.set_address(self.store.current.sparkdash_address());
        self.machines.set(&self.store.current.machines);
        self.lang = self.store.current.language.resolve();
    }

    fn mode(&self) -> Mode {
        self.store.current.appearance.resolve(|| self.system_dark)
    }

    fn status(&self) -> Status {
        let s = &self.store.current;
        Status {
            panel: self.state.clone(),
            fleet: self.fleet,
            source: s.fleet_source(),
            rotate_180: s.display.rotate_180,
            language: s.language,
            appearance: s.appearance,
            lang: self.lang,
        }
    }

    fn tick(&mut self) {
        let started = Instant::now();
        self.ticks += 1;
        if self.store.reload() {
            self.settings_changed();
        }
        // The system's appearance and languages change rarely; look every few seconds.
        if self.ticks % 5 == 0 {
            self.system_dark = platform::system_dark();
            if self.store.current.language == Language::Auto {
                self.lang = Language::Auto.resolve();
            }
        }
        self.sampler.sample();
        let (fleet, counts) = match self.store.current.fleet_source() {
            FleetSource::Machines => (self.machines.fleet(), self.machines.counts()),
            _ => {
                let f = self.sparkdash.fleet();
                let counts = f.as_ref().map(|f| (f.online_count(), f.units.len()));
                (f, counts)
            }
        };
        if let Some(f) = &fleet {
            self.history.retain(|id, _| f.units.iter().any(|u| &u.id == id));
            for u in &f.units {
                self.history.entry(u.id.clone()).or_default().add(u.gpu.unwrap_or(0.0));
            }
        }
        self.fleet = counts;
        let shows_fleet = fleet.as_ref().is_some_and(|f| !f.units.is_empty());
        if self.fleet_shown != Some(shows_fleet) {
            eprintln!("FleetStrip: showing {}", if shows_fleet { "this Mac and the fleet" } else { "this Mac only" });
            self.fleet_shown = Some(shows_fleet);
        }

        let sampled = Instant::now();
        self.connect_if_needed();
        if self.panel.is_none() {
            return;
        }
        let draw_start = Instant::now();
        let mode = self.mode();
        let strings = self.lang.strings();
        let Ok(canvas) = &mut self.canvas else { return };
        canvas.set_theme(Theme::get(mode));
        if self.calibrate_until.is_some_and(|t| Instant::now() < t) {
            screens::calibration(canvas, strings);
        } else {
            self.calibrate_until = None;
            screens::draw(canvas, strings, self.sampler.now(), fleet.as_ref(), &self.history, &LocalTime::now());
        }
        let drawn = Instant::now();
        let s = &self.store.current;
        let (rgba, w, h) = output::orient(&canvas.pixmap, s.display.rotate_180, s.output_height());
        let Some(jpeg) = output::jpeg(&rgba, w, h) else { return };
        let encoded = Instant::now();
        if let Some(path) = &self.dump {
            let _ = std::fs::write(path, &jpeg);
        }
        let result = self.panel.as_mut().map(|p| p.send_jpeg(&jpeg));
        if self.timing {
            eprintln!(
                "FleetStrip: sample {:.1} ms, draw {:.1} ms, encode {:.1} ms ({} KB), send {:.1} ms",
                (sampled - started).as_secs_f64() * 1e3,
                (drawn - draw_start).as_secs_f64() * 1e3,
                (encoded - drawn).as_secs_f64() * 1e3,
                jpeg.len() / 1024,
                encoded.elapsed().as_secs_f64() * 1e3
            );
        }
        if let Some(Err(e)) = result {
            eprintln!("FleetStrip: send failed: {e}");
            self.panel = None;
            self.state = PanelState::Searching;
            self.next_attempt = Instant::now() + Duration::from_secs(1);
        }
    }

    fn connect_if_needed(&mut self) {
        if self.panel.is_some() || Instant::now() < self.next_attempt {
            return;
        }
        match TrofeoPanel::connect() {
            Ok(p) => {
                eprintln!("FleetStrip: panel connected, model {}, reports {}x{}", p.model, p.reported.0, p.reported.1);
                self.panel = Some(p);
                self.state = PanelState::Connected;
            }
            Err(e) => {
                let new = if e == PanelError::NotFound { PanelState::Searching } else { PanelState::Problem(e.clone()) };
                if new != self.state {
                    eprintln!("FleetStrip: {e}");
                }
                self.state = new;
                self.next_attempt = Instant::now() + Duration::from_secs(2);
            }
        }
    }
}
