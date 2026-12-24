//! What Linux and Windows have in common: placeholders, mostly, for what is on macOS only so far.

use std::path::{Path, PathBuf};

pub fn edit_keys() {}

pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}

/// Not yet: videos and animated pictures are read on macOS only, for now.
pub struct Video;

impl Video {
    pub fn open(_path: &Path, _size: (u32, u32), _fit: bool, _from: f64) -> Option<Video> {
        None
    }

    pub fn next(&mut self, _from: f64) -> Option<(f64, (Vec<u8>, u32, u32))> {
        None
    }
}

/// Not yet: bringing a session's app forward is for macOS only.
pub fn host_app(_pid: i32) -> Option<PathBuf> {
    None
}

/// No notifications or sounds yet.
pub fn ask_to_notify() {}

pub fn notify(_title: &str, _body: &str) {}

pub fn play_sound() {}

/// No keyboard shortcuts yet, so the menu shows none.
pub struct DesktopShortcuts;

impl DesktopShortcuts {
    pub fn new(_on_press: impl Fn(i32) + 'static) -> Self {
        Self
    }
}
