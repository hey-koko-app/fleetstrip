//! Settings, kept in a small TOML file the user may edit by hand.
//!
//! macOS: ~/.config/fleetstrip/settings.toml
//! Linux: $XDG_CONFIG_HOME/fleetstrip/settings.toml (default ~/.config)
//! Windows: %APPDATA%\FleetStrip\settings.toml
//!
//! On macOS XDG_CONFIG_HOME is not followed: the app, started from Finder or at
//! login, does not see the shell's variables, and it must read the same file as
//! the command line. Settings left by earlier versions in
//! ~/Library/Application Support/FleetStrip are copied over once.

use crate::desktop::{self, Desktop};
use crate::i18n::Lang;
use crate::layout::{Layouts, Preset};
use crate::platform;
use crate::theme::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

/// The dimmest the panel's picture goes, in percent: darker, it would look switched off.
pub const BRIGHTNESS_MIN: u32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// The first supported language in the system's preferences.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-Hans")]
    ZhHans,
    #[serde(rename = "zh-Hant")]
    ZhHant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Light or dark, as the system is.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    pub appearance: Appearance,
    pub font: FontSettings,
    pub rotation: RotationSettings,
    /// The desktop chosen, by name; the first when none has this name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub current_desktop: String,
    pub display: DisplaySettings,
    /// The USB panels connected so far, with what each has of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<PanelSettings>,
    pub window: WindowSettings,
    pub weather: WeatherSettings,
    pub stocks: StocksSettings,
    pub claude: ReplySettings,
    pub codex: ReplySettings,
    /// The other machines, read over SSH.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub machines: Vec<MachineSettings>,
    /// The desktops and their layouts. Empty until the user changes one: until
    /// then FleetStrip's own two, named in the user's language.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub desktops: Vec<Desktop>,
    /// Layouts as versions before desktops kept them. Moved into the desktops
    /// when these are first changed, and kept until then.
    #[serde(skip_serializing_if = "Layouts::is_empty")]
    pub layout: Layouts,
}

/// The unit of the weather's temperatures. Chip and GPU temperatures stay in °C.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperatureUnit {
    /// As the system's Language & Region settings say.
    #[default]
    Auto,
    Celsius,
    Fahrenheit,
}

impl TemperatureUnit {
    pub const ALL: [TemperatureUnit; 3] = [TemperatureUnit::Auto, TemperatureUnit::Celsius, TemperatureUnit::Fahrenheit];

    pub fn is_auto(&self) -> bool {
        *self == TemperatureUnit::Auto
    }

    /// Whether to show °F, with `auto` the answer for `Auto`.
    pub fn or(self, auto: bool) -> bool {
        match self {
            TemperatureUnit::Auto => auto,
            TemperatureUnit::Celsius => false,
            TemperatureUnit::Fahrenheit => true,
        }
    }

    pub fn fahrenheit(self) -> bool {
        match self {
            TemperatureUnit::Auto => platform::fahrenheit(),
            TemperatureUnit::Celsius => false,
            TemperatureUnit::Fahrenheit => true,
        }
    }
}

/// Desktops taking turns on show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RotationSettings {
    /// How long each desktop shows before the next one's turn, in minutes; 0 for never.
    pub minutes: u32,
}

impl RotationSettings {
    /// The choices the settings window offers.
    pub const CHOICES: [u32; 4] = [0, 5, 10, 20];
}

/// The fonts every widget writes in, by their family names as Font Book shows
/// them: one for letters and digits, and one for each language written in
/// Chinese characters, under its language tag, as these characters look
/// different in each. One missing from this Mac falls back to the default;
/// characters none of them has come from the system's own fonts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    /// For letters and digits.
    pub latin: String,
    /// For Simplified Chinese; earlier versions wrote it `chinese`.
    #[serde(rename = "zh-Hans", alias = "chinese")]
    pub chinese: String,
}

impl FontSettings {
    pub const CHINESE: &str = "Yuanti SC";
    pub const LATIN: &str = "SF Pro Rounded";

