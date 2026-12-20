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
use crate::layout::Layouts;
use crate::platform;
use crate::theme::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

pub const DEFAULT_SPARKDASH: &str = "http://127.0.0.1:5555";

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
    /// The desktop chosen, by name; the first when none has this name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub current_desktop: String,
    pub sparkdash: SparkDashSettings,
    pub display: DisplaySettings,
    pub window: WindowSettings,
    pub weather: WeatherSettings,
    pub stocks: StocksSettings,
    pub claude: ReplySettings,
    pub codex: ReplySettings,
    /// Machines FleetStrip reads itself over SSH. When any are listed, sparkDash is not asked.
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemperatureUnit {
    /// As the system's Language & Region settings say.
    #[default]
    Auto,
    Celsius,
    Fahrenheit,
}

impl TemperatureUnit {
    pub fn fahrenheit(self) -> bool {
        match self {
            TemperatureUnit::Auto => platform::fahrenheit(),
            TemperatureUnit::Celsius => false,
            TemperatureUnit::Fahrenheit => true,
        }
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
            Rising::Auto => lang == Lang::ZhHans,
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

/// Where the other machines are read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FleetSource {
    Off,
    SparkDash,
    /// FleetStrip's own `[[machines]]`, read over SSH.
    Machines,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SparkDashSettings {
    /// Read the machines from sparkDash at all.
    pub enabled: bool,
    pub address: String,
}

/// Which way the USB panel is mounted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Lying on its long side: the picture is 1920 x 400.
    #[default]
    Horizontal,
    /// Standing on its end, turned a quarter clockwise from lying: the picture
    /// is 400 x 1920, its top along what was the panel's left edge.
    /// `rotate_180` turns it the other way up.
    Vertical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub orientation: Orientation,
    /// For a panel mounted upside down.
    pub rotate_180: bool,
    /// Height of the picture sent over USB. The 11.3" glass shows 400 rows;
    /// other panels of the same family may need more. Allowed: 400 to 480.
    pub output_height: u32,
    /// How bright the panel's picture is, in percent: 10 to 100. The panel has
    /// no control of its own backlight, so the picture itself is darkened.
    pub brightness: u32,
    /// While a picture moves, send it with colour at half resolution (4:2:0),
    /// which the panel decodes twice as fast, so videos play at 20 frames a
    /// second instead of 10. Off, pictures always keep full colour resolution.
    pub smooth_video: bool,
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

/// A small window on the computer's own screen, kept above other windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    pub show: WindowKind,
    /// Percent of the picture's size in points (1920 x 400 or 400 x 400): 75, 50 or 25.
    pub size: u32,
    /// Top-left corner where the window was left, in points from the top left
    /// of the main screen. None until it is first moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<(i32, i32)>,
}

impl WindowSettings {
    pub const SIZES: [u32; 3] = [75, 50, 25];

    /// The size as a fraction, the nearest allowed one for a value typed by hand.
    pub fn fraction(&self) -> f64 {
        let size = Self::SIZES.into_iter().min_by_key(|s| s.abs_diff(self.size)).unwrap_or(50);
        size as f64 / 100.0
    }
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self { show: WindowKind::Off, size: 50, position: None }
    }
}

impl Default for SparkDashSettings {
    fn default() -> Self {
        Self { enabled: true, address: DEFAULT_SPARKDASH.into() }
    }
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { orientation: Orientation::Horizontal, rotate_180: false, output_height: 400, brightness: 100, smooth_video: true }
    }
}

impl Language {
    pub fn resolve(self) -> Lang {
        match self {
            Language::Auto => Lang::from_preferences(&platform::preferred_languages()),
            Language::En => Lang::En,
            Language::ZhHans => Lang::ZhHans,
        }
    }

