//! Layouts: which widgets a picture shows, and where. Every picture is a grid
//! of nearly square cells, about 81 units a side with 14 between them, inside
//! a margin of 16: 20 x 4 cells on the strip, 4 x 20 standing, 4 x 4 in the
//! square, and on panels of other shapes as many as their shape has room for.
//! A widget covers a block of cells in one of the sizes it is drawn for, and
//! widgets never overlap. Layouts belong to desktops (`desktop`): each desktop
//! has one for each picture, and one not made yet is fitted from the strip's.

use crate::config::TemperatureUnit;
use crate::render::Rect;
use serde::{Deserialize, Deserializer, Serialize};

pub const MARGIN: f32 = 16.0;
pub const GAP: f32 = 14.0;

/// From one cell to the next, about: what a picture's grid is counted by.
const PITCH: f32 = 95.5;

/// One of the pictures FleetStrip draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Board {
    /// A panel of 1920 x 400 lying down.
    Strip,
    /// The same standing on its end, 400 x 1920.
    Standing,
    /// A square, 400 x 400: in the floating window, or on a square panel.
    Square,
    /// A panel of another shape, lying or standing.
    Panel(Shape),
}

/// The size in layout units of a panel's picture that is neither the strip nor square.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    width: u16,
    height: u16,
}

impl Board {
    /// The pictures with a layout of their own in every desktop.
    pub const ALL: [Board; 3] = [Board::Strip, Board::Standing, Board::Square];

    /// The picture for a panel of `width` x `height` pixels, as it is mounted.
    /// Its short side is four cells, so text comes out about as large on any
    /// panel as its height allows; two on the lowest, where four could not be read.
    /// The long side is an even number of cells, as most widgets are two or four
    /// wide: where square cells come to an odd one, there is one more, and each
    /// is a little higher than wide.
    /// Panels of only a few cells keep an odd one, for their text is small already.
    pub fn of(width: u32, height: u32) -> Board {
        let (width, height) = (width.max(1), height.max(1));
        match (width, height) {
            (1920, 400) => Board::Strip,
            (400, 1920) => Board::Standing,
            _ if width == height => Board::Square,
            _ => {
                let short = width.min(height);
                let long = width.max(height);
                let units = |cells: f32| cells * PITCH + 2.0 * MARGIN - GAP;
                // Pixels per unit with square cells, and with one cell more along the panel.
                let square = short as f32 / units(if short < 200 { 2.0 } else { 4.0 });
                let along = ((long as f32 / square - 2.0 * MARGIN + GAP) / PITCH).round();
                let scale = if along > 8.0 && along % 2.0 != 0.0 { long as f32 / units(along + 1.0) } else { square };
                let of = |side: u32| (side as f32 / scale).round().min(8000.0) as u16;
                Board::Panel(Shape { width: of(width), height: of(height) })
            }
        }
    }

    /// The picture's size in layout units.
    pub fn size(self) -> (u32, u32) {
        match self {
            Board::Strip => (1920, 400),
            Board::Standing => (400, 1920),
            Board::Square => (400, 400),
            Board::Panel(s) => (s.width as u32, s.height as u32),
        }
    }

    /// Columns and rows of cells.
    pub fn grid(self) -> (u8, u8) {
        let cells = |units: u32| ((units as f32 - 2.0 * MARGIN + GAP) / PITCH).round().clamp(1.0, 80.0) as u8;
        let (w, h) = self.size();
        (cells(w), cells(h))
    }

    /// Whether the picture is at least as wide as it is high.
    pub fn lying(self) -> bool {
        let (w, h) = self.size();
        w >= h
    }

    /// The picture a layout for this one is fitted from until it has one of its own.
    pub fn model(self) -> Board {
        match self {
            Board::Panel(_) if self.lying() => Board::Strip,
            Board::Panel(_) => Board::Standing,
            _ => self,
        }
    }

    /// A picture with a grid of this name, None if it is none.
    pub fn of_grid(name: &str) -> Option<Board> {
        let (cols, rows) = name.split_once('x')?;
        let units = |cells: &str| {
            let cells = cells.parse::<u8>().ok().filter(|n| (1..=80).contains(n))?;
            Some((cells as f32 * PITCH + 2.0 * MARGIN - GAP).round() as u16)
        };
        Some(Board::Panel(Shape { width: units(cols)?, height: units(rows)? }))
    }

    /// What the settings call the layout of a panel's shape, by its grid:
    /// "12x4". Panels of nearly the same shape share it.
    pub fn grid_name(self) -> String {
        let (cols, rows) = self.grid();
        format!("{cols}x{rows}")
    }

    /// Distance from one cell to the next, across and down.
    fn pitch(self) -> (f32, f32) {
        let (w, h) = self.size();
        let (cols, rows) = self.grid();
        ((w as f32 - 2.0 * MARGIN + GAP) / cols as f32, (h as f32 - 2.0 * MARGIN + GAP) / rows as f32)
    }

    /// Where a block of cells is drawn. Edges fall on whole units, so cards
    /// stay sharp at one pixel per unit.
    pub fn rect(self, at: [u8; 2], size: [u8; 2]) -> Rect {
        let (px, py) = self.pitch();
        let x0 = (MARGIN + at[0] as f32 * px).round();
        let y0 = (MARGIN + at[1] as f32 * py).round();
        let x1 = (MARGIN + (at[0] + size[0]) as f32 * px - GAP).round();
        let y1 = (MARGIN + (at[1] + size[1]) as f32 * py - GAP).round();
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// The cell under a point in layout units, held inside the grid.
    pub fn cell_at(self, x: f32, y: f32) -> [u8; 2] {
        let (px, py) = self.pitch();
        let (cols, rows) = self.grid();
        let col = ((x - MARGIN + GAP / 2.0) / px).floor().clamp(0.0, cols as f32 - 1.0);
        let row = ((y - MARGIN + GAP / 2.0) / py).floor().clamp(0.0, rows as f32 - 1.0);
        [col as u8, row as u8]
    }

    /// Where a block of cells goes whose middle is at a point in layout units: the
    /// nearest place inside the grid. None if the grid is too small for it.
    pub fn nearest(self, x: f32, y: f32, size: [u8; 2]) -> Option<[u8; 2]> {
        let (px, py) = self.pitch();
        let (cols, rows) = self.grid();
        let place = |v: f32, pitch: f32, size: u8, cells: u8| {
            let start = (v - MARGIN + GAP / 2.0) / pitch - size as f32 / 2.0;
            Some(start.round().clamp(0.0, cells.checked_sub(size)? as f32) as u8)
        };
        Some([place(x, px, size[0], cols)?, place(y, py, size[1], rows)?])
    }

    /// Whether a block of cells lies inside the grid.
    pub fn holds(self, at: [u8; 2], size: [u8; 2]) -> bool {
        let (cols, rows) = self.grid();
        size[0] > 0 && size[1] > 0 && at[0] as u16 + size[0] as u16 <= cols as u16 && at[1] as u16 + size[1] as u16 <= rows as u16
    }
}

/// The layouts FleetStrip comes with, which a desktop has until they are changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// This machine next to the machines of the fleet.
    Fleet,
    /// This machine alone.
    Alone,
}