    /// The fonts for the languages written in Chinese characters, by language
    /// tag, in the order a character is looked for in them.
    pub fn languages(&self) -> [(&'static str, &str); 1] {
        [("zh-Hans", &self.chinese)]
    }
}

impl Default for FontSettings {
    fn default() -> Self {
        Self { chinese: Self::CHINESE.into(), latin: Self::LATIN.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSettings {
    pub unit: TemperatureUnit,
}

/// The colour of a price that went up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rising {
    /// Red in Chinese, as markets in China show it; green otherwise.
    #[default]
    Auto,
    Green,
    Red,
}

impl Rising {
    pub fn red(self, lang: Lang) -> bool {
        match self {
            Rising::Auto => lang.is_chinese(),
            Rising::Green => false,
            Rising::Red => true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StocksSettings {
    pub rising: Rising,
}

/// What happens besides the widget when a Claude Code session or a Codex thread replies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplySettings {
    /// A macOS notification.
    pub notify: bool,
    /// A sound.
    pub sound: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    #[default]
    Linux,
    Windows,
}

impl Os {
    fn is_linux(&self) -> bool {
        *self == Os::Linux
    }
}

/// One machine read over SSH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineSettings {
    /// Shown on the strip; the host name when left out.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Where to connect, as `ssh` takes it: a Host from ~/.ssh/config, user@host,
    /// or ssh://user@host:port. Keys and passwords stay with ssh.
    pub ssh: String,
    #[serde(default, skip_serializing_if = "Os::is_linux")]
    pub os: Os,
    /// The head node of a cluster.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub head: bool,
    /// Ports of LLM servers on that machine whose Prometheus /metrics to read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub llm_ports: Vec<u16>,
    /// The name of another listed machine to read this one through, such as a
    /// cluster's head node: `ssh` is then run there, so it is written as that
    /// machine reaches this one. Linux only.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
}

impl MachineSettings {
    /// Something `ssh` will take as a destination and never as an option.
    pub fn is_valid(&self) -> bool {
        let d = self.ssh.as_str();
        !d.is_empty() && !d.starts_with('-') && !d.chars().any(|c| c.is_whitespace() || c.is_control())
    }

    pub fn display_name(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        let (uri, rest) = match self.ssh.strip_prefix("ssh://") {
            Some(r) => (true, r),
            None => (false, self.ssh.as_str()),
        };
        let host = rest.rsplit('@').next().unwrap_or(rest);
        let host = if uri { host.split([':', '/']).next().unwrap_or(host) } else { host };
        host.to_string()
    }
}

/// Which way the USB panel is mounted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Lying on its long side: the picture is 1920 x 400 on the 11.3" panel.
    #[default]
    Horizontal,
    /// Standing on its end, turned a quarter clockwise from lying: the picture
    /// is 400 x 1920, its top along what was the panel's left edge.
    /// `rotate_180` turns it the other way up.
    Vertical,
}

/// How a panel shows its picture: every panel, but for what one has of its own in `PanelSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// The panel to use of those plugged in, by its ID; the first when it is
    /// left out or this one is not plugged in.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub panel: String,
    pub orientation: Orientation,
    /// For a panel mounted upside down.
    pub rotate_180: bool,
    /// Height of the picture sent to the 11.3" panel, whose glass shows 400
    /// rows. Allowed: 400 to 480. Other panels take their own height.
    pub output_height: u32,
    /// How bright the panel's picture is, in percent: 10 to 100. The panel has
    /// no control of its own backlight, so the picture itself is darkened.
    pub brightness: u32,
    /// While a picture moves, send it with colour at half resolution (4:2:0),
    /// which the panel decodes twice as fast, so videos play at 20 frames a
    /// second instead of 10. Off, pictures always keep full colour resolution.
    pub smooth_video: bool,
}

/// A USB panel that was connected: its name and size, to tell the panels apart
/// and lay out its picture while it is not in use, and what it has of its own
/// instead of what `[display]` says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSettings {
    /// Its USB ID, as `panel::Found` has it.
    pub id: String,
    pub name: String,
    /// Width and height in pixels of what it shows, lying.
    pub size: (u32, u32),
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate_180: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u32>,
}

/// The size a panel's picture has until a panel says otherwise.
pub const PANEL_SIZE: (u32, u32) = (1920, 400);

impl PanelSettings {
    /// The size, or `PANEL_SIZE` for one no panel has, as when left out of the file.
    pub fn size(&self) -> (u32, u32) {
        let real = |side| (100..=4096).contains(&side);
        if real(self.size.0) && real(self.size.1) { self.size } else { PANEL_SIZE }
    }
}

/// What the floating window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowKind {
    #[default]
    Off,
    /// The panel's picture.
    Strip,
    /// This machine alone, in a square.
    Square,
}

impl WindowKind {
    fn is_off(&self) -> bool {
        *self == WindowKind::Off
    }
}

/// A small window on the computer's own screen, kept above other windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    pub show: WindowKind,
    /// What it showed before it was turned off, for turning it on again. `Off` until then.
    #[serde(skip_serializing_if = "WindowKind::is_off")]
    pub last: WindowKind,
    /// Percent of the picture's size in points (1920 x 400 or 400 x 400, others by their shape): 75, 50 or 25.
    pub size: u32,
    /// Percent of the picture's size while its layout is edited: 100, 75 or 50.
    /// None until one is chosen: then 75, or 100 for the square.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_size: Option<u32>,
    /// How opaque it is, in percent: 100, 75 or 50. Less, and what is under it shows through.
    pub opacity: u32,
    /// Top-left corner where the window was left, in points from the top left
    /// of the main screen. None until it is first moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<(i32, i32)>,
}

impl WindowSettings {
    pub const SIZES: [u32; 3] = [75, 50, 25];
    pub const EDIT_SIZES: [u32; 3] = [100, 75, 50];
    pub const OPACITIES: [u32; 3] = [100, 75, 50];

    /// The opacity in percent, the nearest allowed one for a value typed by hand.
    pub fn opacity(&self) -> u32 {
        Self::OPACITIES.into_iter().min_by_key(|o| o.abs_diff(self.opacity)).unwrap_or(100)
    }

    /// Has the window show `kind`, remembering what it showed when that is nothing.
    pub fn choose(&mut self, kind: WindowKind) {
        if kind.is_off() && !self.show.is_off() {
            self.last = self.show;
        }
        self.show = kind;
    }

    /// What to choose to turn the window off, or on again as it was: the strip if it never was.
    pub fn toggled(&self) -> WindowKind {
        match (self.show, self.last) {
            (WindowKind::Off, WindowKind::Off) => WindowKind::Strip,
            (WindowKind::Off, last) => last,
            _ => WindowKind::Off,
        }
    }

    /// The size as a fraction, the nearest allowed one for a value typed by hand.
    pub fn fraction(&self) -> f64 {
        let size = Self::SIZES.into_iter().min_by_key(|s| s.abs_diff(self.size)).unwrap_or(50);
        size as f64 / 100.0
    }
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self { show: WindowKind::Off, last: WindowKind::Off, size: 50, edit_size: None, opacity: 100, position: None }
    }
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { panel: String::new(), orientation: Orientation::Horizontal, rotate_180: false, output_height: 400, brightness: 90, smooth_video: true }
    }
}

