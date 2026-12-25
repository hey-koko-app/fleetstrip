//! Draws one picture to a PNG without touching the panel, to check the layout:
//!
//! ```text
//! fleetstrip snapshot OUT.png [local|live|demo|demo-local|demo-widgets|busy|many|few|calibration|square|demo-square]
//!                             [--lang en|zh-Hans|zh-Hant] [--appearance light|dark] [--scale N]
//!                             [--vertical|--horizontal] [--edit] [--desktop NAME] [--panel WIDTHxHEIGHT]
//! fleetstrip snapshot OUT.png widget KIND|all [--size COLSxROWS] [--lang …] [--appearance …] [--scale N]
//! ```
//!
//! "local" and "live" use real readings (live also reads the fleet) and the
//! desktop shown as the settings file has it, or the one `--desktop` names,
//! with real weather and quotes if they show any. "demo", "demo-local" and "demo-widgets" are made of fixed sample data
//! only, in the default layouts or (demo-widgets) one with the widgets of
//! other kinds, for the README; the others mix this Mac's readings with invented
//! machines. "square" and "demo-square" draw the floating window's square
//! picture. `--scale` draws at that many pixels per unit, as the floating
//! window does. `--vertical` draws the panel's picture standing, 400 x 1920, as
//! it is drawn for a panel mounted on its end, before it is turned to be sent.
//! `--panel` draws the picture of a panel of that many pixels, such as
//! 1280x480, with the layout it has or is fitted for it.
//! `--edit` adds what the layout editor shows. Language, appearance and
//! orientation default to the settings file.
//!
//! "widget" draws one widget alone, with the sample data, on a picture just
//! large enough for it: KIND as the settings file names it ("cpu",
//! "claude-usage"), at `--size` or the size the README shows it at. "all"
//! draws every widget, each to OUT.png with `{}` in it standing for the name.