/// What a widget shows, with its options.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "widget", rename_all = "kebab-case")]
pub enum Widget {
    Clock,
    /// The time on a dial, with hands: of this Mac, or of `city`, a city or a time zone such as Asia/Tokyo.
    AnalogClock {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        city: String,
    },
    /// The time in a few cities, a dial for each; "" is this Mac's.
    WorldClock {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cities: Vec<String>,
    },
    Cpu,
    Gpu,
    Memory,
    /// Temperature, power and fan.
    Sensors,
    Network,
    Disk,
    /// The time and this machine's load in one card, to sit next to the fleet.
    ThisMac,
    /// How many machines answer, what they draw, what their LLM servers do.
    Fleet,
    /// One machine of the fleet, by the name it is shown with.
    Machine {
        #[serde(default)]
        name: String,
    },
    /// The machines no `Machine` widget shows; more than fit take turns.
    Machines,
    /// What the fleet's LLM servers do: tokens per second, requests, latency.
    Llm,
    /// Weather where `city` is; left empty, where this Mac's time zone is.
    /// Temperatures in `unit`; left out, as the settings' `[weather]` says.
    Weather {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        city: String,
        #[serde(default, skip_serializing_if = "TemperatureUnit::is_auto")]
        unit: TemperatureUnit,
    },
    /// Quotes for ticker symbols as Yahoo Finance writes them: AAPL, ^GSPC, 600519.SS.
    Stocks {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        symbols: Vec<String>,
    },
    /// When the sun rises and sets where `city` is; left empty, where this Mac's time zone is.
    Sun {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        city: String,
    },
    /// How clean the air is where `city` is; left empty, where this Mac's time zone is.
    AirQuality {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        city: String,
    },
    /// The Claude Code sessions on this Mac, and which have replied.
    Claude,
    /// How much of the Claude plan's limits is used, as Claude Code's /usage shows it.
    ClaudeUsage,
    /// How many tokens Claude Code used on this Mac, today and this week.
    ClaudeTokens,
    /// The Codex threads on this Mac, and which have replied.
    Codex,
    /// How much of the ChatGPT plan's Codex limits is used.
    CodexUsage,
    /// How many tokens Codex used on this Mac, today and this week.
    CodexTokens,
    /// The days until `date`: "YYYY-MM-DD", "MM-DD" for every year, or, left
    /// empty, the next New Year's Day. `title` names it, else a name of its own.
    Countdown {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        date: String,
    },
    /// This month's days in a grid, today marked; in Chinese, each day's lunar date under it.
    Calendar,
    /// Today in the Chinese calendar: the lunar date, the coming solar term and festivals.
    Lunar,
    /// The sky over `city` now: its stars and constellations, the moon and the
    /// planets; left empty, where this Mac's time zone is.
    Sky {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        city: String,
    },
    /// Pictures and videos from a folder, taking turns, or one file.
    Media {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        path: String,
        /// How long each picture is shown, in seconds. A video plays to its end.
        #[serde(default = "media_seconds", skip_serializing_if = "is_media_seconds")]
        seconds: u32,
        /// How each picture fills the card.
        #[serde(default, skip_serializing_if = "Fit::is_fill")]
        fit: Fit,
        /// In a random order rather than by name.
        #[serde(default, skip_serializing_if = "is_false")]
        shuffle: bool,
        /// How fast videos and moving pictures play.
        #[serde(default, skip_serializing_if = "Speed::is_normal")]
        speed: Speed,
    },
}

/// How a picture or a video fills its card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Fills the card, cut to its shape where it is wider or taller.
    #[default]
    Fill,
    /// Whole, with space beside it or above and below.
    Whole,
    /// Fills the card, stretched or squeezed to its shape.
    Stretch,
    /// Whole, on a blurred copy of itself that fills the card.
    Blur,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Fill, Fit::Whole, Fit::Stretch, Fit::Blur];

    fn is_fill(&self) -> bool {
        *self == Fit::Fill
    }

    /// Whether the picture is scaled to lie inside the card, rather than to cover it.
    pub fn inside(self) -> bool {
        matches!(self, Fit::Whole | Fit::Blur)
    }
}

/// Read as one of the names, or as earlier versions wrote it: `true` for
/// whole, `false` for filling. A name not known fills.
impl<'de> Deserialize<'de> for Fit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = Fit;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("\"fill\", \"whole\", \"stretch\" or \"blur\"")
            }
            fn visit_bool<E>(self, whole: bool) -> Result<Fit, E> {
                Ok(if whole { Fit::Whole } else { Fit::Fill })
            }
            fn visit_str<E>(self, s: &str) -> Result<Fit, E> {
                Ok(match s.trim().to_ascii_lowercase().as_str() {
                    "whole" => Fit::Whole,
                    "stretch" => Fit::Stretch,
                    "blur" => Fit::Blur,
                    _ => Fit::Fill,
                })
            }
        }
        d.deserialize_any(Visitor)
    }
}

/// How fast videos and moving pictures play, in hundredths of their own pace:
/// from a quarter to twice. Written as a number, such as 1.5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Speed(u16);

impl Speed {
    pub const NORMAL: Speed = Speed(100);
    /// The speeds the menu offers, fastest first.
    pub const CHOICES: [Speed; 5] = [Speed(200), Speed(150), Speed(100), Speed(50), Speed(25)];

    /// `times` their own pace, held between a quarter and twice.
    pub fn new(times: f64) -> Speed {
        let times = if times.is_finite() { times } else { 1.0 };
        Speed((times.clamp(0.25, 2.0) * 100.0).round() as u16)
    }

    pub fn times(self) -> f64 {
        self.0 as f64 / 100.0
    }

    fn is_normal(&self) -> bool {
        *self == Speed::NORMAL
    }
}

impl Default for Speed {
    fn default() -> Self {
        Speed::NORMAL
    }
}

/// As the menu writes it: 0.25×, 1×, 1.5×.
impl std::fmt::Display for Speed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}×", self.times())
    }
}

impl Serialize for Speed {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_f64(self.times())
    }
}