/// A change to how one panel shows its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayChange {
    Orientation(Orientation),
    Rotate(bool),
    /// In percent.
    Brightness(u32),
}

impl Language {
    pub fn resolve(self) -> Lang {
        match self {
            Language::Auto => Lang::from_preferences(&platform::preferred_languages()),
            Language::En => Lang::En,
            Language::ZhHans => Lang::ZhHans,
            Language::ZhHant => Lang::ZhHant,
        }
    }

    pub fn of(lang: Lang) -> Language {
        match lang {
            Lang::En => Language::En,
            Lang::ZhHans => Language::ZhHans,
            Lang::ZhHant => Language::ZhHant,
        }
    }
}

impl Appearance {
    /// `system_dark` is asked only when the setting follows the system.
    pub fn resolve(self, system_dark: impl FnOnce() -> bool) -> Mode {
        match self {
            Appearance::Light => Mode::Light,
            Appearance::Dark => Mode::Dark,
            Appearance::Auto if system_dark() => Mode::Dark,
            Appearance::Auto => Mode::Light,
        }
    }
}

impl DisplaySettings {
    pub fn output_height(&self) -> u32 {
        if (400..=480).contains(&self.output_height) { self.output_height } else { 400 }
    }

    /// The panel's brightness in percent, kept between `BRIGHTNESS_MIN` and 100
    /// so that a picture is always seen.
    pub fn brightness(&self) -> u32 {
        self.brightness.clamp(BRIGHTNESS_MIN, 100)
    }
}

impl Settings {
    /// The panel called `id`, if it was ever connected.
    pub fn panel(&self, id: &str) -> Option<&PanelSettings> {
        self.panels.iter().find(|p| p.id == id)
    }

    /// How the panel called `id` shows its picture: as `[display]` says, but for what it has of its own.
    pub fn display_of(&self, id: Option<&str>) -> DisplaySettings {
        let mut d = self.display.clone();
        if let Some(own) = id.and_then(|id| self.panel(id)) {
            d.orientation = own.orientation.unwrap_or(d.orientation);
            d.rotate_180 = own.rotate_180.unwrap_or(d.rotate_180);
            d.brightness = own.brightness.unwrap_or(d.brightness);
        }
        d
    }

    /// Changes how the panel called `id` shows its picture: for it alone once
    /// there are others, and for whichever comes while it is the only one.
    pub fn change_display(&mut self, id: Option<&str>, change: DisplayChange) {
        let alone = self.panels.len() < 2;
        let own = id.and_then(|id| self.panels.iter_mut().find(|p| p.id == id));
        let d = &mut self.display;
        match (change, own) {
            (DisplayChange::Orientation(o), Some(own)) if !alone || own.orientation.is_some() => own.orientation = Some(o),
            (DisplayChange::Orientation(o), _) => d.orientation = o,
            (DisplayChange::Rotate(on), Some(own)) if !alone || own.rotate_180.is_some() => own.rotate_180 = Some(on),
            (DisplayChange::Rotate(on), _) => d.rotate_180 = on,
            (DisplayChange::Brightness(b), Some(own)) if !alone || own.brightness.is_some() => own.brightness = Some(b),
            (DisplayChange::Brightness(b), _) => d.brightness = b,
        }
    }

    /// Keeps the name and size of a panel that was connected.
    pub fn know_panel(&mut self, id: &str, name: &str, size: (u32, u32)) {
        let i = self.panels.iter().position(|p| p.id == id).unwrap_or_else(|| {
            self.panels.push(PanelSettings { id: id.into(), ..Default::default() });
            self.panels.len() - 1
        });
        self.panels[i].name = name.into();
        self.panels[i].size = size;
    }

    /// The desktops: the user's, or FleetStrip's own two, named in English,
    /// with the layouts an earlier version kept.
    pub fn desktops(&self) -> Vec<Desktop> {
        if !self.desktops.is_empty() {
            return self.desktops.clone();
        }
        desktop::builtin(desktop::FLEET, desktop::ALONE, &self.layout)
    }

    /// Brings settings an earlier version wrote up to date: FleetStrip's own
    /// desktops, while unchanged, had other names, such as in Chinese when
    /// that was the language; once changed, they were not marked as
    /// FleetStrip's own, so the first with each preset is taken for it; and
    /// they could be renamed.
    fn updated(mut self) -> Self {
        if self.desktops.is_empty() {
            if let Some((_, name)) = desktop::FORMER_NAMES.iter().find(|(former, _)| *former == self.current_desktop) {
                self.current_desktop = name.to_string();
            }
        } else if !self.desktops.iter().any(|d| d.builtin) {
            for preset in [Preset::Fleet, Preset::Alone] {
                if let Some(d) = self.desktops.iter_mut().find(|d| d.preset == Some(preset)) {
                    d.builtin = true;
                }
            }
        }
        // Their names are always the same; the one chosen stays chosen under its new name.
        for (old, new) in desktop::keep_own_names(&mut self.desktops) {
            if self.current_desktop == old {
                self.current_desktop = new;
            }
        }
        self
    }

    /// The desktops, made the user's own to change, with the layouts of an earlier version moved in.
    pub fn desktops_mut(&mut self) -> &mut Vec<Desktop> {
        if self.desktops.is_empty() {
            self.desktops = self.desktops();
            self.layout = Layouts::default();
        }
        &mut self.desktops
    }

