//! Placeholders so the crate builds on Linux and Windows. The ports fill these in.

use super::{FaceSource, FontSet, LoginItem};
use crate::config::WindowSettings;
use crate::floating::Event;
use std::path::{Path, PathBuf};

pub fn font_set() -> FontSet {
    let candidates = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Medium.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Medium.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
    ];
    let face = candidates
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .map(|path| FaceSource { path, index: 0, weight: None });
    FontSet { latin: [face.clone(), face.clone(), face.clone()], cjk: [face.clone(), face.clone(), face] }
}

/// From LANGUAGE, LC_ALL or LANG, for example "zh_CN.UTF-8".
pub fn preferred_languages() -> Vec<String> {
    ["LANGUAGE", "LC_ALL", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .flat_map(|v| v.split(':').map(String::from).collect::<Vec<_>>())
        .filter(|v| !v.is_empty())
        .collect()
}

pub fn system_dark() -> bool {
    false
}

/// From LC_ALL or LANG, for example "en_US.UTF-8".
pub fn fahrenheit() -> bool {
    ["LC_ALL", "LC_MEASUREMENT", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .is_some_and(|v| super::fahrenheit_region(&v))
}

pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}

pub fn login_item() -> LoginItem {
    LoginItem::Unavailable
}

pub fn set_login_item(_on: bool) -> Result<LoginItem, String> {
    Err("not supported on this system yet".into())
}

/// The program a process runs, where the system tells: on Linux.
pub fn program_path(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// Not yet: bringing a session's app forward is for macOS only.
pub fn host_app(_pid: i32) -> Option<PathBuf> {
    None
}

/// No notifications or sounds yet.
pub fn ask_to_notify() {}

pub fn notify(_title: &str, _body: &str) {}

pub fn play_sound() {}

/// No dialogs yet: settings that need text are made in the settings file.
pub fn ask_text(_title: &str, _message: &str, _initial: &str, _ok: &str, _cancel: &str) -> Option<String> {
    None
}

pub fn open_for_editing(path: &Path) {
    let opener = if cfg!(windows) { "notepad" } else { "xdg-open" };
    let _ = std::process::Command::new(opener).arg(path).spawn();
}

/// No floating window yet: `floating::SUPPORTED` is false, so the menu does not offer it.
pub struct FloatingWindow;

impl FloatingWindow {
    pub fn new(_on_event: impl Fn(Event) + 'static) -> Self {
        Self
    }

    pub fn apply(&mut self, _settings: &WindowSettings) {}

    pub fn edit(&mut self, _size: Option<(u32, u32)>) -> f64 {
        1.0
    }

    pub fn show_picture(&mut self, _rgba: Vec<u8>, _width: u32, _height: u32, _outline: crate::theme::Rgba) {}

    pub fn view(&self) -> Option<*const std::ffi::c_void> {
        None
    }
}