impl<'de> Deserialize<'de> for Speed {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = Speed;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number from 0.25 to 2")
            }
            fn visit_f64<E>(self, v: f64) -> Result<Speed, E> {
                Ok(Speed::new(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Speed, E> {
                Ok(Speed::new(v as f64))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Speed, E> {
                Ok(Speed::new(v as f64))
            }
        }
        d.deserialize_any(Visitor)
    }
}

/// How long a picture is shown unless the layout says otherwise.
pub const MEDIA_SECONDS: u32 = 10;

fn media_seconds() -> u32 {
    MEDIA_SECONDS
}

fn is_media_seconds(s: &u32) -> bool {
    *s == MEDIA_SECONDS
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The kinds of widget, without their options: what can be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Clock,
    AnalogClock,
    WorldClock,
    Cpu,
    Gpu,
    Memory,
    Sensors,
    Network,
    Disk,
    ThisMac,
    Fleet,
    Machine,
    Machines,
    Llm,
    Weather,
    Sun,
    AirQuality,
    Stocks,
    Claude,
    ClaudeUsage,
    ClaudeTokens,
    Codex,
    CodexUsage,
    CodexTokens,
    Countdown,
    Calendar,
    Lunar,
    Sky,
    Media,
}

/// The sizes a widget is drawn for, in cells.
pub enum Sizes {
    /// Exactly these, smallest first.
    List(&'static [[u8; 2]]),
    /// Any size at least this large. The menu offers `presets`.
    AtLeast { min: [u8; 2], presets: &'static [[u8; 2]] },
}

impl Sizes {
    pub fn allows(&self, size: [u8; 2]) -> bool {
        match self {
            Sizes::List(list) => list.contains(&size),
            Sizes::AtLeast { min, .. } => size[0] >= min[0] && size[1] >= min[1],
        }
    }

    /// The sizes offered in the menu, smallest first.
    pub fn offered(&self) -> &'static [[u8; 2]] {
        match self {
            Sizes::List(list) => list,
            Sizes::AtLeast { presets, .. } => presets,
        }
    }
}

/// Symbols a new stocks widget starts with.
pub const DEFAULT_SYMBOLS: [&str; 4] = ["^GSPC", "^IXIC", "AAPL", "NVDA"];

/// Cities a new world clock starts with: this Mac's, then two others.
pub const DEFAULT_CITIES: [&str; 3] = ["", "London", "Tokyo"];

/// The most cities a world clock shows.
pub const MOST_CITIES: usize = 4;

impl Kind {
    pub const LOCAL: [Kind; 10] = [
        Kind::Clock,
        Kind::AnalogClock,
        Kind::WorldClock,
        Kind::Cpu,
        Kind::Gpu,
        Kind::Memory,
        Kind::Sensors,
        Kind::Network,
        Kind::Disk,
        Kind::ThisMac,
    ];
    pub const FLEET: [Kind; 4] = [Kind::Fleet, Kind::Machine, Kind::Machines, Kind::Llm];
    pub const OTHER: [Kind; 15] = [
        Kind::Claude,
        Kind::ClaudeUsage,
        Kind::ClaudeTokens,
        Kind::Codex,
        Kind::CodexUsage,
        Kind::CodexTokens,
        Kind::Weather,
        Kind::Sun,
        Kind::AirQuality,
        Kind::Stocks,
        Kind::Countdown,
        Kind::Calendar,
        Kind::Lunar,
        Kind::Sky,
        Kind::Media,
    ];

    pub fn sizes(self) -> Sizes {
        use Sizes::List;
        match self {
            Kind::Clock => List(&[[2, 1], [2, 2], [4, 2], [4, 4]]),
            Kind::AnalogClock => List(&[[2, 2], [4, 2], [3, 3], [4, 4]]),
            Kind::WorldClock => List(&[[4, 1], [6, 1], [8, 1], [4, 2], [6, 2], [8, 2], [4, 4]]),
            Kind::Cpu => List(&[[2, 2], [4, 2], [3, 4], [4, 4], [5, 4], [4, 5]]),
            Kind::Gpu => List(&[[2, 2], [4, 2], [4, 3], [3, 4], [4, 4]]),
            Kind::Memory => List(&[[2, 2], [4, 2], [3, 4], [4, 4]]),
            Kind::Sensors => List(&[[4, 1], [2, 2], [4, 2]]),
            Kind::Network => List(&[[2, 2], [4, 2], [4, 3]]),
            Kind::Disk => List(&[[4, 1], [2, 2]]),
            Kind::ThisMac => List(&[[4, 4], [5, 4], [4, 5]]),
            Kind::Fleet => List(&[[4, 1], [4, 2], [6, 1], [8, 1], [10, 1], [12, 1], [15, 1], [20, 1]]),
            Kind::Machine => List(&[[2, 2], [3, 3], [4, 3]]),
            Kind::Machines => Sizes::AtLeast {
                min: [2, 2],
                presets: &[[4, 2], [6, 2], [3, 3], [6, 3], [9, 3], [12, 3], [15, 3], [4, 6], [4, 9], [4, 12], [4, 14]],
            },
            Kind::Llm => List(&[[4, 1], [2, 2], [4, 2], [4, 3], [4, 4]]),
            Kind::Weather => List(&[[2, 2], [4, 2], [4, 4]]),
            Kind::Sun | Kind::AirQuality => List(&[[2, 1], [4, 1], [2, 2], [4, 2], [4, 4]]),
            Kind::Stocks => List(&[[2, 1], [4, 1], [2, 2], [4, 2], [4, 3], [4, 4]]),
            Kind::Claude | Kind::Codex => List(&[[4, 1], [2, 2], [4, 2], [4, 3], [4, 4], [4, 6], [8, 2], [8, 3], [8, 4]]),
            Kind::ClaudeUsage | Kind::CodexUsage => List(&[[2, 1], [4, 1], [2, 2], [4, 2], [4, 3], [4, 4]]),
            Kind::ClaudeTokens | Kind::CodexTokens => List(&[[2, 1], [4, 1], [2, 2], [4, 2], [4, 3], [4, 4]]),
            Kind::Countdown => List(&[[2, 1], [4, 1], [2, 2], [4, 2]]),
            Kind::Calendar => List(&[[2, 2], [4, 2], [4, 4], [8, 4]]),
            Kind::Lunar => List(&[[2, 1], [4, 1], [2, 2], [4, 2], [4, 4]]),
            Kind::Sky => List(&[[2, 2], [4, 2], [4, 4], [8, 4]]),
            Kind::Media => Sizes::AtLeast {
                min: [2, 2],
                presets: &[[2, 2], [3, 2], [4, 2], [4, 3], [4, 4], [6, 4], [8, 4], [10, 4], [20, 4], [4, 6], [4, 8]],
            },
        }
    }

    /// A new widget of this kind, with its options at their defaults.
    pub fn widget(self) -> Widget {
        match self {
            Kind::Clock => Widget::Clock,
            Kind::AnalogClock => Widget::AnalogClock { city: String::new() },
            Kind::WorldClock => Widget::WorldClock { cities: DEFAULT_CITIES.iter().map(|s| s.to_string()).collect() },
            Kind::Cpu => Widget::Cpu,
            Kind::Gpu => Widget::Gpu,
            Kind::Memory => Widget::Memory,
            Kind::Sensors => Widget::Sensors,
            Kind::Network => Widget::Network,
            Kind::Disk => Widget::Disk,
            Kind::ThisMac => Widget::ThisMac,
            Kind::Fleet => Widget::Fleet,
            Kind::Machine => Widget::Machine { name: String::new() },
            Kind::Machines => Widget::Machines,
            Kind::Llm => Widget::Llm,
            Kind::Weather => Widget::Weather { city: String::new(), unit: TemperatureUnit::Auto },
            Kind::Sun => Widget::Sun { city: String::new() },
            Kind::AirQuality => Widget::AirQuality { city: String::new() },
            Kind::Stocks => Widget::Stocks { symbols: DEFAULT_SYMBOLS.iter().map(|s| s.to_string()).collect() },
            Kind::Claude => Widget::Claude,
            Kind::ClaudeUsage => Widget::ClaudeUsage,
            Kind::ClaudeTokens => Widget::ClaudeTokens,
            Kind::Codex => Widget::Codex,
            Kind::CodexUsage => Widget::CodexUsage,
            Kind::CodexTokens => Widget::CodexTokens,
            Kind::Countdown => Widget::Countdown { title: String::new(), date: String::new() },
            Kind::Calendar => Widget::Calendar,
            Kind::Lunar => Widget::Lunar,
            Kind::Sky => Widget::Sky { city: String::new() },
            Kind::Media => Widget::media(String::new()),
        }
    }
}

impl Widget {
    /// A media widget showing `path`, its options as they first are.
    pub fn media(path: String) -> Widget {
        Widget::Media { path, seconds: MEDIA_SECONDS, fit: Fit::Fill, shuffle: false, speed: Speed::NORMAL }
    }

    /// The places a clock tells the time of, as their names are written and
    /// "" for this Mac; none for other widgets.
    pub fn places(&self) -> Vec<String> {
        match self {
            Widget::AnalogClock { city } => vec![city.trim().to_string()],
            Widget::WorldClock { cities } if cities.is_empty() => DEFAULT_CITIES.iter().map(|c| c.to_string()).collect(),
            Widget::WorldClock { cities } => cities.iter().take(MOST_CITIES).map(|c| c.trim().to_string()).collect(),
            _ => Vec::new(),
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Widget::Clock => Kind::Clock,
            Widget::AnalogClock { .. } => Kind::AnalogClock,
            Widget::WorldClock { .. } => Kind::WorldClock,
            Widget::Cpu => Kind::Cpu,
            Widget::Gpu => Kind::Gpu,
            Widget::Memory => Kind::Memory,
            Widget::Sensors => Kind::Sensors,
            Widget::Network => Kind::Network,
            Widget::Disk => Kind::Disk,
            Widget::ThisMac => Kind::ThisMac,
            Widget::Fleet => Kind::Fleet,
            Widget::Machine { .. } => Kind::Machine,
            Widget::Machines => Kind::Machines,
            Widget::Llm => Kind::Llm,
            Widget::Weather { .. } => Kind::Weather,
            Widget::Sun { .. } => Kind::Sun,
            Widget::AirQuality { .. } => Kind::AirQuality,
            Widget::Stocks { .. } => Kind::Stocks,
            Widget::Claude => Kind::Claude,
            Widget::ClaudeUsage => Kind::ClaudeUsage,
            Widget::ClaudeTokens => Kind::ClaudeTokens,
            Widget::Codex => Kind::Codex,
            Widget::CodexUsage => Kind::CodexUsage,
            Widget::CodexTokens => Kind::CodexTokens,
            Widget::Countdown { .. } => Kind::Countdown,
            Widget::Calendar => Kind::Calendar,
            Widget::Lunar => Kind::Lunar,
            Widget::Sky { .. } => Kind::Sky,
            Widget::Media { .. } => Kind::Media,
        }
    }
}

/// A widget at its place: `at` is its top-left cell, `size` its columns and rows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Placed {
    #[serde(flatten)]
    pub widget: Widget,
    pub at: [u8; 2],
    pub size: [u8; 2],
}

impl Placed {
    pub fn new(widget: Widget, at: [u8; 2], size: [u8; 2]) -> Self {
        Self { widget, at, size }
    }

    fn covers(&self, cell: [u8; 2]) -> bool {
        (self.at[0]..self.at[0] + self.size[0]).contains(&cell[0]) && (self.at[1]..self.at[1] + self.size[1]).contains(&cell[1])
    }
}

fn overlap(a_at: [u8; 2], a_size: [u8; 2], b: &Placed) -> bool {
    a_at[0] < b.at[0] + b.size[0] && b.at[0] < a_at[0] + a_size[0] && a_at[1] < b.at[1] + b.size[1] && b.at[1] < a_at[1] + a_size[1]
}

/// The widgets of a layout that can be drawn, with their rectangles: those
/// inside the grid that do not overlap one before them. Sizes a widget is not
/// made for are drawn as well, as best they can be, for layouts written by hand.
pub fn arrange(board: Board, items: &[Placed]) -> Vec<(&Placed, Rect)> {
    let mut kept: Vec<&Placed> = Vec::with_capacity(items.len());
    for p in items {
        if board.holds(p.at, p.size) && !kept.iter().any(|k| overlap(p.at, p.size, k)) {
            kept.push(p);
        }
    }
    kept.into_iter().map(|p| (p, board.rect(p.at, p.size))).collect()
}

/// Whether a widget may go to `at` with `size`, ignoring the one at `skip`.
pub fn fits(board: Board, items: &[Placed], skip: Option<usize>, at: [u8; 2], size: [u8; 2]) -> bool {
    board.holds(at, size) && items.iter().enumerate().all(|(i, p)| Some(i) == skip || !overlap(at, size, p))
}

/// The widget covering a cell.
pub fn widget_at(items: &[Placed], cell: [u8; 2]) -> Option<usize> {
    items.iter().position(|p| p.covers(cell))
}

/// Where there is room for a new widget of `size`: at the cell `near`, else in
/// the free place covering it or nearest to it.
pub fn free_place(board: Board, items: &[Placed], size: [u8; 2], near: [u8; 2]) -> Option<[u8; 2]> {
    let (cols, rows) = board.grid();
    // How many cells the block is away from `near`, none if it covers it.
    let away = |at: u8, size: u8, near: u8| at.saturating_sub(near).max(near.saturating_sub(at + size - 1)) as u16;
    (0..rows)
        .flat_map(|y| (0..cols).map(move |x| [x, y]))
        .filter(|&at| fits(board, items, None, at, size))
        .min_by_key(|&at| {
            let apart = |a: u8, b: u8| a.abs_diff(b) as u16;
            let block = away(at[0], size[0], near[0]).pow(2) + away(at[1], size[1], near[1]).pow(2);
            (block, apart(at[0], near[0]).pow(2) + apart(at[1], near[1]).pow(2), at[1], at[0])
        })
}

/// The size nearest `wanted` that the widget at `index` is made for and that
/// fits where it is; for dragging its corner.
pub fn nearest_size(board: Board, items: &[Placed], index: usize, wanted: [u8; 2]) -> Option<[u8; 2]> {
    let p = items.get(index)?;
    let sizes = p.widget.kind().sizes();
    let (cols, rows) = board.grid();
    let candidates: Vec<[u8; 2]> = match &sizes {
        Sizes::List(list) => list.to_vec(),
        Sizes::AtLeast { min, .. } => (min[0]..=cols).flat_map(|w| (min[1]..=rows).map(move |h| [w, h])).collect(),
    };
    let distance = |s: [u8; 2]| (s[0] as i32 - wanted[0] as i32).abs() + (s[1] as i32 - wanted[1] as i32).abs();
    candidates.into_iter().filter(|&s| fits(board, items, Some(index), p.at, s)).min_by_key(|&s| (distance(s), s[0] as u16 * s[1] as u16))
}

/// Where the widgets in the way go when the one at `index` is dropped at `to`:
/// each, the larger first, to the free place nearest its own, or of places as
/// near the one nearest the place the dragged widget leaves, which is free for
/// them too. None if nothing is in the way, or something has nowhere to go.
pub fn make_way(board: Board, items: &[Placed], index: usize, to: [u8; 2]) -> Option<Vec<(usize, [u8; 2])>> {
    let p = items.get(index)?;
    if !board.holds(to, p.size) {
        return None;
    }
    let mut in_way: Vec<usize> = (0..items.len()).filter(|&i| i != index && overlap(to, p.size, &items[i])).collect();
    if in_way.is_empty() {
        return None;
    }
    in_way.sort_by_key(|&i| (std::cmp::Reverse(items[i].size[0] as u16 * items[i].size[1] as u16), i));
    let mut plan = items.to_vec();
    plan[index].at = to;
    let left = (p.at, p.size);
    let mut budget = 2000;
    set_aside(board, &mut plan, &in_way, left, &mut budget).then(|| in_way.iter().map(|&i| (i, plan[i].at)).collect())
}

/// Puts the first of `rest` in a free place, nearest its own first, then the
/// others after it; tries further places when they would have nowhere to go,
/// as long as `budget` lasts.
fn set_aside(board: Board, plan: &mut [Placed], rest: &[usize], left: ([u8; 2], [u8; 2]), budget: &mut u32) -> bool {
    let Some((&i, later)) = rest.split_first() else { return true };
    let (from, size) = (plan[i].at, plan[i].size);
    // Twice the centre of a block, so it stays whole.
    let centre = |at: [u8; 2], size: [u8; 2]| [2 * at[0] as i32 + size[0] as i32, 2 * at[1] as i32 + size[1] as i32];
    let apart = |a: [i32; 2], b: [i32; 2]| (a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2);
    let (cols, rows) = board.grid();
    let mut places: Vec<[u8; 2]> = (0..rows)
        .flat_map(|y| (0..cols).map(move |x| [x, y]))
        .filter(|&at| board.holds(at, size))
        .filter(|&at| plan.iter().enumerate().all(|(j, q)| j == i || later.contains(&j) || !overlap(at, size, q)))
        .collect();
    places.sort_by_key(|&at| (apart(centre(at, size), centre(from, size)), apart(centre(at, size), centre(left.0, left.1)), at[1], at[0]));
    for at in places {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        plan[i].at = at;
        if set_aside(board, plan, later, left, budget) {
            return true;
        }
    }
    plan[i].at = from;
    false
}

/// The sizes a widget may take when it is fitted into another picture: those
/// it is drawn for that `to` can hold and that cover no more than `most` cells,
/// largest first and of as many cells those nearest its shape; or else the
/// smallest it is drawn for. Empty if `to` holds none.
fn sizes_within(kind: Kind, size: [u8; 2], most: u16, to: Board) -> Vec<[u8; 2]> {
    let (cols, rows) = to.grid();
    let mut sizes: Vec<[u8; 2]> = match kind.sizes() {
        Sizes::List(list) => list.iter().copied().filter(|&s| to.holds([0, 0], s)).collect(),
        Sizes::AtLeast { min, .. } => (min[0]..=cols).flat_map(|w| (min[1]..=rows).map(move |h| [w, h])).collect(),
    };
    let unlike = |s: [u8; 2]| s[0].abs_diff(size[0]) as u16 + s[1].abs_diff(size[1]) as u16;
    sizes.sort_by_key(|&s| (std::cmp::Reverse(cells(s)), unlike(s)));
    let least = sizes.last().copied();
    sizes.retain(|&s| cells(s) <= most);
    if sizes.is_empty() {
        sizes.extend(least);
    }
    sizes
}

fn cells(size: [u8; 2]) -> u16 {
    size[0] as u16 * size[1] as u16
}

/// Places for blocks of these sizes, each in the first free one along the
/// picture's long side; the blocks in their order or, if that does not work
/// out, the largest first. None if they do not all fit.
fn pack(board: Board, sizes: &[[u8; 2]]) -> Option<Vec<[u8; 2]>> {
    let (cols, rows) = board.grid();
    if sizes.iter().map(|&s| cells(s)).sum::<u16>() > cols as u16 * rows as u16 {
        return None;
    }
    let along: Vec<[u8; 2]> = if board.lying() {
        (0..cols).flat_map(|x| (0..rows).map(move |y| [x, y])).collect()
    } else {
        (0..rows).flat_map(|y| (0..cols).map(move |x| [x, y])).collect()
    };
    let in_order: Vec<usize> = (0..sizes.len()).collect();
    let mut largest_first = in_order.clone();
    largest_first.sort_by_key(|&i| std::cmp::Reverse(cells(sizes[i])));
    [in_order, largest_first].iter().find_map(|order| {
        let mut placed: Vec<Placed> = Vec::with_capacity(sizes.len());
        let mut places = vec![[0, 0]; sizes.len()];
        for &i in order {
            let at = *along.iter().find(|&&at| fits(board, &placed, None, at, sizes[i]))?;
            places[i] = at;
            placed.push(Placed::new(Widget::Clock, at, sizes[i]));
        }
        Some(places)
    })
}

/// The layout `items` of `from`, fitted into `to`: its widgets in their order,
/// each as large as there is room for, all of them giving way about alike, or
/// growing by as much as `to` is the larger;
/// small ones are left out where even the smallest sizes are too many.
pub fn refit(from: Board, items: &[Placed], to: Board) -> Vec<Placed> {
    use std::cell::RefCell;
    // Asked for again with every picture drawn: the last ones are kept.
    type Known = ((Board, Board, Vec<Placed>), Vec<Placed>);
    thread_local!(static KNOWN: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) });
    if from == to {
        return items.to_vec();
    }
    let known = KNOWN.with_borrow(|k| k.iter().find(|((f, t, i), _)| *f == from && *t == to && i == items).map(|(_, fitted)| fitted.clone()));
    known.unwrap_or_else(|| {
        let fitted = fit_into(from, items, to);
        KNOWN.with_borrow_mut(|k| {
            if k.len() >= 16 {
                k.remove(0);
            }
            k.push(((from, to, items.to_vec()), fitted.clone()));
        });
        fitted
    })
}