    /// Whether the settings still keep layouts as an earlier version wrote them.
    pub fn has_old_layouts(&self) -> bool {
        !self.layout.is_empty()
    }
}

/// Settings as written in the file, brought up to date.
fn parse(text: &str) -> Result<Settings, toml::de::Error> {
    toml::from_str::<Settings>(text).map(Settings::updated)
}

/// The user's home folder. Windows has it in USERPROFILE, unless HOME is set as well.
pub fn home() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|h| !h.is_empty()).map(PathBuf::from);
    from("HOME").or_else(|| from("USERPROFILE").filter(|_| cfg!(windows)))
}

pub fn dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(home()?.join(".config/fleetstrip"))
    } else if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("FleetStrip"))
    } else {
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(home()?.join(".config")))?;
        Some(base.join("fleetstrip"))
    }
}

pub fn path() -> Option<PathBuf> {
    Some(dir()?.join("settings.toml"))
}

/// Where earlier versions kept the settings on macOS.
fn legacy_path() -> Option<PathBuf> {
    cfg!(target_os = "macos").then(|| Some(home()?.join("Library/Application Support/FleetStrip/settings.toml")))?
}

/// The settings file as text, with a comment on top, in English whatever the language.
pub fn render(settings: &Settings) -> Result<String, toml::ser::Error> {
    Ok(format!("{HEADER}{}", toml::to_string(settings)?))
}

/// What the settings file says about itself, line by line.
const HEADER: &str = "\
# FleetStrip settings. Changes apply a few seconds after saving.
#
# language    auto (match the system), en, zh-Hans, zh-Hant
# appearance  auto (match the system; on Linux without a desktop, dark), light, dark
# current_desktop  the desktop shown, by name: chosen in the menu, by swiping on the floating window,
#             or with the command fleetstrip desktop
#
# [rotation]  desktops taking turns on show, those whose rotate is not false
# minutes   how long each shows before the next: 5, 10 or 20; 0 (the default) for never.
#           A desktop chosen that does not take turns stays on.
#
# [[machines]]  the other machines, read over SSH; one table per machine.
# ssh        where to connect, as ssh takes it: a Host from ~/.ssh/config or user@host
#            (key login, no password prompt)
# name       name on the strip (default: the host name)
# os         linux (default) or windows
# head       true for the head node of a cluster
# llm_ports  ports of LLM servers on that machine, for example [8000]
# via        the name of another machine here to read this one through, such as a cluster's head
#            node (Linux); ssh is then written as that machine reaches this one
#
# [display]  the USB panel: every panel, but for what one has of its own under [[panels]]
# panel          the panel to use of those plugged in, by its id under [[panels]]; left out, or
#                while that one is not plugged in, the first
# orientation    horizontal (default), or vertical for a panel standing on its end
# rotate_180     true for a panel mounted upside down
# output_height  height of the picture sent to the 11.3\" panel, 400 (to 480); others take their own
# brightness     the panel's brightness in percent, 10 to 100 (the picture is darkened)
# smooth_video   true (default): moving pictures at 20 frames a second (30 on the 1280 x 480 panel),
#                colour at half resolution; false: 10 (20) a second, colour always sharp
#
# [[panels]]  the panels connected so far; written by FleetStrip
# id         its USB ID, with #2 after it for the second of the same
# name       what the menu calls it
# size       [width, height] in pixels of what it shows, lying
# orientation, rotate_180, brightness  for this panel instead of what [display] says
#
# [window]  a small window on this Mac's own screen, above other windows
# show      off, strip (the panel's picture) or square (a square picture)
# last      what it showed before it was turned off, for the menu to turn it on again
# size      75, 50 or 25 (percent of 1920 x 400 or 400 x 400 points; for a panel of another shape,
#           about 400 points high and as wide as its shape asks for)
# edit_size 100, 75 or 50: the same while a layout is edited (by default 75, or 100 for the square)
# opacity   100 (the default), 75 or 50 percent: less, and what is under the window shows through
# position  where it was left: [x, y] in points from the top left of the main screen
#
# [font]    the fonts every widget writes in, by their family names as Font Book shows them;
#           one not installed falls back to the default, and what neither has comes from the system's own fonts
# latin     for letters and digits: SF Pro Rounded (the default), New York, Avenir Next, SF Mono ...
# zh-Hans   for Simplified Chinese: Yuanti SC (the default), PingFang SC, Songti SC, Kaiti SC ...
#           (earlier versions wrote it chinese)
#
# [weather]
# unit      auto (as in the system's Language & Region settings), celsius or fahrenheit
#
# [stocks]
# rising    the colour of a price that went up: auto (red in Chinese, green otherwise), green or red
#
# [claude]  when a Claude Code session on this Mac replies (the Claude Code widget lights up either way)
# notify    true for a macOS notification
# sound     true for a sound
#
# [[desktops]]  one table per desktop, in their order; written by the menu's Edit Layout….
#               Left out: FleetStrip's own two, Fleet and Local.
# name      its name
# fallback  the desktop shown instead while no machine answers; left out, none
# preset    the built-in layouts of its pictures not changed: fleet or alone; left out, empty
# rotate    false to sit out when desktops take turns; left out, it takes its turn
#
# [[desktops.strip]]  one table per widget of a picture of the desktop above.
#   Pictures: strip (the panel lying, 20 x 4 cells), standing (on its end, 4 x 20),
#   square (the square window and square panels, 4 x 4), and for panels of other shapes
#   panels.12x4 and the like, by columns and rows: [[desktops.panels.12x4]].
#   Delete a picture's tables to get its preset's layout back, or on a panel the one
#   fitted from another panel's.
# widget    clock, analog-clock, world-clock, cpu, gpu, memory, sensors, network, disk, this-mac,
#           fleet, machine, machines, llm, weather, sun, air-quality, stocks, countdown, calendar,
#           lunar, sky, claude, claude-usage, claude-tokens, codex, codex-usage, codex-tokens or media
# at        its top-left cell, [column, row] from [0, 0]
# size      [columns, rows]
# name      machine: the name of the machine to show
# city      weather, sun, air-quality, sky: a city, or \"latitude, longitude\"; left out, the city of this Mac's time zone
#           analog-clock: a city, or a time zone such as \"Asia/Tokyo\"; left out, this Mac's time
# cities    world-clock: cities or time zones, up to four, \"\" for this Mac's
# title     countdown: its name; left out, New Year, or Countdown for another date
# date      countdown: \"2027-02-06\"; for every year \"12-25\", a festival or solar term such as
#           \"Spring Festival\" or \"冬至\", or \"lunar 8-15\"; left out, New Year's Day
# unit      weather: celsius or fahrenheit; left out, as [weather] unit says
# symbols   stocks: as Yahoo Finance writes them, for example [\"AAPL\", \"^GSPC\", \"600519.SS\"]
# path      media: a folder of pictures and videos, which take turns, or one file
# seconds   media: how long each picture shows, 10 if left out; a video plays to its end
# fit       media: \"fill\" (or left out) to fill the card, cropped; \"whole\" to show each whole;
#           \"stretch\" to stretch it to the card; \"blur\" whole, on a blurred copy filling the card
# shuffle   media: true for a random order, false (or left out) for the order of the names
# speed     media: how fast videos play, from 0.25 to 2; 1 if left out