use crate::config::{Appearance, FontSettings, Language, Orientation, Store};
use crate::feeds::stocks::{self, Quote};
use crate::feeds::air::{self, Air};
use crate::feeds::weather::{self, Day, Forecast, Hour, Report, Sky, Sun};
use crate::fleet::{Alert, Fleet, Llm, Unit, ssh};
use crate::i18n::Lang;
use crate::layout::{Board, DEFAULT_SYMBOLS, Kind, MARGIN, Placed, Preset, Widget};
use crate::metrics::{CoreGroup, CoreKind, History, LocalSnapshot, Sampler};
use crate::platform;
use crate::render::Canvas;
use crate::screens::{EditView, Hover};
use crate::theme::{Mode, Theme};
use crate::timefmt::LocalTime;
use crate::widgets::Data;
use crate::{output, screens};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub fn run(args: &[String]) -> Result<(), String> {
    let usage = "fleetstrip snapshot OUT.png [local|live|demo|demo-local|demo-widgets|busy|many|few|calibration|square|demo-square|widget KIND|all] [--lang en|zh-Hans|zh-Hant] [--appearance light|dark] [--scale N] [--vertical|--horizontal] [--edit] [--desktop NAME] [--panel WIDTHxHEIGHT] [--size COLSxROWS]";
    let settings = Store::open().current;
    let (mut language, mut appearance) = (settings.language, settings.appearance);
    let mut scale = 1.0f32;
    let mut vertical = settings.display.orientation == Orientation::Vertical;
    let mut edit = false;
    let mut desktop_name: Option<String> = None;
    let mut size: Option<[u8; 2]> = None;
    let mut panel: Option<(u32, u32)> = None;
    let mut positional = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lang" => {
                language = match it.next().map(String::as_str) {
                    Some("en") => Language::En,
                    Some("zh-Hans") => Language::ZhHans,
                    Some("zh-Hant") => Language::ZhHant,
                    _ => return Err(usage.into()),
                }
            }
            "--appearance" => {
                appearance = match it.next().map(String::as_str) {
                    Some("light") => Appearance::Light,
                    Some("dark") => Appearance::Dark,
                    _ => return Err(usage.into()),
                }
            }
            "--vertical" => vertical = true,
            "--edit" => edit = true,
            "--horizontal" => vertical = false,
            "--desktop" => desktop_name = Some(it.next().ok_or(usage)?.clone()),
            "--size" => {
                let parsed = it.next().and_then(|v| {
                    let (c, r) = v.split_once('x')?;
                    Some([c.trim().parse().ok()?, r.trim().parse().ok()?])
                });
                size = Some(parsed.ok_or(usage)?);
            }
            "--panel" => {
                let parsed = it.next().and_then(|v| {
                    let (w, h) = v.split_once('x')?;
                    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
                });
                panel = Some(parsed.filter(|(w, h)| (100..=4096).contains(w) && (100..=4096).contains(h)).ok_or(usage)?);
            }
            "--scale" => {
                scale = it.next().and_then(|v| v.parse().ok()).filter(|v| (0.1..=4.0).contains(v)).ok_or(usage)?;
            }
            _ => positional.push(a.as_str()),
        }
    }
    let out = *positional.first().ok_or(usage)?;
    let mode = positional.get(1).copied().unwrap_or("live");
    let lang = language.resolve();
    let strings = lang.strings();
    let appearance = appearance.resolve(platform::system_dark);
    let sample = Sample::new(lang);
    if mode == "widget" {
        // In the default fonts, so that they come out the same on any Mac.
        let look = Look {
            mode: appearance,
            font: FontSettings::default(),
            fahrenheit: settings.weather.unit.fahrenheit(),
            red_rises: settings.stocks.rising.red(lang),
        };
        for (out, kind, size) in widget_jobs(out, positional.get(2).copied(), size)? {
            let alone = sample.widget(kind, size, Board::Strip, scale, &look)?;
            alone.save_png(&out).map_err(|e| format!("{out}: {e}"))?;
            println!("{out}: {}x{}", alone.width(), alone.height());
        }
        return Ok(());
    }
    let mut fleet = None;
    let mut history = HashMap::new();
    let mut now = LocalTime::now();
    let mut local;
    match mode {
        "demo-local" => {
            local = sample.local.clone();
            now = sample.now;
        }
        "demo" | "demo-square" | "demo-widgets" => {
            local = sample.local.clone();
            history = sample.history.clone();
            fleet = Some(sample.fleet.clone());
            now = sample.now;
        }
        "local" | "live" | "calibration" | "square" => {
            let machines = ssh::Client::new();
            if mode == "live" {
                machines.set(&settings.machines);
            }
            let mut sampler = Sampler::new();
            for _ in 0..3 {
                std::thread::sleep(Duration::from_secs(1));
                sampler.sample();
            }
            local = sampler.now().clone();
            if mode == "live" {
                if settings.machines.is_empty() {
                    println!("no machines listed");
                }
                machines.wait(Duration::from_secs(12));
                for line in machines.report() {
                    println!("{line}");
                }
                fleet = machines.fleet();
            }
        }
        "busy" | "many" | "few" => {
            let mut sampler = Sampler::new();
            std::thread::sleep(Duration::from_secs(1));
            sampler.sample();
            local = sampler.now().clone();
            invent(&mut local);
            let all = demo_units();
            let units = match mode {
                "many" => all.iter().cloned().chain(all.iter().map(|u| Unit { id: format!("{}b", u.id), ..u.clone() })).collect(),
                "few" => all[..2].to_vec(),
                _ => all,
            };
            for (n, u) in units.iter().enumerate() {
                history.insert(u.id.clone(), work(20 + n as u64, u.gpu.unwrap_or(0.0), None));
            }
            fleet = Some(Fleet { units });
        }
        _ => return Err(usage.into()),
    }

    // The fleet's generation over five minutes: made up, ending at what it generates now, but for real readings.
    let generating: f64 = fleet.as_ref().map_or(0.0, |f| f.llm().map(|l| l.generating).sum());
    let mut llm_history = crate::metrics::History::new(300);
    if matches!(mode, "live" | "local") {
        llm_history.add(generating);
    } else {
        for v in demo_generation(generating) {
            llm_history.add(v);
        }
    }
    let pixels = panel.map(|(w, h)| if vertical { (h, w) } else { (w, h) });
    let board = if let Some((w, h)) = pixels {
        Board::of(w, h)
    } else if mode.ends_with("square") {
        Board::Square
    } else if vertical {
        Board::Standing
    } else {
        Board::Strip
    };
    let answers = fleet.as_ref().is_some_and(|f| !f.units.is_empty());
    // Made of sample data only.
    let demo = mode.starts_with("demo");
    let desktops = settings.desktops();
    let shown = match &desktop_name {
        Some(name) => desktops.iter().position(|d| &d.name == name).ok_or_else(|| {
            let names: Vec<&str> = desktops.iter().map(|d| d.name.as_str()).collect();
            format!("no desktop named {name:?}; the desktops are {names:?}")
        })?,
        None => crate::desktop::shown(&desktops, crate::desktop::find(&desktops, &settings.current_desktop), answers),
    };
    let items = match mode {
        "demo-widgets" => showcase(board),
        m if m.starts_with("demo") => crate::layout::default_layout(board, if answers { Preset::Fleet } else { Preset::Alone }),
        _ => desktops[shown].get(board),
    };
    let (forecasts, quotes, airs) = if demo {
        (sample.weather.clone(), sample.quotes.clone(), sample.air.clone())
    } else {
        fetch_feeds(&items, lang)
    };
    let mut tracker = crate::claude::Tracker::new();
    let sessions = if demo {
        sample.claude.clone()
    } else {
        tracker.poll();
        tracker.sessions().to_vec()
    };
    let usage = if demo {
        sample.usage.clone()
    } else {
        let mut watcher = crate::claude_usage::Watcher::new();
        watcher.look();
        watcher.reading().clone()
    };
    let tokens = if demo { sample.tokens.clone() } else { crate::claude_tokens::count_now() };
    // Codex is asked only when the picture shows it: asking runs Codex.
    let shows = |k: Kind| items.iter().any(|p| p.widget.kind() == k);
    let codex = if demo {
        sample.codex.clone()
    } else if shows(Kind::Codex) {
        let mut threads = crate::codex::Threads::new();
        threads.poll();
        threads.sessions().to_vec()
    } else {
        Vec::new()
    };
    let codex_usage = if demo {
        sample.codex_usage.clone()
    } else if shows(Kind::CodexUsage) {
        crate::codex_usage::Watcher::ask_now()
    } else {
        crate::claude_usage::Reading::default()
    };
    let codex_tokens = if demo { sample.codex_tokens.clone() } else { crate::codex_tokens::count_now() };
    let (w, h) = board.size();
    let mut canvas = match pixels {
        Some(pixels) => Canvas::sized((w, h), pixels)?,
        None => Canvas::scaled(w, h, scale)?,
    };
    canvas.set_theme(Theme::get(appearance));
    // Sample pictures in the default fonts, so that they come out the same on any Mac.
    if !demo {
        canvas.set_fonts(&settings.font);
    }
    // The first picture or frame of each media widget, read now, for a panel in its pixels.
    let media_scale = if pixels.is_some() { canvas.scale() } else { 1.0 };
    let media: crate::media::Book = crate::layout::arrange(board, &items)
        .into_iter()
        .filter_map(|(p, r)| crate::media::Want::of(&p.widget, r, media_scale))
        .map(|w| {
            let made_up = (demo && w.path.is_empty()).then(|| demo_picture(w.size)).flatten();
            let still = match made_up {
                Some(p) => crate::media::Showing { frame: Some(std::sync::Arc::new(p)), ..Default::default() },
                None => crate::media::still(&w),
            };
            (w, still)
        })
        .collect();
    let zones = if demo { sample.zones.clone() } else { real_zones(&items, lang) };
    let data = Data {
        local: &local,
        fleet: fleet.as_ref(),
        history: &history,
        llm_history: &llm_history,
        now: &now,
        moment: now.unix * 1000,
        weather: &forecasts,
        air: &airs,
        quotes: &quotes,
        fahrenheit: settings.weather.unit.fahrenheit(),
        red_rises: settings.stocks.rising.red(lang),
        claude: &sessions,
        usage: &usage,
        tokens: Some(&tokens),
        codex: &codex,
        codex_usage: &codex_usage,
        codex_tokens: Some(&codex_tokens),
        media: &media,
        media_scale,
        zones: &zones,
        // Sample pictures start weeks as people of their language mostly do.
        week_start: if demo { sample.week_start() } else { platform::first_weekday() },
    };
    // Editing: the first widget selected, the mouse over the first free cell (else the second widget).
    let view = edit.then(|| {
        let (cols, rows) = board.grid();
        let free = (0..rows).flat_map(|y| (0..cols).map(move |x| [x, y])).find(|&c| crate::layout::widget_at(&items, c).is_none());
        let hover = free.map(Hover::Cell).or((items.len() > 1).then_some(Hover::Widget(1)));
        EditView { board, desktop: shown, items: items.clone(), selected: Some(0), hover, ghost: None }
    });
    let frame = |c: &mut Canvas| {
        if mode == "calibration" {
            screens::calibration(c, strings);
            return;
        }
        screens::draw(c, strings, &data, board, &items);
        if items.is_empty() && view.is_none() {
            screens::empty(c, strings);
        }
        if let Some(v) = &view {
            screens::overlay(c, v, &v.rects());
        }
    };
    let t = Instant::now();
    frame(&mut canvas);
    let first = t.elapsed();
    // Again, with every glyph and card cached, as it is from the second frame on.
    let t = Instant::now();
    frame(&mut canvas);
    let cached = t.elapsed();
    canvas.pixmap.save_png(out).map_err(|e| format!("{out}: {e}"))?;
    let t = Instant::now();
    let (rgba, w, h) = output::orient(&canvas.pixmap, false, false, canvas.pixmap.height());
    let jpeg = output::jpeg(&rgba, w, h, output::Chroma::Full, crate::panel::MAX_JPEG).map(|j| j.len()).unwrap_or(0);
    println!(
        "{w}x{h}, JPEG {jpeg} bytes; draw {:.1} ms first, {:.1} ms cached; encode {:.1} ms",
        first.as_secs_f64() * 1e3,
        cached.as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64() * 1e3
    );
    Ok(())
}