fn fit_into(from: Board, items: &[Placed], to: Board) -> Vec<Placed> {
    let mut items: Vec<&Placed> = arrange(from, items).into_iter().map(|(p, _)| p).collect();
    items.sort_by_key(|p| if from.lying() { p.at } else { [p.at[1], p.at[0]] });
    let area = |board: Board| board.grid().0 as u32 * board.grid().1 as u32;
    let most = |p: &Placed| (cells(p.size) as u32 * area(to).max(area(from)) / area(from).max(1)) as u16;
    items.retain(|p| !sizes_within(p.widget.kind(), p.size, most(p), to).is_empty());
    let fit_all = |items: &[&Placed]| fit_all(&items.iter().map(|&p| (p, most(p))).collect::<Vec<_>>(), to);
    loop {
        if let Some(fitted) = fit_all(&items) {
            return fitted;
        }
        // Too many: the smallest without which the others fit is left out, or
        // the smallest of all and then one more; of those as small, the last.
        let mut out: Vec<usize> = (0..items.len()).rev().collect();
        out.sort_by_key(|&i| cells(items[i].size));
        let without = |i: usize| -> Vec<&Placed> { items.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, p)| *p).collect() };
        if let Some(fitted) = out.iter().find_map(|&i| fit_all(&without(i))) {
            return fitted;
        }
        items = without(out[0]);
    }
}