";

/// Chooses a desktop in the settings file at `path`, as `word` asks for it
/// (`desktop::asked`), for a FleetStrip running to show. Without a word, nothing
/// changes. Returns the desktops' names, and which one is chosen.
pub fn choose_desktop(path: &std::path::Path, word: Option<&str>) -> Result<(Vec<String>, usize), String> {
    let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| at(&e))?;
    let mut settings = parse(&text).map_err(|e| at(&e))?;
    let desktops = settings.desktops();
    let names: Vec<String> = desktops.iter().map(|d| d.name.clone()).collect();
    let mut chosen = desktop::find(&desktops, &settings.current_desktop);
    if let Some(word) = word {
        // Whether machines answer only the one running knows; none can if none are listed.
        let to = desktop::asked(&desktops, chosen, word, !settings.machines.is_empty());
        chosen = to.ok_or_else(|| format!("no desktop is called '{word}'; there are: {}", names.join(", ")))?;
        if settings.current_desktop != names[chosen] {
            settings.current_desktop = names[chosen].clone();
            replace(path, &render(&settings).map_err(|e| at(&e))?).map_err(|e| at(&e))?;
        }
    }
    Ok((names, chosen))
}

/// Writes a file all at once, so that nobody reads half of it.
fn replace(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    // The file itself, where `path` is a link to it.
    let file = path.canonicalize()?;
    let new = file.with_extension(format!("new-{}", std::process::id()));
    let written = std::fs::write(&new, text)
        .and_then(|()| std::fs::set_permissions(&new, std::fs::metadata(&file)?.permissions()))
        .and_then(|()| std::fs::rename(&new, &file));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// Reads the settings file, remembering when it last changed so edits are picked up.
pub struct Store {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    pub current: Settings,
}

impl Store {
    pub fn open() -> Self {
        Self::open_at(path(), legacy_path())
    }

    /// Opens `path`, creating it from the settings at `legacy` if there are any,
    /// otherwise from the defaults. The legacy file is left for older versions.
    fn open_at(path: Option<PathBuf>, legacy: Option<PathBuf>) -> Self {
        let mut s = Self { path, modified: None, current: Settings::default() };
        if let Some(p) = s.path.clone().filter(|p| !p.exists()) {
            let old = legacy.as_ref().and_then(|l| std::fs::read_to_string(l).ok());
            let written = match &old {
                Some(text) => match parse(text) {
                    Ok(settings) => {
                        s.current = settings;
                        s.save()
                    }
                    // Not understood: copied as it is, for the user to fix.
                    Err(_) => p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&p, text)),
                },
                None => s.save(),
            };
            match written {
                Ok(()) if old.is_some() => eprintln!("FleetStrip: settings copied to {}", p.display()),
                Ok(()) => {}
                Err(e) => eprintln!("FleetStrip: cannot write {}: {e}", p.display()),
            }
        }
        s.reload();
        s
    }

    pub fn path(&self) -> Option<&PathBuf> {
        self.path.as_ref()
    }

    /// Re-reads the file if it changed since the last read. Returns true on a change.
    pub fn reload(&mut self) -> bool {
        let Some(path) = &self.path else { return false };
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if modified.is_none() || modified == self.modified {
            return false;
        }
        self.modified = modified;
        let Ok(text) = std::fs::read_to_string(path) else { return false };
        let written = match toml::from_str::<Settings>(&text) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("FleetStrip: settings file not understood, keeping the last good one: {e}");
                return false;
            }
        };
        let s = written.clone().updated();
        // Written as an earlier version had them: written again as they are now.
        let stale = s != written;
        let changed = s != self.current;
        self.current = s;
        if stale {
            if let Err(e) = self.save() {
                eprintln!("FleetStrip: settings not saved: {e}");
            }
        }
        changed
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let text = render(&self.current).map_err(std::io::Error::other)?;
        std::fs::write(path, text)?;
        self.modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_is_chosen_in_the_file() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-choose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        assert!(choose_desktop(&path, None).is_err());
        let text = "language = \"zh-Hans\"\n\n[[desktops]]\nname = \"天气\"\n\n[[desktops]]\nname = \"Photos\"\n";
        std::fs::write(&path, text).unwrap();
        // Some time ago: changed twice within a tick of the clock, a file would seem to be the same.
        let before = SystemTime::now() - std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(before).unwrap();
        let mut running = Store::open_at(Some(path.clone()), None);
        // Asked only which there are, the file stays as it is.
        let names = vec!["天气".to_string(), "Photos".to_string()];
        assert_eq!(choose_desktop(&path, None), Ok((names.clone(), 0)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(choose_desktop(&path, Some("next")), Ok((names.clone(), 1)));
        assert!(running.reload());
        assert_eq!((running.current.current_desktop.as_str(), running.current.language), ("Photos", Language::ZhHans));
        assert_eq!(running.current.desktops.len(), 2);
        assert!(choose_desktop(&path, Some("Gone")).unwrap_err().contains("天气, Photos"));
        // Settings not understood are not written over.
        std::fs::write(&path, "language = ").unwrap();
        assert!(choose_desktop(&path, Some("next")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "language = ");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_panel_has_its_own_display_settings_once_there_are_two() {
        let mut s = Settings::default();
        s.know_panel("a", "A", (1920, 400));
        s.change_display(Some("a"), DisplayChange::Brightness(70));
        // The only one: said for every panel, as before there were others.
        assert_eq!((s.display.brightness, s.panels[0].brightness), (70, None));
        s.know_panel("b", "B", (1280, 480));
        s.change_display(Some("b"), DisplayChange::Brightness(40));
        s.change_display(Some("b"), DisplayChange::Orientation(Orientation::Vertical));
        s.change_display(Some("a"), DisplayChange::Rotate(true));
        let of = |id| {
            let d = s.display_of(id);
            (d.brightness(), d.orientation, d.rotate_180)
        };
        assert_eq!(of(Some("a")), (70, Orientation::Horizontal, true));
        assert_eq!(of(Some("b")), (40, Orientation::Vertical, false));
        assert_eq!(of(None), (70, Orientation::Horizontal, false));
        // Seen again, it keeps what it has.
        s.know_panel("b", "B2", (1280, 480));
        assert_eq!((s.panels.len(), s.panels[1].name.as_str(), s.panels[1].brightness), (2, "B2", Some(40)));
        let text = render(&s).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn a_panel_written_by_hand_without_a_size_has_a_usable_one() {
        let s: Settings = toml::from_str("[[panels]]\nid = \"0416:5302\"\n").unwrap();
        assert_eq!(s.panels[0].size(), PANEL_SIZE);
        assert_eq!(PanelSettings { size: (1280, 480), ..Default::default() }.size(), (1280, 480));
    }

    #[test]
    fn a_widgets_unit_wins_over_the_settings() {
        assert!(TemperatureUnit::Auto.or(true));
        assert!(!TemperatureUnit::Auto.or(false));
        assert!(!TemperatureUnit::Celsius.or(true));
        assert!(TemperatureUnit::Fahrenheit.or(false));
    }

    #[test]
    fn fonts_are_written_by_language_and_read_as_earlier_versions_wrote_them() {
        let s: Settings = toml::from_str("[font]\nchinese = \"Songti SC\"\n").unwrap();
        assert_eq!((s.font.chinese.as_str(), s.font.latin.as_str()), ("Songti SC", FontSettings::LATIN));
        let text = render(&s).unwrap();
        assert!(text.contains("[font]\nlatin = \"SF Pro Rounded\"\nzh-Hans = \"Songti SC\"\n"), "{text}");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap().font, s.font);
    }

    #[test]
    fn round_trip_keeps_values() {
        let s = Settings {
            language: Language::ZhHans,
            appearance: Appearance::Dark,
            font: FontSettings { chinese: "Songti SC".into(), latin: "New York".into() },
            rotation: RotationSettings { minutes: 10 },
            display: DisplaySettings { orientation: Orientation::Vertical, rotate_180: true, ..Default::default() },
panels: vec![PanelSettings { id: "0416:5302".into(), name: "LCD".into(), size: (1280, 480), brightness: Some(50), ..Default::default() }],
            window: WindowSettings { show: WindowKind::Square, size: 25, edit_size: Some(50), position: Some((1200, -40)), ..Default::default() },
            machines: vec![
                MachineSettings {
                    name: "DGX-Spark0".into(),
                    ssh: "me@spark0".into(),
                    os: Os::Linux,
                    head: true,
                    llm_ports: vec![8000],
                    via: String::new(),
                },
                MachineSettings { name: "DGX-Spark1".into(), ssh: "DGX-Spark1".into(), via: "DGX-Spark0".into(), ..Default::default() },
                MachineSettings { ssh: "pc".into(), os: Os::Windows, ..Default::default() },
            ],
            weather: WeatherSettings { unit: TemperatureUnit::Celsius },
            stocks: StocksSettings { rising: Rising::Red },
            claude: ReplySettings { notify: true, sound: false },
            codex: ReplySettings { notify: false, sound: true },
            current_desktop: "天气".into(),
            desktops: {
                use crate::layout::{Board, Placed, Widget};
                let mut d = Desktop::empty("天气");
                d.set(Board::Square, Some(vec![Placed::new(Widget::Weather { city: "上海".into(), unit: TemperatureUnit::Celsius }, [0, 0], [4, 4])]));
                vec![d]
            },
            layout: Layouts::default(),
        };
        let text = render(&s).unwrap();
        assert!(text.contains("language = \"zh-Hans\""));
        assert!(text.contains("appearance = \"dark\""));
        assert!(text.contains("[[machines]]"));
        assert!(text.contains("show = \"square\""));
        assert!(text.contains("orientation = \"vertical\""));
        assert!(text.contains("position = [1200, -40]"));
        assert!(text.contains("current_desktop = \"天气\""), "{text}");
        assert!(text.contains("[[desktops]]\nname = \"天气\"\n\n[[desktops.square]]"), "{text}");
        assert!(text.contains("rising = \"red\""));
        assert!(text.contains("[claude]\nnotify = true\nsound = false"), "{text}");
        assert!(text.contains("[codex]\nnotify = false\nsound = true"), "{text}");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn layouts_of_earlier_versions_move_into_desktops_when_these_change() {
        use crate::layout::{Board, Placed, Widget};
        let text = "language = \"en\"\n[[layout.strip.fleet]]\nwidget = \"claude\"\nat = [0, 0]\nsize = [4, 4]\n";
        let mut s: Settings = toml::from_str(text).unwrap();
        assert!(s.has_old_layouts());
        let d = s.desktops();
        assert_eq!((d[0].name.as_str(), d[1].name.as_str()), ("Fleet", "Local"));
        assert_eq!(d[0].get(Board::Strip), vec![Placed::new(Widget::Claude, [0, 0], [4, 4])]);
        // Written again unchanged, the old layouts stay.
        let again: Settings = toml::from_str(&render(&s).unwrap()).unwrap();
        assert_eq!(again, s);
        s.desktops_mut()[1].name = "Mac".into();
        assert!(!s.has_old_layouts());
        let text = render(&s).unwrap();
        assert!(!text.contains("[[layout") && text.contains("[[desktops.strip]]\nwidget = \"claude\""), "{text}");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap().desktops()[0].get(Board::Strip), d[0].get(Board::Strip));
        // Nothing changed: FleetStrip's own two, in English whatever the language.
        let zh: Settings = toml::from_str("language = \"zh-Hans\"\n").unwrap();
        assert_eq!(zh.desktops()[1].name, "Local");
        let hant: Settings = toml::from_str("language = \"zh-Hant\"\n").unwrap();
        assert_eq!((hant.language, hant.language.resolve()), (Language::ZhHant, Lang::ZhHant));
        assert!(render(&hant).unwrap().contains("language = \"zh-Hant\""));
    }

    #[test]
    fn a_desktop_of_fleetstrip_chosen_by_a_former_name_stays_chosen() {
        let chose = |text: &str| parse(text).unwrap().current_desktop;
        assert_eq!(chose("language = \"zh-Hans\"\ncurrent_desktop = \"本机\"\n"), "Local");
        assert_eq!(chose("current_desktop = \"This Mac\"\n"), "Local");
        assert_eq!(chose("current_desktop = \"机群\"\n"), "Fleet");
        // Desktops of the user's own keep their names, former ones or not.
        assert_eq!(chose("current_desktop = \"本机\"\n[[desktops]]\nname = \"本机\"\n"), "本机");
        assert_eq!(chose("current_desktop = \"This Mac\"\n[[desktops]]\nname = \"This Mac\"\n"), "This Mac");
        assert_eq!(chose("current_desktop = \"天气\"\n"), "天气");
    }

    #[test]
    fn fleetstrip_s_own_desktops_keep_their_names_in_the_file() {
        let text = "current_desktop = \"ThisMac\"\n\n[[desktops]]\nname = \"ThisMac\"\npreset = \"alone\"\nbuiltin = true\n\n\
                    [[desktops]]\nname = \"机群 ff\"\nfallback = \"ThisMac\"\npreset = \"fleet\"\nbuiltin = true\n\n\
                    [[desktops]]\nname = \"VideoPlay\"\n";
        let s = parse(text).unwrap();
        let names: Vec<_> = s.desktops.iter().map(|d| (d.name.as_str(), d.fallback.as_str())).collect();
        assert_eq!(names, [("Local", ""), ("Fleet", "Local"), ("VideoPlay", "")]);
        assert_eq!(s.current_desktop, "Local");
    }

    #[test]
    fn fleetstrip_s_own_desktops_written_by_an_earlier_version_are_known() {
        let text = "[[desktops]]\nname = \"Photos\"\n\n[[desktops]]\nname = \"本机\"\npreset = \"alone\"\n\n\
                    [[desktops]]\nname = \"机群 ff\"\npreset = \"fleet\"\n\n[[desktops]]\nname = \"Copy\"\npreset = \"alone\"\n";
        let own: Vec<bool> = parse(text).unwrap().desktops.iter().map(|d| d.builtin).collect();
        assert_eq!(own, [false, true, true, false]);
        // Marked once, the marks are kept as they are.
        let marked = text.replace("name = \"Copy\"\n", "name = \"Copy\"\nbuiltin = true\n");
        let own: Vec<bool> = parse(&marked).unwrap().desktops.iter().map(|d| d.builtin).collect();
        assert_eq!(own, [false, false, false, true]);
    }

    #[test]
    fn machines_and_what_earlier_versions_wrote() {
        let s: Settings = toml::from_str("[[machines]]\nssh = \"spark0\"\nllm_ports = [8000]\n").unwrap();
        assert_eq!(s.machines[0].os, Os::Linux);
        // The sparkDash table of earlier versions is passed over.
        let old: Settings = toml::from_str("language = \"en\"\n[sparkdash]\nenabled = true\naddress = \"http://127.0.0.1:5555\"\n").unwrap();
        assert_eq!(old.language, Language::En);
        assert!(!render(&old).unwrap().contains("sparkdash"));
        // A machine without an ssh destination makes the file not understood, as any wrong value does.
        assert!(toml::from_str::<Settings>("[[machines]]\nname = \"x\"\n").is_err());
    }

    #[test]
    fn machine_destinations() {
        let m = |ssh: &str| MachineSettings { ssh: ssh.into(), ..Default::default() };
        assert!(m("sts@DGX-Spark0").is_valid());
        assert!(!m("-oProxyCommand=x").is_valid());
        assert!(!m("a b").is_valid());
        assert!(!m("").is_valid());
        assert_eq!(m("sts@DGX-Spark0").display_name(), "DGX-Spark0");
        assert_eq!(m("ssh://me@10.0.0.7:2222").display_name(), "10.0.0.7");
        assert_eq!(MachineSettings { name: " RTX5090 ".into(), ..m("pc") }.display_name(), "RTX5090");
    }

    #[test]
    fn missing_keys_fall_back_to_defaults() {
        let s: Settings = toml::from_str("[display]\nrotate_180 = true\n").unwrap();
        assert!(s.display.rotate_180);
        assert_eq!(s.display.orientation, Orientation::Horizontal);
        assert_eq!(s.language, Language::Auto);
        assert_eq!(s.appearance, Appearance::Auto);
        assert_eq!(s.display.output_height(), 400);
        assert_eq!(s.display.brightness(), 90);
    }

    #[test]
    fn brightness_stays_where_a_picture_is_seen() {
        let at = |b: u32| DisplaySettings { brightness: b, ..Default::default() }.brightness();
        assert_eq!(at(60), 60);
        assert_eq!(at(0), BRIGHTNESS_MIN);
        assert_eq!(at(250), 100);
    }

    #[test]
    fn earlier_settings_are_copied_once() {
        let root = std::env::temp_dir().join(format!("fleetstrip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let legacy = root.join("Application Support/FleetStrip/settings.toml");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, "language = \"zh-Hans\"\n[display]\nrotate_180 = true\n").unwrap();
        let path = root.join(".config/fleetstrip/settings.toml");

        let s = Store::open_at(Some(path.clone()), Some(legacy.clone()));
        assert_eq!(s.current.language, Language::ZhHans);
        assert!(s.current.display.rotate_180);
        // Written with the current comments; the old file stays for older versions.
        assert!(std::fs::read_to_string(&path).unwrap().contains("[[machines]]"));
        assert!(legacy.exists());

        // Once there, the new file wins.
        std::fs::write(&legacy, "language = \"en\"\n").unwrap();
        assert_eq!(Store::open_at(Some(path.clone()), Some(legacy.clone())).current.language, Language::ZhHans);

        // Nothing earlier: the defaults.
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&legacy).unwrap();
        let s = Store::open_at(Some(path.clone()), Some(legacy));
        assert_eq!(s.current, Settings::default());
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_app_and_the_command_line_share_one_file() {
        if cfg!(target_os = "macos") {
            assert!(path().unwrap().ends_with(".config/fleetstrip/settings.toml"));
        }
    }

    #[test]
    fn window_sizes() {
        let w = |size| WindowSettings { size, ..Default::default() };
        assert_eq!(WindowSettings::default().fraction(), 0.5);
        assert_eq!(w(75).fraction(), 0.75);
        assert_eq!(w(30).fraction(), 0.25);
        assert_eq!(w(100).fraction(), 0.75);
        assert_eq!(w(0).fraction(), 0.25);
        let s: Settings = toml::from_str("[window]\nshow = \"strip\"\n").unwrap();
        assert_eq!(s.window, WindowSettings { show: WindowKind::Strip, ..Default::default() });
    }

    #[test]
    fn appearance_asks_the_system_only_when_following_it() {
        assert_eq!(Appearance::Light.resolve(|| panic!("not asked")), Mode::Light);
        assert_eq!(Appearance::Auto.resolve(|| true), Mode::Dark);
        assert_eq!(Appearance::Auto.resolve(|| false), Mode::Light);
    }

    #[test]
    fn the_window_is_opaque_unless_said_otherwise() {
        let of = |text: &str| toml::from_str::<Settings>(text).unwrap().window.opacity();
        assert_eq!(of("[window]\nshow = \"strip\"\n"), 100);
        assert_eq!(of("[window]\nopacity = 75\n"), 75);
        assert_eq!(of("[window]\nopacity = 60\n"), 50);
        // Never too faint to read, whatever is typed.
        assert_eq!(of("[window]\nopacity = 0\n"), 50);
    }

    #[test]
    fn the_window_turned_on_again_shows_what_it_did() {
        let mut w = WindowSettings::default();
        assert_eq!(w.toggled(), WindowKind::Strip);
        w.choose(WindowKind::Square);
        assert_eq!(w.toggled(), WindowKind::Off);
        w.choose(WindowKind::Off);
        // Off chosen twice does not forget it, and the settings file keeps it.
        w.choose(WindowKind::Off);
        let text = toml::to_string(&w).unwrap();
        assert!(text.contains("last = \"square\""), "{text}");
        assert_eq!(toml::from_str::<WindowSettings>(&text).unwrap().toggled(), WindowKind::Square);
    }
}
