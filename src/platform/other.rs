//! Placeholders so the crate builds on Linux and Windows. The ports fill these in.

use super::{FaceSource, FontSet, LoginItem};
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

pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}

pub fn login_item() -> LoginItem {
    LoginItem::Unavailable
}

pub fn set_login_item(_on: bool) -> Result<LoginItem, String> {
    Err("not supported on this system yet".into())
}

pub fn open_for_editing(path: &Path) {
    let opener = if cfg!(windows) { "notepad" } else { "xdg-open" };
    let _ = std::process::Command::new(opener).arg(path).spawn();
}