/// How widgets drawn alone look, besides what they show.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub mode: Mode,
    pub font: FontSettings,
    pub fahrenheit: bool,
    /// Rising prices in red and falling ones in green.
    pub red_rises: bool,
}

/// Something for every widget to show, all made up: for the "demo" pictures,
/// and for widgets drawn alone, here and in the gallery.
pub struct Sample {
    lang: Lang,
    local: LocalSnapshot,
    fleet: Fleet,
    history: HashMap<String, History>,
    llm_history: History,
    now: LocalTime,
    weather: weather::Book,
    air: air::Book,
    quotes: stocks::Book,
    claude: Vec<crate::claude::Session>,
    usage: crate::claude_usage::Reading,
    tokens: crate::claude_tokens::Stats,
    codex: Vec<crate::claude::Session>,
    codex_usage: crate::claude_usage::Reading,
    codex_tokens: crate::claude_tokens::Stats,
    zones: crate::zones::Book,
}

impl Sample {
    /// Names in it, such as of cities, are in the language `lang`.
    pub fn new(lang: Lang) -> Self {
        let zh = lang.is_chinese();
        let now = LocalTime { unix: 0, year: 2026, month: 12, day: 17, hour: 14, minute: 32, second: 47, weekday: 4, offset: -6 * 3600 };
        let fleet = Fleet { units: demo_fleet() };
        let history = fleet.units.iter().enumerate().map(|(n, u)| (u.id.clone(), work(10 + n as u64, u.gpu.unwrap_or(0.0), None))).collect();
        let mut llm_history = History::new(300);
        for v in demo_generation(fleet.llm().map(|l| l.generating).sum()) {
            llm_history.add(v);
        }
        Self {
            lang,
            local: demo_local(),
            fleet,
            history,
            llm_history,
            now,
            weather: weather::Book::from([(String::new(), Report::Ready(demo_forecast(zh)))]),
            air: air::Book::from([(String::new(), air::Report::Ready(demo_air(&now, zh)))]),
            quotes: demo_quotes(),
            claude: demo_sessions(now.unix * 1000, zh),
            usage: demo_usage(now.unix),
            tokens: demo_tokens(),
            codex: demo_threads(now.unix * 1000, zh),
            codex_usage: demo_codex_usage(now.unix),
            codex_tokens: demo_codex_tokens(),
            zones: demo_zones(zh),
        }
    }

    /// Weeks start as people of the language mostly start them.
    fn week_start(&self) -> u32 {
        u32::from(self.lang.is_chinese())
    }

    /// A new widget of `kind` alone, as large as `size` cells of `board` with a
    /// unit of nothing around it, at `scale` pixels per unit.
    pub fn widget(&self, kind: Kind, size: [u8; 2], board: Board, scale: f32, look: &Look) -> Result<tiny_skia::Pixmap, String> {
        let mut widget = kind.widget();
        if let Widget::Machine { name } = &mut widget {
            *name = self.fleet.units[0].name.clone();
        }
        // On a picture just large enough for it.
        let r = board.rect([0, 0], size);
        let mut canvas = Canvas::scaled((r.max_x() + MARGIN).round() as u32, (r.max_y() + MARGIN).round() as u32, scale)?;
        canvas.set_theme(Theme::get(look.mode));
        canvas.set_fonts(&look.font);
        let media: crate::media::Book = crate::media::Want::of(&widget, r, 1.0)
            .and_then(|w| {
                let picture = demo_picture(w.size)?;
                Some((w, crate::media::Showing { frame: Some(std::sync::Arc::new(picture)), ..Default::default() }))
            })
            .into_iter()
            .collect();
        // The night sky is pictured at night, the same day.
        let now = if kind == Kind::Sky { LocalTime { hour: 21, minute: 30, second: 0, ..self.now } } else { self.now };
        let data = Data {
            local: &self.local,
            fleet: Some(&self.fleet),
            history: &self.history,
            llm_history: &self.llm_history,
            now: &now,
            moment: now.unix * 1000,
            weather: &self.weather,
            air: &self.air,
            quotes: &self.quotes,
            fahrenheit: look.fahrenheit,
            red_rises: look.red_rises,
            claude: &self.claude,
            usage: &self.usage,
            tokens: Some(&self.tokens),
            codex: &self.codex,
            codex_usage: &self.codex_usage,
            codex_tokens: Some(&self.codex_tokens),
            media: &media,
            media_scale: 1.0,
            zones: &self.zones,
            week_start: self.week_start(),
        };
        screens::draw(&mut canvas, self.lang.strings(), &data, board, &[Placed::new(widget, [0, 0], size)]);
        cut_out(&canvas.pixmap, r, scale).ok_or_else(|| "cannot cut the widget out".into())
    }
}

/// The pictures of single widgets, for "widget": the file, the widget and the
/// size of each. `kind` names one widget as the settings file does, or is
/// "all", for which `{}` in `out` stands for each widget's name. Each is drawn
/// at `size`, or else at the size the README shows it at.
fn widget_jobs(out: &str, kind: Option<&str>, size: Option<[u8; 2]>) -> Result<Vec<(String, Kind, [u8; 2])>, String> {
    let every: Vec<Kind> = Kind::LOCAL.into_iter().chain(Kind::FLEET).chain(Kind::OTHER).collect();
    let names = || every.iter().map(|k| kind_name(*k)).collect::<Vec<_>>().join(", ");
    let kind = kind.ok_or_else(|| format!("widget: name a widget ({}) or all", names()))?;
    let chosen = if kind == "all" {
        if !out.contains("{}") {
            return Err("widget all: put {} in OUT.png, to stand for each widget's name".into());
        }
        every.clone()
    } else {
        let k = every.iter().find(|k| kind_name(**k) == kind).ok_or_else(|| format!("no widget named {kind:?}; the widgets are {}", names()))?;
        vec![*k]
    };
    let mut jobs = Vec::new();
    for k in chosen {
        let size = size.filter(|_| kind != "all").unwrap_or_else(|| pictured_size(k));
        if !k.sizes().allows(size) || !Board::Strip.holds([0, 0], size) {
            return Err(format!("{} is not drawn at {}x{}", kind_name(k), size[0], size[1]));
        }
        jobs.push((out.replace("{}", &kind_name(k)), k, size));
    }
    Ok(jobs)
}