/// All of `items`, in this order and each of so many cells at most, fitted into `to`. None if there is no room even at their smallest.
fn fit_all(items: &[(&Placed, u16)], to: Board) -> Option<Vec<Placed>> {
    let sizes: Vec<Vec<[u8; 2]>> = items.iter().map(|(p, most)| sizes_within(p.widget.kind(), p.size, *most, to)).collect();
    // How much of its own size each still has, in thousandths.
    let share = |i: usize, s: [u8; 2]| cells(s) as u32 * 1000 / cells(items[i].0.size).max(1) as u32;
    let taken = |level: &[usize]| -> Vec<[u8; 2]> { level.iter().zip(&sizes).map(|(&l, s)| s[l]).collect() };
    let mut level = vec![0; items.len()];
    let mut places = loop {
        if let Some(places) = pack(to, &taken(&level)) {
            break places;
        }
        // The one that has kept the most gives way.
        let i = (0..items.len()).filter(|&i| level[i] + 1 < sizes[i].len()).max_by_key(|&i| (share(i, sizes[i][level[i]]), cells(sizes[i][level[i]])))?;
        level[i] += 1;
    };
    // What room is left goes to those that gave way the most.
    loop {
        let mut order: Vec<usize> = (0..items.len()).filter(|&i| level[i] > 0).collect();
        order.sort_by_key(|&i| share(i, sizes[i][level[i]]));
        let larger = order.into_iter().find_map(|i| {
            (0..level[i]).filter(|&l| cells(sizes[i][l]) > cells(sizes[i][level[i]])).find_map(|l| {
                let mut grown = level.clone();
                grown[i] = l;
                pack(to, &taken(&grown)).map(|places| (grown, places))
            })
        });
        let Some((grown, at)) = larger else { break };
        (level, places) = (grown, at);
    }
    let sizes = taken(&level);
    Some(items.iter().zip(places).zip(sizes).map(|(((p, _), at), size)| Placed::new(p.widget.clone(), at, size)).collect())
}