    pub fn of(lang: Lang) -> Language {
        match lang {
            Lang::En => Language::En,
            Lang::ZhHans => Language::ZhHans,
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

impl Settings {
    pub fn output_height(&self) -> u32 {
        if (400..=480).contains(&self.display.output_height) { self.display.output_height } else { 400 }
    }

    /// The panel's brightness in percent, kept between `BRIGHTNESS_MIN` and 100
    /// so that a picture is always seen.
    pub fn brightness(&self) -> u32 {
        self.display.brightness.clamp(BRIGHTNESS_MIN, 100)
    }

    /// The sparkDash base address without a trailing slash, or None if it is
    /// switched off, not a plain http address, or not used because machines are listed.
    pub fn sparkdash_address(&self) -> Option<String> {
        if !self.sparkdash.enabled || !self.machines.is_empty() {
            return None;
        }
        normalize_address(&self.sparkdash.address)
    }

    /// The desktops: the user's, or FleetStrip's own two with the layouts an
    /// earlier version kept.
    pub fn desktops(&self) -> Vec<Desktop> {
        if !self.desktops.is_empty() {
            return self.desktops.clone();
        }
        let t = self.language.resolve().strings();
        desktop::builtin(t.desktop_fleet, t.desktop_alone, &self.layout)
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

    pub fn fleet_source(&self) -> FleetSource {
        if !self.machines.is_empty() {
            FleetSource::Machines
        } else if self.sparkdash_address().is_some() {
            FleetSource::SparkDash
        } else {
            FleetSource::Off
        }
    }
}

/// "127.0.0.1:5555/" -> "http://127.0.0.1:5555". Only http is supported.
pub fn normalize_address(s: &str) -> Option<String> {
    let mut s = s.trim().trim_end_matches('/').to_string();
    if s.is_empty() {
        return None;
    }
    if !s.contains("://") {
        s = format!("http://{s}");
    }
    let rest = s.strip_prefix("http://")?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    Some(s)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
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

/// The settings file as text, with a comment in the user's language on top.
pub fn render(settings: &Settings) -> Result<String, toml::ser::Error> {
    let header = settings.language.resolve().strings().settings_header;
    Ok(format!("{header}{}", toml::to_string(settings)?))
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
                Some(text) => match toml::from_str::<Settings>(text) {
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
        match toml::from_str::<Settings>(&text) {
            Ok(s) if s != self.current => {
                self.current = s;
                true
            }
            Ok(_) => false,
            Err(e) => {
                eprintln!("FleetStrip: settings file not understood, keeping the last good one: {e}");
                false
            }
        }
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
    fn addresses() {
        assert_eq!(normalize_address(" 127.0.0.1:5555/ ").as_deref(), Some("http://127.0.0.1:5555"));
        assert_eq!(normalize_address("http://spark0.local:5555").as_deref(), Some("http://spark0.local:5555"));
        assert_eq!(normalize_address("https://example.com"), None);
        assert_eq!(normalize_address(""), None);
    }

    #[test]
    fn round_trip_keeps_values() {
        let s = Settings {
            language: Language::ZhHans,
            appearance: Appearance::Dark,
            display: DisplaySettings { orientation: Orientation::Vertical, rotate_180: true, ..Default::default() },
            window: WindowSettings { show: WindowKind::Square, size: 25, position: Some((1200, -40)) },
            sparkdash: SparkDashSettings { address: "http://10.0.0.2:5555".into(), ..Default::default() },
            machines: vec![
                MachineSettings {
                    name: "DGX-Spark0".into(),
                    ssh: "me@spark0".into(),
                    os: Os::Linux,
                    head: true,
                    llm_ports: vec![8000],
                },
                MachineSettings { name: String::new(), ssh: "pc".into(), os: Os::Windows, head: false, llm_ports: vec![] },
            ],
            weather: WeatherSettings { unit: TemperatureUnit::Celsius },
            stocks: StocksSettings { rising: Rising::Red },
            claude: ReplySettings { notify: true, sound: false },
            codex: ReplySettings { notify: false, sound: true },
            current_desktop: "天气".into(),
            desktops: {
                use crate::layout::{Board, Placed, Widget};
                let mut d = Desktop::empty("天气");
                d.set(Board::Square, Some(vec![Placed::new(Widget::Weather { city: "上海".into() }, [0, 0], [4, 4])]));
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
        assert_eq!((d[0].name.as_str(), d[1].name.as_str()), ("Fleet", "This Mac"));
        assert_eq!(d[0].get(Board::Strip), vec![Placed::new(Widget::Claude, [0, 0], [4, 4])]);
        // Written again unchanged, the old layouts stay.
        let again: Settings = toml::from_str(&render(&s).unwrap()).unwrap();
        assert_eq!(again, s);
        s.desktops_mut()[1].name = "Mac".into();
        assert!(!s.has_old_layouts());
        let text = render(&s).unwrap();
        assert!(!text.contains("[[layout") && text.contains("[[desktops.strip]]\nwidget = \"claude\""), "{text}");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap().desktops()[0].get(Board::Strip), d[0].get(Board::Strip));
        // Nothing changed: FleetStrip's own two, in the language of the settings.
        let zh: Settings = toml::from_str("language = \"zh-Hans\"\n").unwrap();
        assert_eq!(zh.desktops()[0].name, "机群");
    }

    #[test]
    fn listed_machines_replace_sparkdash() {
        let mut s: Settings = toml::from_str("[[machines]]\nssh = \"spark0\"\nllm_ports = [8000]\n").unwrap();
        assert_eq!(s.machines[0].os, Os::Linux);
        assert_eq!(s.fleet_source(), FleetSource::Machines);
        assert_eq!(s.sparkdash_address(), None);
        s.machines.clear();
        assert_eq!(s.fleet_source(), FleetSource::SparkDash);
        s.sparkdash.enabled = false;
        assert_eq!(s.fleet_source(), FleetSource::Off);
        // A machine without an ssh destination makes the file not understood, as any wrong value does.
        assert!(toml::from_str::<Settings>("[[machines]]\nname = \"x\"\n").is_err());
    }

    #[test]
    fn machine_destinations() {
        let m = |ssh: &str| MachineSettings { name: String::new(), ssh: ssh.into(), os: Os::Linux, head: false, llm_ports: vec![] };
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
        assert_eq!(s.output_height(), 400);
        assert_eq!(s.brightness(), 100);
        assert_eq!(s.sparkdash_address().as_deref(), Some(DEFAULT_SPARKDASH));
    }

    #[test]
    fn brightness_stays_where_a_picture_is_seen() {
        let at = |b: u32| Settings { display: DisplaySettings { brightness: b, ..Default::default() }, ..Default::default() }.brightness();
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
        assert_eq!(s.window, WindowSettings { show: WindowKind::Strip, size: 50, position: None });
    }

    #[test]
    fn appearance_asks_the_system_only_when_following_it() {
        assert_eq!(Appearance::Light.resolve(|| panic!("not asked")), Mode::Light);
        assert_eq!(Appearance::Auto.resolve(|| true), Mode::Dark);
        assert_eq!(Appearance::Auto.resolve(|| false), Mode::Light);
    }
}