/// The card drawn at `r` on `picture` (at `scale` pixels per unit) alone, cut
/// to its rounded corners with a unit of nothing around it: on a web page it
/// sits on the page's own colour.
fn cut_out(picture: &tiny_skia::Pixmap, r: crate::render::Rect, scale: f32) -> Option<tiny_skia::Pixmap> {
    use tiny_skia::{FillRule, FilterQuality, Paint, Pattern, SpreadMode, Transform};
    const AROUND: f32 = 1.0;
    let px = |v: f32| (v * scale).round();
    let mut out = tiny_skia::Pixmap::new(px(r.w + 2.0 * AROUND) as u32, px(r.h + 2.0 * AROUND) as u32)?;
    let card = crate::render::Rect::new(px(AROUND), px(AROUND), px(r.w), px(r.h));
    let path = crate::render::rounded(card, 22.0 * scale)?;
    let place = Transform::from_translate(px(AROUND) - px(r.x), px(AROUND) - px(r.y));
    let shader = Pattern::new(picture.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, place);
    out.fill_path(&path, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, Transform::identity(), None);
    Some(out)
}

/// A widget's kind as the settings file names it: "clock", "claude-usage".
fn kind_name(k: Kind) -> String {
    let value = toml::Value::try_from(k.widget()).ok();
    value.and_then(|v| Some(v.get("widget")?.as_str()?.to_string())).unwrap_or_default()
}

/// The size each widget is shown at in the README: two rows by four columns,
/// but for those not drawn so.
fn pictured_size(k: Kind) -> [u8; 2] {
    match k {
        Kind::ThisMac | Kind::Sky | Kind::Sun => [4, 4],
        Kind::Machine => [4, 3],
        Kind::Disk | Kind::AnalogClock => [2, 2],
        _ => [4, 2],
    }
}

/// Dice for made-up readings: the same rolls every time, so that pictures
/// drawn again come out the same.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Dice(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// From 0 to 1.
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// From -1 to 1, more often near 0.
    fn wobble(&mut self) -> f64 {
        self.roll() + self.roll() - 1.0
    }
}

/// Two minutes of a CPU's load, a reading a second, ending at `last`: a floor
/// of background work, a little uneven, and bursts when something runs, each
/// fading over a few seconds.
fn load(seed: u64, last: f64, floor: f64) -> History {
    let mut dice = Dice::new(seed);
    let (mut h, mut level, mut burst) = (History::default(), floor, 0.0);
    for _ in 0..119 {
        level += 0.3 * (floor - level) + 0.25 * floor * dice.wobble();
        if dice.roll() < 0.06 {
            burst += 8.0 + 40.0 * dice.roll() * dice.roll();
        }
        burst *= 0.7;
        h.add((level + burst).clamp(0.0, 100.0));
    }
    h.add(last);
    h
}

/// Two minutes of a GPU at steady work, ending at `last`: near it, a little
/// uneven, now and then dipping for a second or two between batches; or, from
/// `began` (the reading it began at and how busy before), idle until then.
fn work(seed: u64, last: f64, began: Option<(usize, f64)>) -> History {
    let mut dice = Dice::new(seed);
    let (mut h, mut dip) = (History::default(), 0);
    for i in 0..119 {
        let v = match began {
            Some((at, idle)) if i < at => idle * (1.0 + 0.6 * dice.wobble()),
            Some((at, _)) if i < at + 3 => last * (i + 1 - at) as f64 / 4.0,
            _ => {
                if dip == 0 && dice.roll() < 0.035 {
                    dip = 1 + (dice.roll() * 2.5) as usize;
                }
                if dip > 0 {
                    dip -= 1;
                    last * (0.45 + 0.3 * dice.roll())
                } else {
                    last * (1.0 + 0.05 * dice.wobble())
                }
            }
        };
        h.add(v.clamp(0.0, 100.0));
    }
    h.add(last);
    h
}

/// Two minutes of a network link, in bytes a second, ending at `last`
/// megabytes a second: next to nothing, a short burst now and then, and a
/// long transfer running since reading `since`, uneven as TCP is.
fn transfer(seed: u64, last: f64, since: usize) -> History {
    let mut dice = Dice::new(seed);
    let (mut h, mut burst, mut size) = (History::default(), 0, 0.0);
    for i in 0..119 {
        let mb = if i >= since {
            let ramp = ((i + 1 - since) as f64 / 3.0).min(1.0);
            last * ramp * (1.0 + 0.12 * dice.wobble())
        } else {
            if burst == 0 && dice.roll() < 0.05 {
                burst = 1 + (dice.roll() * 3.0) as usize;
                size = last * (0.15 + 0.5 * dice.roll());
            }
            if burst > 0 {
                burst -= 1;
                size * (1.0 + 0.2 * dice.wobble())
            } else {
                0.05 + 0.4 * dice.roll()
            }
        };
        h.add(mb.max(0.0) * 1e6);
    }
    h.add(last * 1e6);
    h
}

/// A Mac mini under light load. Sample data only: nothing is read from this machine.
fn demo_local() -> LocalSnapshot {
    const GIB: f64 = 1_073_741_824.0;
    LocalSnapshot {
        model: "Mac mini".into(),
        chip: "Apple M4 Pro".into(),
        uptime: 3.0 * 86_400.0 + 6.0 * 3_600.0,
        cpu: 23.0,
        gpu: 41.0,
        groups: vec![
            CoreGroup { kind: CoreKind::Performance, loads: vec![38.0, 31.0, 27.0, 22.0, 19.0, 15.0, 12.0, 9.0, 7.0, 6.0] },
            CoreGroup { kind: CoreKind::Efficiency, loads: vec![44.0, 36.0, 29.0, 21.0] },
        ],
        load_average: 3.12,
        gpu_cores: 20,
        gpu_memory: 6.4 * GIB,
        mem_total: 64.0 * GIB,
        mem_app: 26.0 * GIB,
        mem_wired: 6.5 * GIB,
        mem_compressed: 7.2 * GIB,
        swap: 0.0,
        mem_pressure: 1,
        net_down: 84_300_000.0,
        net_up: 12_600_000.0,
        disk_total: 2.0e12,
        disk_free: 1.24e12,
        disk_read: 41_000_000.0,
        disk_write: 9_800_000.0,
        chip_temp: 48.0,
        ssd_temp: 39.0,
        power: 32.0,
        fan: 1350.0,
        cpu_history: load(1, 23.0, 15.0),
        gpu_history: work(2, 41.0, Some((46, 6.0))),
        down_history: transfer(3, 84.3, 64),
        up_history: transfer(4, 12.6, 92),
        ..Default::default()
    }
}