/// A built-in layout of a picture.
pub fn default_layout(board: Board, preset: Preset) -> Vec<Placed> {
    use Widget::*;
    let p = Placed::new;
    match (board, preset) {
        (Board::Strip, Preset::Alone) => vec![
            p(Clock, [0, 0], [4, 4]),
            p(Cpu, [4, 0], [5, 4]),
            p(Gpu, [9, 0], [3, 4]),
            p(Memory, [12, 0], [4, 4]),
            p(Sensors, [16, 0], [4, 1]),
            p(Network, [16, 1], [4, 3]),
        ],
        (Board::Strip, Preset::Fleet) => vec![p(ThisMac, [0, 0], [5, 4]), p(Fleet, [5, 0], [15, 1]), p(Machines, [5, 1], [15, 3])],
        (Board::Standing, Preset::Alone) => vec![
            p(Clock, [0, 0], [4, 4]),
            p(Cpu, [0, 4], [4, 5]),
            p(Gpu, [0, 9], [4, 3]),
            p(Memory, [0, 12], [4, 4]),
            p(Sensors, [0, 16], [4, 1]),
            p(Network, [0, 17], [4, 3]),
        ],
        (Board::Standing, Preset::Fleet) => vec![p(ThisMac, [0, 0], [4, 4]), p(Fleet, [0, 4], [4, 2]), p(Machines, [0, 6], [4, 14])],
        (Board::Square, _) => vec![p(Cpu, [0, 0], [2, 2]), p(Gpu, [2, 0], [2, 2]), p(Memory, [0, 2], [2, 2]), p(Sensors, [2, 2], [2, 2])],
        (Board::Panel(_), _) => refit(board.model(), &default_layout(board.model(), preset), board),
    }
}

/// The two layouts of one picture as versions before desktops kept them,
/// each None until the user changed it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenes {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub fleet: Option<Vec<Placed>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient")]
    pub alone: Option<Vec<Placed>>,
}

impl Scenes {
    pub fn is_empty(&self) -> bool {
        self.fleet.is_none() && self.alone.is_none()
    }

    fn get(&self, preset: Preset) -> Option<&Vec<Placed>> {
        match preset {
            Preset::Fleet => self.fleet.as_ref(),
            Preset::Alone => self.alone.as_ref(),
        }
    }
}

/// The layouts as versions before desktops kept them (`[[layout.strip.fleet]]`):
/// read, and moved into the two built-in desktops.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layouts {
    #[serde(skip_serializing_if = "Scenes::is_empty")]
    pub strip: Scenes,
    #[serde(skip_serializing_if = "Scenes::is_empty")]
    pub standing: Scenes,
    #[serde(skip_serializing_if = "Scenes::is_empty")]
    pub square: Scenes,
}

impl Layouts {
    pub fn is_empty(&self) -> bool {
        self.strip.is_empty() && self.standing.is_empty() && self.square.is_empty()
    }

    /// The layout the user made for this picture and preset, if any.
    pub fn get(&self, board: Board, preset: Preset) -> Option<Vec<Placed>> {
        let scenes = match board {
            Board::Strip => &self.strip,
            Board::Standing => &self.standing,
            Board::Square => &self.square,
            // Versions that had these layouts knew no other panels.
            Board::Panel(_) => return None,
        };
        scenes.get(preset).cloned()
    }
}

/// Reads a layout, leaving out widgets that are not understood (a misspelt or
/// newer kind) instead of refusing the whole settings file.
pub(crate) fn lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<Placed>>, D::Error> {
    Ok(Option::<Vec<toml::Value>>::deserialize(d)?.map(understood))
}

/// The same of the layouts for panels' shapes, each under the name of its grid.
pub(crate) fn lenient_panels<'de, D: Deserializer<'de>>(d: D) -> Result<std::collections::BTreeMap<String, Vec<Placed>>, D::Error> {
    let all = std::collections::BTreeMap::<String, Vec<toml::Value>>::deserialize(d)?;
    Ok(all.into_iter().map(|(grid, values)| (grid, understood(values))).collect())
}

