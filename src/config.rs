//! Settings, kept in a small TOML file the user may edit by hand.
//!
//! macOS: ~/Library/Application Support/FleetStrip/settings.toml
//! Linux: $XDG_CONFIG_HOME/fleetstrip/settings.toml (default ~/.config)
//! Windows: %APPDATA%\FleetStrip\settings.toml

use crate::i18n::Lang;
use crate::platform;
use crate::theme::Mode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

pub const DEFAULT_SPARKDASH: &str = "http://127.0.0.1:5555";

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
    pub sparkdash: SparkDashSettings,
    pub display: DisplaySettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SparkDashSettings {
    /// Read the machines from sparkDash at all.
    pub enabled: bool,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    /// For a panel mounted upside down.
    pub rotate_180: bool,
    /// Height of the picture sent over USB. The 11.3" glass shows 400 rows;
    /// other panels of the same family may need more. Allowed: 400 to 480.
    pub output_height: u32,
}

impl Default for SparkDashSettings {
    fn default() -> Self {
        Self { enabled: true, address: DEFAULT_SPARKDASH.into() }
    }
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self { rotate_180: false, output_height: 400 }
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

    /// The sparkDash base address without a trailing slash, or None if it is
    /// switched off or not a plain http address.
    pub fn sparkdash_address(&self) -> Option<String> {
        if !self.sparkdash.enabled {
            return None;
        }
        normalize_address(&self.sparkdash.address)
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

pub fn dir() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        Some(home()?.join("Library/Application Support/FleetStrip"))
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
        let path = path();
        let mut s = Self { path, modified: None, current: Settings::default() };
        if s.path.as_ref().is_some_and(|p| !p.exists()) {
            let _ = s.save();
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
            display: DisplaySettings { rotate_180: true, ..Default::default() },
            sparkdash: SparkDashSettings { address: "http://10.0.0.2:5555".into(), ..Default::default() },
        };
        let text = render(&s).unwrap();
        assert!(text.contains("language = \"zh-Hans\""));
        assert!(text.contains("appearance = \"dark\""));
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn missing_keys_fall_back_to_defaults() {
        let s: Settings = toml::from_str("[display]\nrotate_180 = true\n").unwrap();
        assert!(s.display.rotate_180);
        assert_eq!(s.language, Language::Auto);
        assert_eq!(s.appearance, Appearance::Auto);
        assert_eq!(s.output_height(), 400);
        assert_eq!(s.sparkdash_address().as_deref(), Some(DEFAULT_SPARKDASH));
    }

    #[test]
    fn appearance_asks_the_system_only_when_following_it() {
        assert_eq!(Appearance::Light.resolve(|| panic!("not asked")), Mode::Light);
        assert_eq!(Appearance::Auto.resolve(|| true), Mode::Dark);
        assert_eq!(Appearance::Auto.resolve(|| false), Mode::Light);
    }
}