/// Four DGX Sparks serving a model and a PC with an RTX 5090, one of them hot.
fn demo_fleet() -> Vec<Unit> {
    // Whole-machine power of a Spark, roughly: GPU + CPU + 20 W.
    let spark = |n: u32, role: &str, gpu: f64, temp: f64, power: f64, cpu: f64, mem: f64| Unit {
        id: format!("spark{n}"),
        name: format!("DGX-Spark{n}"),
        unified_memory: true,
        role: role.into(),
        online: true,
        gpu: Some(gpu),
        gpu_temp: Some(temp),
        gpu_power: Some(power),
        system_power: Some((power + 6.0 + cpu * 0.3 + 20.0).round()),
        cpu: Some(cpu),
        mem_used: Some(mem),
        mem_total: Some(124_608.0),
        ..Default::default()
    };
    let mut head = spark(0, "head", 92.0, 71.0, 108.0, 18.0, 98_304.0);
    head.llm = vec![Llm {
        model: "DeepSeek-V4.1-Flash".into(),
        generating: 186.4,
        prefilling: 9_420.0,
        running: 4,
        waiting: 1,
        ttft: Some(0.82),
        cache_hit: Some(0.94),
        context: Some(412_000.0),
        prompt_total: Some(2_731_000_000.0),
        generated_total: Some(48_600_000.0),
        ..Llm::default()
    }];
    let mut hot = spark(2, "worker", 95.0, 86.0, 114.0, 15.0, 101_400.0);
    hot.alert = Alert::Warning;
    let pc = Unit {
        id: "pc".into(),
        name: "RTX5090".into(),
        role: "standalone".into(),
        online: true,
        gpu: Some(64.0),
        gpu_temp: Some(58.0),
        gpu_power: Some(342.0),
        system_power: Some(436.0),
        cpu: Some(21.0),
        mem_used: Some(19_800.0),
        mem_total: Some(32_607.0),
        ..Default::default()
    };
    vec![
        head,
        spark(1, "worker", 88.0, 69.0, 104.0, 12.0, 96_200.0),
        hot,
        spark(3, "worker", 79.0, 64.0, 96.0, 10.0, 94_800.0),
        pc,
    ]
}

fn invent(m: &mut crate::metrics::LocalSnapshot) {
    m.cpu = 100.0;
    m.gpu = 100.0;
    m.net_down = 112_400_000.0;
    m.net_up = 118_000_000.0;
    m.mem_pressure = 2;
    m.chip_temp = 93.0;
    m.power = 142.0;
    m.fan = 4900.0;
    m.cpu_history = load(1, 100.0, 62.0);
    m.gpu_history = work(2, 100.0, None);
}

fn demo_units() -> Vec<Unit> {
    let spark = |n: u32, role: &str, gpu: f64, temp: f64, power: f64, cpu: f64, mem: f64| Unit {
        id: format!("d{n}"),
        name: format!("DGX-Spark{n}"),
        unified_memory: true,
        role: role.into(),
        online: true,
        gpu: Some(gpu),
        gpu_temp: Some(temp),
        gpu_power: Some(power),
        cpu: Some(cpu),
        mem_used: Some(mem),
        mem_total: Some(124_608.0),
        ..Default::default()
    };
    let mut a = spark(0, "head", 100.0, 78.0, 118.0, 34.0, 118_721.0);
    a.llm = vec![Llm {
        model: "DeepSeek-V4.1-Flash-Instruct-Long-Name-FP8".into(),
        generating: 142.6,
        prefilling: 12_840.0,
        running: 3,
        waiting: 2,
        ttft: Some(1.4),
        kv_cache: Some(0.63),
        prompt_total: Some(1_204_000_000.0),
        generated_total: Some(21_300_000.0),
        ..Llm::default()
    }];
    let mut b = spark(1, "worker", 96.0, 91.0, 112.0, 8.0, 115_214.0);
    b.alert = Alert::Critical;
    let mut c = spark(2, "worker", 41.0, 64.0, 71.0, 100.0, 121_900.0);
    c.alert = Alert::Warning;
    let d = Unit { id: "d3".into(), name: "DGX-Spark3".into(), unified_memory: true, role: "worker".into(), ..Default::default() };
    let e = Unit {
        id: "d4".into(),
        name: "RTX5090".into(),
        role: "standalone".into(),
        online: true,
        gpu: Some(3.0),
        gpu_temp: Some(28.0),
        gpu_power: Some(16.0),
        cpu: Some(0.0),
        mem_used: Some(1012.0),
        mem_total: Some(32_607.0),
        ..Default::default()
    };
    vec![a, b, c, d, e]
}

/// A layout with every kind of widget, in several sizes.
fn showcase(board: Board) -> Vec<Placed> {
    use Widget::*;
    let p = Placed::new;
    let weather = Kind::Weather.widget();
    let stocks = Stocks { symbols: Vec::new() };
    let media = Widget::media(String::new());
    match board {
        Board::Strip => vec![
            p(Claude, [0, 0], [4, 4]),
            p(ClaudeUsage, [4, 0], [4, 2]),
            p(ClaudeTokens, [4, 2], [4, 2]),
            p(Llm, [8, 0], [4, 4]),
            p(weather, [12, 0], [4, 2]),
            p(stocks, [12, 2], [4, 2]),
            p(media, [16, 0], [4, 4]),
        ],
        Board::Standing => vec![
            p(Clock, [0, 0], [4, 2]),
            p(Claude, [0, 2], [4, 4]),
            p(ClaudeUsage, [0, 6], [4, 2]),
            p(ClaudeTokens, [0, 8], [4, 2]),
            p(Llm, [0, 10], [4, 3]),
            p(weather, [0, 13], [4, 2]),
            p(stocks, [0, 15], [4, 2]),
            p(media, [0, 17], [4, 3]),
        ],
        Board::Square => vec![p(Claude, [0, 0], [4, 2]), p(weather, [0, 2], [2, 2]), p(stocks, [2, 2], [2, 2])],
        Board::Panel(_) => crate::layout::refit(board.model(), &showcase(board.model()), board),
    }
}