fn understood(values: Vec<toml::Value>) -> Vec<Placed> {
    let mut items = Vec::with_capacity(values.len());
    for v in values {
        match v.clone().try_into::<Placed>() {
            Ok(p) => items.push(p),
            Err(e) => eprintln!("FleetStrip: widget left out of the layout: {v}: {e}"),
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Panels of every shape supported, lying, in pixels, with their grids.
    const PANELS: [((u32, u32), (u8, u8)); 12] = [
        ((1920, 462), (18, 4)),
        ((1920, 440), (18, 4)),
        ((1600, 720), (10, 4)),
        ((1280, 480), (12, 4)),
        ((960, 540), (7, 4)),
        ((960, 320), (12, 4)),
        ((854, 480), (7, 4)),
        ((800, 480), (7, 4)),
        ((640, 480), (5, 4)),
        ((640, 172), (8, 2)),
        ((320, 240), (5, 4)),
        ((320, 176), (4, 2)),
    ];

    #[test]
    fn a_panel_of_any_shape_has_nearly_square_cells() {
        for ((w, h), (cols, rows)) in PANELS {
            let (lying, standing) = (Board::of(w, h), Board::of(h, w));
            assert_eq!((lying.grid(), standing.grid()), ((cols, rows), (rows, cols)), "{w}x{h}");
            assert_eq!(lying.grid_name(), format!("{cols}x{rows}"));
            for board in [lying, standing] {
                let cell = board.rect([0, 0], [1, 1]);
                assert!((0.88..1.14).contains(&(cell.w / cell.h)), "{w}x{h}: {cell:?}");
            }
        }
        // The strip and squares stay the pictures they were.
        assert_eq!((Board::of(1920, 400), Board::of(400, 1920)), (Board::Strip, Board::Standing));
        assert_eq!((Board::of(480, 480), Board::of(240, 240)), (Board::Square, Board::Square));
        assert_eq!(Board::ALL.map(Board::grid), [(20, 4), (4, 20), (4, 4)]);
    }

    #[test]
    fn a_layout_is_fitted_into_a_panel_of_another_shape() {
        for ((w, h), _) in PANELS {
            for board in [Board::of(w, h), Board::of(h, w)] {
                for preset in [Preset::Fleet, Preset::Alone] {
                    let items = default_layout(board, preset);
                    // Something shows, everything can be drawn, in sizes made for it.
                    assert!(!items.is_empty(), "{board:?} {preset:?}");
                    assert_eq!(arrange(board, &items).len(), items.len(), "{board:?} {preset:?}");
                    assert!(items.iter().all(|p| p.widget.kind().sizes().allows(p.size)), "{board:?} {preset:?}");
                }
            }
        }
        // On a panel not much smaller nothing is left out, in the same order.
        let board = Board::of(1280, 480);
        let kinds = |items: &[Placed]| items.iter().map(|p| p.widget.kind()).collect::<Vec<_>>();
        for preset in [Preset::Fleet, Preset::Alone] {
            assert_eq!(kinds(&default_layout(board, preset)), kinds(&default_layout(Board::Strip, preset)));
        }
        // Where not all fit, those that leave room for the larger ones go.
        assert_eq!(kinds(&default_layout(Board::of(800, 480), Preset::Fleet)), [Kind::ThisMac, Kind::Machines]);
        // What filled the strip fills the panel.
        let media = Placed::new(Widget::media(String::new()), [0, 0], [20, 4]);
        assert_eq!(refit(Board::Strip, &[media.clone()], board), [Placed::new(media.widget, [0, 0], [12, 4])]);
        assert!(refit(Board::Strip, &[], board).is_empty());
        // The other way round it grows, and so do widgets with a larger size.
        let media = Placed::new(Widget::media(String::new()), [0, 0], [12, 4]);
        assert_eq!(refit(board, &[media], Board::Strip)[0].size, [20, 4]);
        let weather = refit(board, &[Placed::new(Widget::Weather { city: String::new(), unit: TemperatureUnit::Auto }, [0, 0], [4, 2])], Board::Strip);
        assert_eq!(weather[0].size, [4, 2]);
        assert_eq!(Board::of_grid("11x4").unwrap().grid(), (11, 4));
        assert_eq!((Board::of_grid("11"), Board::of_grid("0x4"), Board::of_grid("x")), (None, None, None));
    }

    #[test]
    fn cells_are_nearly_square_and_fill_the_picture() {
        for board in Board::ALL {
            let (w, h) = board.size();
            let (cols, rows) = board.grid();
            let one = board.rect([0, 0], [1, 1]);
            assert!((one.w - 81.0).abs() <= 1.0 && (one.h - 81.0).abs() <= 1.0, "{board:?} {one:?}");
            let all = board.rect([0, 0], [cols, rows]);
            assert_eq!((all.x, all.y, all.max_x(), all.max_y()), (MARGIN, MARGIN, w as f32 - MARGIN, h as f32 - MARGIN));
        }
        // Four rows are the full height of the strip's cards, as before.
        assert_eq!(Board::Strip.rect([0, 0], [1, 4]).h, 368.0);
    }

    #[test]
    fn points_find_their_cells() {
        let b = Board::Strip;
        let r = b.rect([7, 2], [1, 1]);
        assert_eq!(b.cell_at(r.mid_x(), r.mid_y()), [7, 2]);
        assert_eq!(b.cell_at(-50.0, 900.0), [0, 3]);
        assert_eq!(b.cell_at(5000.0, 0.0), [19, 0]);
    }

    #[test]
    fn default_layouts_fill_their_grids_with_allowed_sizes() {
        for board in Board::ALL {
            for preset in [Preset::Fleet, Preset::Alone] {
                let items = default_layout(board, preset);
                assert_eq!(arrange(board, &items).len(), items.len(), "{board:?} {preset:?}");
                let (cols, rows) = board.grid();
                let area: u32 = items.iter().map(|p| p.size[0] as u32 * p.size[1] as u32).sum();
                assert_eq!(area, cols as u32 * rows as u32, "{board:?} {preset:?}");
                for p in &items {
                    assert!(p.widget.kind().sizes().allows(p.size), "{board:?} {preset:?} {p:?}");
                }
            }
        }
    }

    #[test]
    fn overlapping_and_outside_widgets_are_left_out() {
        let items = vec![
            Placed::new(Widget::Cpu, [0, 0], [4, 4]),
            Placed::new(Widget::Gpu, [3, 0], [2, 2]),
            Placed::new(Widget::Memory, [18, 0], [4, 4]),
            Placed::new(Widget::Clock, [4, 0], [2, 2]),
        ];
        let kept: Vec<Kind> = arrange(Board::Strip, &items).iter().map(|(p, _)| p.widget.kind()).collect();
        assert_eq!(kept, vec![Kind::Cpu, Kind::Clock]);
    }

    #[test]
    fn new_widgets_take_the_smallest_size_that_fits() {
        let items = default_layout(Board::Square, Preset::Alone);
        assert_eq!(free_place(Board::Square, &items, [2, 1], [1, 1]), None);
        let some: Vec<Placed> = items.into_iter().take(2).collect();
        // The clock's smallest size is two cells wide; at the right edge it moves left to fit.
        assert_eq!(free_place(Board::Square, &some, [2, 1], [3, 3]), Some([2, 3]));
        assert_eq!(free_place(Board::Square, &some, [2, 2], [0, 2]), Some([0, 2]));
    }

    #[test]
    fn dragging_a_corner_snaps_to_a_size_the_widget_has() {
        let items = vec![Placed::new(Widget::Gpu, [0, 0], [2, 2]), Placed::new(Widget::Clock, [5, 0], [2, 2])];
        assert_eq!(nearest_size(Board::Strip, &items, 0, [3, 3]), Some([4, 3]));
        assert_eq!(nearest_size(Board::Strip, &items, 0, [2, 4]), Some([3, 4]));
        // The clock next to it is in the way of anything wider than five columns.
        let machines = vec![Placed::new(Widget::Machines, [0, 0], [2, 2]), Placed::new(Widget::Clock, [5, 0], [2, 2])];
        assert_eq!(nearest_size(Board::Strip, &machines, 0, [9, 3]), Some([5, 3]));
    }

    #[test]
    fn widgets_in_the_way_make_room_where_there_is_some() {
        let p = Placed::new;
        let items = vec![p(Widget::Clock, [0, 0], [2, 2]), p(Widget::Cpu, [2, 0], [2, 2])];
        // Over part of the CPU, it moves the least way out: into a column the clock leaves.
        assert_eq!(make_way(Board::Strip, &items, 0, [3, 0]), Some(vec![(1, [1, 0])]));
        // Over all of it, of the places as near, the one the clock leaves.
        assert_eq!(make_way(Board::Strip, &items, 0, [2, 0]), Some(vec![(1, [0, 0])]));
        // Nothing in the way.
        assert_eq!(make_way(Board::Strip, &items, 0, [6, 0]), None);
        // In the full square, two of a size change places; on the full strip
        // the GPU leaves three columns, too few for the clock's four.
        assert_eq!(make_way(Board::Square, &default_layout(Board::Square, Preset::Alone), 0, [2, 2]), Some(vec![(3, [0, 0])]));
        assert_eq!(make_way(Board::Strip, &default_layout(Board::Strip, Preset::Alone), 2, [0, 0]), None);
        // The GPU's nearest place would leave the clock none: it takes another.
        //   . C G G       . . . C
        //   . C G G   →   M M M C
        //   . C . .       . G G C
        //   M M M .       . G G .
        let items = vec![p(Widget::Clock, [1, 0], [1, 3]), p(Widget::Gpu, [2, 0], [2, 2]), p(Widget::Memory, [0, 3], [3, 1])];
        assert_eq!(make_way(Board::Square, &items, 2, [0, 1]), Some(vec![(1, [1, 2]), (0, [3, 0])]));
    }

    #[test]
    fn layouts_of_earlier_versions_are_read() {
        let text = "[[strip.fleet]]\nwidget = \"this-mac\"\nat = [0, 0]\nsize = [5, 4]\n\n\
                    [[strip.fleet]]\nwidget = \"teapot\"\nat = [5, 0]\nsize = [2, 2]\n\n\
                    [[square.alone]]\nwidget = \"media\"\npath = \"~/Pictures/Panel\"\nat = [0, 0]\nsize = [4, 4]\n";
        let layouts: Layouts = toml::from_str(text).unwrap();
        // A widget not understood is left out, not the whole layout.
        assert_eq!(layouts.get(Board::Strip, Preset::Fleet), Some(vec![Placed::new(Widget::ThisMac, [0, 0], [5, 4])]));
        let media = Widget::media("~/Pictures/Panel".into());
        assert_eq!(layouts.get(Board::Square, Preset::Alone), Some(vec![Placed::new(media, [0, 0], [4, 4])]));
        assert_eq!(layouts.get(Board::Strip, Preset::Alone), None);
        assert!(!layouts.is_empty() && Layouts::default().is_empty());
    }

    #[test]
    fn media_options_read_as_written_and_as_before() {
        let read = |options: &str| -> Widget {
            let p: Placed = toml::from_str(&format!("widget = \"media\"\n{options}\nat = [0, 0]\nsize = [4, 4]\n")).unwrap();
            p.widget
        };
        let fit_and_speed = |w: Widget| match w {
            Widget::Media { fit, speed, .. } => (fit, speed),
            _ => unreachable!(),
        };
        assert_eq!(fit_and_speed(read("")), (Fit::Fill, Speed::NORMAL));
        // Earlier versions wrote whether a picture shows whole.
        assert_eq!(fit_and_speed(read("fit = true")).0, Fit::Whole);
        assert_eq!(fit_and_speed(read("fit = false")).0, Fit::Fill);
        assert_eq!(fit_and_speed(read("fit = \"blur\"")).0, Fit::Blur);
        assert_eq!(fit_and_speed(read("fit = \"Stretch\"")).0, Fit::Stretch);
        assert_eq!(fit_and_speed(read("fit = \"teapot\"")).0, Fit::Fill);
        assert_eq!(fit_and_speed(read("speed = 1.5")).1, Speed::new(1.5));
        assert_eq!(fit_and_speed(read("speed = 2")).1, Speed::new(2.0));
        // Held between a quarter and twice.
        assert_eq!(fit_and_speed(read("speed = 8")).1, Speed::new(2.0));
        assert_eq!(fit_and_speed(read("speed = 0.1")).1, Speed::new(0.25));
        // Written back as read, defaults left out.
        let w = Widget::Media { path: "~/Movies".into(), seconds: MEDIA_SECONDS, fit: Fit::Blur, shuffle: false, speed: Speed::new(0.5) };
        let text = toml::to_string(&Placed::new(w.clone(), [0, 0], [4, 4])).unwrap();
        assert!(text.contains("fit = \"blur\"") && text.contains("speed = 0.5"), "{text}");
        assert_eq!(toml::from_str::<Placed>(&text).unwrap().widget, w);
        let text = toml::to_string(&Placed::new(Widget::media("~/Movies".into()), [0, 0], [4, 4])).unwrap();
        assert!(!text.contains("fit") && !text.contains("speed"), "{text}");
        assert_eq!(Speed::CHOICES.map(|s| s.to_string()), ["2×", "1.5×", "1×", "0.5×", "0.25×"]);
    }

    #[test]
    fn clocks_and_countdowns_read_as_written() {
        let read = |text: &str| toml::from_str::<Placed>(&format!("{text}\nat = [0, 0]\nsize = [2, 2]\n")).unwrap().widget;
        // An analog clock written before it had a city tells this Mac's time.
        assert_eq!(read("widget = \"analog-clock\""), Widget::AnalogClock { city: String::new() });
        assert_eq!(read("widget = \"analog-clock\"\ncity = \"Tokyo\""), Widget::AnalogClock { city: "Tokyo".into() });
        let world = read("widget = \"world-clock\"\ncities = [\"\", \" Beijing \", \"London\", \"Paris\", \"Lima\"]");
        assert_eq!(world.places(), ["", "Beijing", "London", "Paris"]);
        assert_eq!(read("widget = \"world-clock\"").places(), ["", "London", "Tokyo"]);
        let countdown = Widget::Countdown { title: "春节".into(), date: "2027-02-06".into() };
        assert_eq!(read("widget = \"countdown\"\ntitle = \"春节\"\ndate = \"2027-02-06\""), countdown);
        let text = toml::to_string(&Placed::new(Kind::Countdown.widget(), [0, 0], [2, 2])).unwrap();
        assert!(!text.contains("title") && !text.contains("date"), "{text}");
    }
}