/// A made-up picture for media widgets with nothing chosen: hills at dusk,
/// drawn here so the sample pictures need no photograph.
fn demo_picture((w, h): (u32, u32)) -> Option<tiny_skia::Pixmap> {
    use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, RadialGradient, Rect, SpreadMode, Transform};
    let mut pixmap = Pixmap::new(w, h)?;
    let (wf, hf) = (w as f32, h as f32);
    let rgb = |c: u32| Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255);
    let shaded = |shader| Paint { shader, anti_alias: true, ..Paint::default() };
    // The sky, deep blue above to warm at the horizon.
    let sky = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, hf * 0.72),
        vec![
            GradientStop::new(0.0, rgb(0x1B2447)),
            GradientStop::new(0.45, rgb(0x5B3F7A)),
            GradientStop::new(0.8, rgb(0xE07A5F)),
            GradientStop::new(1.0, rgb(0xFFC285)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    pixmap.fill_rect(Rect::from_xywh(0.0, 0.0, wf, hf)?, &shaded(sky), Transform::identity(), None);
    // The sun, low, with its glow.
    let (sx, sy, sr) = (wf * 0.64, hf * 0.6, wf.min(hf) * 0.075);
    let glow = RadialGradient::new(
        Point::from_xy(sx, sy),
        0.0,
        Point::from_xy(sx, sy),
        sr * 4.0,
        vec![GradientStop::new(0.0, Color::from_rgba8(255, 214, 160, 150)), GradientStop::new(1.0, Color::from_rgba8(255, 214, 160, 0))],
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    pixmap.fill_rect(Rect::from_xywh(0.0, 0.0, wf, hf)?, &shaded(glow), Transform::identity(), None);
    let sun = PathBuilder::from_circle(sx, sy, sr)?;
    pixmap.fill_path(&sun, &shaded(tiny_skia::Shader::SolidColor(rgb(0xFFE6BF))), FillRule::Winding, Transform::identity(), None);
    // Three ridges, far to near, each lower and darker.
    let ridges: [(f32, f32, f32, u32); 3] = [(0.62, 0.07, 1.0, 0x8A5C86), (0.72, 0.08, 2.3, 0x4E3866), (0.84, 0.06, 4.1, 0x231D3A)];
    for (base, height, phase, color) in ridges {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, hf);
        let steps = 48;
        for i in 0..=steps {
            let x = i as f32 / steps as f32;
            let rise = (x * 5.1 + phase).sin() * 0.55 + (x * 11.7 + phase * 1.7).sin() * 0.3 + (x * 23.0 + phase).sin() * 0.15;
            pb.line_to(x * wf, hf * (base - height * rise));
        }
        pb.line_to(wf, hf);
        pb.close();
        pixmap.fill_path(&pb.finish()?, &shaded(tiny_skia::Shader::SolidColor(rgb(color))), FillRule::Winding, Transform::identity(), None);
    }
    Some(pixmap)
}

/// Where the made-up time is 14:32 in Chicago: here, and the other places clocks name in the pictures.
fn demo_zones(chinese: bool) -> crate::zones::Book {
    use crate::zones::{Place, Report};
    let at = |en: &str, zh: &str, hours: i32| Report::Ready(Place { name: (if chinese { zh } else { en }).into(), offset: hours * 3600 });
    crate::zones::Book::from([
        (String::new(), at("Chicago", "芝加哥", -6)),
        ("London".into(), at("London", "伦敦", 0)),
        ("Tokyo".into(), at("Tokyo", "东京", 9)),
        ("Beijing".into(), at("Beijing", "北京", 8)),
        ("New York".into(), at("New York", "纽约", -5)),
    ])
}

/// The real time in the places the clocks of `items` name, waiting up to 8 seconds for those looked up.
fn real_zones(items: &[Placed], lang: crate::i18n::Lang) -> crate::zones::Book {
    let places: Vec<String> = items.iter().flat_map(|p| p.widget.places()).collect();
    let client = crate::zones::Client::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let book = client.book(&places, lang, LocalTime::now().unix);
        if Instant::now() >= deadline || !book.values().any(|r| *r == crate::zones::Report::Looking) {
            return book;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Real weather, air and quotes for the widgets of `items`, waiting up to 15 seconds for them.
fn fetch_feeds(items: &[Placed], lang: crate::i18n::Lang) -> (weather::Book, stocks::Book, air::Book) {
    let (mut cities, mut symbols, mut airs) = (Vec::new(), Vec::new(), Vec::new());
    for p in items {
        match &p.widget {
            Widget::Weather { city, .. } | Widget::Sun { city } | Widget::Sky { city } => cities.push(city.trim().to_string()),
            Widget::AirQuality { city } => airs.push(city.trim().to_string()),
            Widget::Stocks { symbols: s } if s.is_empty() => symbols.extend(DEFAULT_SYMBOLS.iter().map(|s| s.to_string())),
            Widget::Stocks { symbols: s } => symbols.extend(s.iter().cloned()),
            _ => {}
        }
    }
    let (mut w, mut q, mut a) = (weather::Client::new(), stocks::Client::new(), air::Client::new());
    let some = !cities.is_empty() || !symbols.is_empty() || !airs.is_empty();
    w.set(cities, lang);
    q.set(symbols);
    a.set(airs, lang);
    let deadline = Instant::now() + Duration::from_secs(15);
    while some && Instant::now() < deadline {
        let done = w.book().values().all(|r| !matches!(r, Report::Loading))
            && q.book().values().all(Option::is_some)
            && a.book().values().all(|r| !matches!(r, air::Report::Loading));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    (w.book(), q.book(), a.book())
}

/// Five minutes of a model server's generation, a reading a second, made up
/// the way one works: requests come and go, each writing a little slower the
/// more run beside it and the longer it gets, the others stalling while a new
/// prompt is read, the count a little uneven from one second to the next.
/// Scaled to end at `now`, with four requests running.
fn demo_generation(now: f64) -> Vec<f64> {
    // When each request comes, in seconds; how many tokens it writes; how much
    // of that second the others stall while its prompt is read.
    const REQUESTS: [(usize, f64, f64); 16] = [
        (0, 1400.0, 0.0),
        (0, 3800.0, 0.0),
        (8, 900.0, 0.35),
        (31, 2600.0, 0.5),
        (47, 600.0, 0.2),
        (70, 5200.0, 0.6),
        (96, 1200.0, 0.3),
        (118, 800.0, 0.25),
        (166, 4300.0, 0.55),
        (172, 3100.0, 0.4),
        (190, 700.0, 0.2),
        (214, 6000.0, 0.5),
        (236, 1500.0, 0.3),
        (251, 5000.0, 0.45),
        (268, 4200.0, 0.35),
        (281, 3000.0, 0.3),
    ];
    let mut dice = Dice::new(5);
    // Each request running: the tokens it has left to write, and has written.
    let mut running: Vec<(f64, f64)> = Vec::new();
    let mut readings = Vec::with_capacity(300);
    for t in 0..300 {
        let mut stall: f64 = 0.0;
        for &(at, tokens, reading) in &REQUESTS {
            if at == t {
                running.push((tokens, 0.0));
                stall += reading;
            }
        }
        let each = 58.0 * (1.0 - 0.06 * running.len().saturating_sub(1) as f64);
        let mut total = 0.0;
        for (left, written) in &mut running {
            let speed = each * (1.0 - stall.min(0.9)) * (1.0 - 0.12 * (*written / 5000.0).min(1.0));
            let done = speed.min(*left);
            (*left, *written, total) = (*left - done, *written + done, total + done);
        }
        running.retain(|(left, _)| *left > 0.5);
        readings.push(total * (1.0 + 0.06 * dice.wobble()));
    }
    let before = readings[290..299].iter().sum::<f64>() / 9.0;
    let scale = if before > 0.0 { now / before } else { 0.0 };
    for v in &mut readings {
        *v *= scale;
    }
    if let Some(last) = readings.last_mut() {
        *last = now;
    }
    readings
}

/// Chicago on a cold, partly cloudy afternoon. Sample data only.
fn demo_forecast(chinese: bool) -> Forecast {
    let hours = [(14, -1.0, Sky::PartlyCloudy), (15, -0.6, Sky::PartlyCloudy), (16, -1.4, Sky::Overcast), (17, -2.2, Sky::Overcast), (18, -2.9, Sky::Snow), (19, -3.3, Sky::Snow)];
    let days = [(4, 1.4, -2.0, Sky::PartlyCloudy), (5, 4.5, -3.0, Sky::Snow), (6, 6.5, 0.0, Sky::Overcast), (0, 6.7, 2.6, Sky::Rain), (1, 12.7, 6.5, Sky::Clear), (2, 12.0, 0.8, Sky::Thunder)];
    // Chicago in the middle of December: the days still shortening by a few seconds.
    let december_17 = crate::timefmt::days_from_civil(2026, 12, 17);
    let suns = [(7 * 60 + 14, 16 * 60 + 21, 32_826.0), (7 * 60 + 15, 16 * 60 + 21, 32_814.0), (7 * 60 + 15, 16 * 60 + 22, 32_806.0)];
    Forecast {
        place: if chinese { "芝加哥" } else { "Chicago" }.into(),
        latitude: 41.85,
        longitude: -87.65,
        offset: -6 * 3600,
        temp: -1.0,
        sky: Sky::PartlyCloudy,
        day: true,
        hours: hours.iter().map(|&(hour, temp, sky)| Hour { hour, temp, sky, day: hour < 17 }).collect(),
        days: days.iter().map(|&(weekday, high, low, sky)| Day { weekday, high, low, sky }).collect(),
        suns: suns
            .iter()
            .enumerate()
            .map(|(i, &(rise, set, daylight))| Sun { day: december_17 + i as i64, rise: Some(rise * 60), set: Some(set * 60), daylight })
            .collect(),
    }
}

/// Fair air in Chicago, a little worse for a few hours yesterday evening: the
/// index each hour from a day before `now` to a day after. Sample data only.
fn demo_air(now: &LocalTime, chinese: bool) -> Air {
    let hour = now.wall_seconds() / 3600 * 3600;
    let hours = (-24..=24)
        .map(|i: i64| {
            let f = i as f64;
            let aqi = 36.0 + 12.0 * (f * 0.26).sin() + 9.0 * (f * 0.61 + 1.0).sin() + 22.0 * (-((f + 17.0) / 3.0).powi(2)).exp();
            (hour + i * 3600, aqi.max(8.0).round())
        })
        .collect();
    Air {
        place: if chinese { "芝加哥" } else { "Chicago" }.into(),
        offset: -6 * 3600,
        aqi: 42.0,
        pm2_5: Some(9.8),
        pm10: Some(16.0),
        ozone: Some(54.0),
        nitrogen_dioxide: Some(21.0),
        hours,
    }
}

/// A few quotes through a trading day. Sample data only, not real prices.
fn demo_quotes() -> stocks::Book {
    let quote = |symbol: &str, name: &str, previous: f64, price: f64, seed: f64| {
        let n = 60;
        let points = (0..=n)
            .map(|i| {
                let f = i as f64 / n as f64;
                let drift = previous + (price - previous) * f;
                let wobble = (previous * 0.004) * ((f * 9.0 + seed).sin() + 0.5 * (f * 23.0 + seed).sin()) * (1.0 - f);
                ((f * 0.8) as f32, drift + wobble)
            })
            .collect();
        (symbol.to_string(), Some(Quote { symbol: symbol.into(), name: name.into(), price, previous, points, open: true }))
    };
    [
        quote("^GSPC", "S&P 500", 7196.6, 7301.3, 0.3),
        quote("^IXIC", "NASDAQ Composite", 24410.2, 24876.5, 1.1),
        quote("AAPL", "Apple Inc.", 328.73, 337.76, 2.0),
        quote("NVDA", "NVIDIA Corporation", 145.9, 141.2, 3.1),
    ]
    .into_iter()
    .collect()
}

/// Sample token counts: a busy week, busier today.
fn demo_tokens() -> crate::claude_tokens::Stats {
    use crate::claude_tokens::{Count, Stats};
    let day = |k: f64| Count {
        input: (2_000.0 * k) as u64,
        output: (1_000_000.0 * k) as u64,
        cache_write: (4_000_000.0 * k) as u64,
        cache_read: (160_000_000.0 * k) as u64,
        cost: 85.0 * k,
        unpriced: 0,
    };
    let days = [day(1.6), day(0.9), day(1.1), day(0.5), day(1.3), day(0.8), day(0.7)];
    let models = vec![("claude-opus-5-5".into(), day(1.4)), ("claude-haiku-5-5".into(), day(0.2))];
    Stats { days, month: day(24.3), models }
}

/// Sample usage: well into the 5-hour window, the week past half.
fn demo_usage(now: i64) -> crate::claude_usage::Reading {
    use crate::claude_usage::{Limit, Reading, Usage, Window};
    let week = Some(now + 3 * 86_400 + 5 * 3600);
    let limits = vec![
        Limit { window: Window::Session, percent: 38.0, resets_at: Some(now + 2 * 3600 + 40 * 60) },
        Limit { window: Window::Week, percent: 61.0, resets_at: week },
        Limit { window: Window::WeekOf("Fable".into()), percent: 12.0, resets_at: week },
    ];
    Reading { usage: Some(Usage { limits, fetched: now * 1000 - 60_000, warning: 75.0, critical: 90.0 }), problem: None }
}

/// Sample Codex tokens: mostly read from the cache, as Codex's are.
fn demo_codex_tokens() -> crate::claude_tokens::Stats {
    use crate::claude_tokens::{Count, Stats};
    let day = |k: f64| {
        let (input, output, cache_read) = ((900_000.0 * k) as u64, (140_000.0 * k) as u64, (11_000_000.0 * k) as u64);
        Count { input, output, cache_write: 0, cache_read, cost: 0.0, unpriced: input + output + cache_read }
    };
    let days = [day(1.3), day(0.6), day(1.0), day(0.0), day(0.4), day(1.5), day(0.8)];
    let models = vec![("GPT-6-Luna".into(), day(1.1)), ("GPT-5.6-Terra".into(), day(0.2))];
    Stats { days, month: day(19.2), models }
}

/// Sample Codex usage: a ChatGPT plan's 5-hour window and week.
fn demo_codex_usage(now: i64) -> crate::claude_usage::Reading {
    use crate::claude_usage::{Limit, Reading, Usage, Window};
    let limits = vec![
        Limit { window: Window::Session, percent: 22.0, resets_at: Some(now + 3 * 3600 + 10 * 60) },
        Limit { window: Window::Week, percent: 47.0, resets_at: Some(now + 4 * 86_400 + 2 * 3600) },
    ];
    Reading { usage: Some(Usage { limits, fetched: now * 1000 - 60_000, warning: 75.0, critical: 90.0 }), problem: None }
}

/// Codex threads in several states, `now` in Unix milliseconds. Sample data only.
fn demo_threads(now: i64, chinese: bool) -> Vec<crate::claude::Session> {
    use crate::claude::{Session, Source, State};
    let names: [&str; 4] = if chinese {
        ["把解析器移植到 Rust", "给网站加深色模式", "写发布说明", "查一下内存泄漏"]
    } else {
        ["Port the parser to Rust", "Dark mode for the site", "Write the release notes", "Find the memory leak"]
    };
    let s = |i: usize, folder: &str, source: Source, state: State, ago: i64| Session {
        id: i.to_string(),
        pid: 0,
        name: names[i].into(),
        cwd: format!("/Users/me/Code/{folder}"),
        source,
        state,
        since: now - ago * 1000,
    };
    vec![
        s(0, "parser", Source::CodexApp, State::Replied, 90),
        s(1, "website", Source::CodexApp, State::Working, 140),
        s(3, "api-server", Source::Terminal, State::Working, 35),
        s(2, "fleetstrip", Source::VsCode, State::Idle, 5400),
    ]
}

/// Claude Code sessions in several states, `now` in Unix milliseconds. Sample data only.
fn demo_sessions(now: i64, chinese: bool) -> Vec<crate::claude::Session> {
    use crate::claude::{Session, Source, State};
    let names: [&str; 5] = if chinese {
        ["加快测试速度", "小组件系统设计", "修复 CI 矩阵", "Hey Koko 接入 computer use", "整理更新日志"]
    } else {
        ["Speed up the tests", "Design a widget system", "Fix the CI matrix", "Computer use in Hey Koko", "Tidy the changelog"]
    };
    let s = |i: usize, folder: &str, source: Source, state: State, ago: i64| Session {
        id: i.to_string(),
        pid: 0,
        name: names[i].into(),
        cwd: format!("/Users/me/Code/{folder}"),
        source,
        state,
        since: now - ago * 1000,
    };
    vec![
        s(0, "api-server", Source::VsCode, State::Replied, 40),
        s(2, "ci", Source::Terminal, State::Replied, 320),
        s(1, "fleetstrip", Source::VsCode, State::Working, 200),
        s(3, "hey-koko", Source::VsCode, State::Working, 65),
        s(4, "website", Source::VsCode, State::Idle, 7200),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_widget_has_a_picture_of_its_own() {
        let jobs = widget_jobs("w/{}.png", Some("all"), None).unwrap();
        assert_eq!(jobs.len(), Kind::LOCAL.len() + Kind::FLEET.len() + Kind::OTHER.len());
        let mut files: Vec<&str> = jobs.iter().map(|(f, _, _)| f.as_str()).collect();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), jobs.len(), "{files:?}");
        assert!(files.contains(&"w/claude-usage.png") && files.contains(&"w/this-mac.png"), "{files:?}");
        assert!(files.contains(&"w/codex.png") && files.contains(&"w/codex-tokens.png"), "{files:?}");
        // Each at a size it is drawn at.
        for (_, kind, size) in &jobs {
            assert!(kind.sizes().allows(*size), "{kind:?} {size:?}");
        }
        assert_eq!(widget_jobs("cpu.png", Some("cpu"), Some([2, 2])).unwrap(), [("cpu.png".to_string(), Kind::Cpu, [2, 2])]);
        assert!(widget_jobs("disk.png", Some("disk"), Some([4, 2])).is_err());
        assert!(widget_jobs("teapot.png", Some("teapot"), None).is_err());
        // All of them need somewhere to go each.
        assert!(widget_jobs("w.png", Some("all"), None).is_err());
    }

    #[test]
    fn the_sample_generation_ends_where_the_server_is() {
        let g = demo_generation(186.4);
        assert_eq!(g.len(), 300);
        assert_eq!(g[299], 186.4);
        // Never below nothing, and not far above the end: requests come and go.
        assert!(g.iter().all(|v| *v >= 0.0 && *v < 186.4 * 1.2), "{g:?}");
        assert!(g.iter().any(|v| *v < 186.4 * 0.4), "{g:?}");
        assert!(demo_generation(0.0).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_widget_is_cut_out_to_its_card() {
        let mut picture = tiny_skia::Pixmap::new(400, 400).unwrap();
        picture.fill(tiny_skia::Color::WHITE);
        let r = crate::render::Rect::new(16.0, 16.0, 100.0, 50.0);
        let card = cut_out(&picture, r, 2.0).unwrap();
        assert_eq!((card.width(), card.height()), (204, 104));
        // Nothing beyond the rounded corners, the picture inside.
        assert_eq!(card.pixel(1, 1).unwrap().alpha(), 0);
        assert_eq!(card.pixel(102, 52).unwrap().alpha(), 255);
    }
}
