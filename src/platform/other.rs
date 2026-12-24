//! What Linux and Windows have in common: placeholders, mostly, for what is on macOS only so far.

use super::LoginItem;
use crate::config::WindowSettings;
use crate::floating::Event;
use std::path::{Path, PathBuf};

pub fn edit_keys() {}

pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}

pub fn login_item() -> LoginItem {
    LoginItem::Unavailable
}

pub fn set_login_item(_on: bool) -> Result<LoginItem, String> {
    Err("not supported on this system yet".into())
}

/// Not yet: a dialog to choose pictures and videos is for macOS only; the settings file takes a path.
pub fn choose_media(_message: &str, _choose: &str, _start: Option<&Path>) -> Option<PathBuf> {
    None
}

/// A PNG file as premultiplied RGBA, scaled down so its longer side is at most
/// `max_side` pixels. Other formats are read on macOS only, for now.
pub fn decode_image(path: &Path, max_side: u32) -> Option<(Vec<u8>, u32, u32)> {
    let png = tiny_skia::Pixmap::load_png(path).ok()?;
    let k = (max_side as f32 / png.width().max(png.height()) as f32).min(1.0);
    let (w, h) = (((png.width() as f32 * k).round() as u32).max(1), ((png.height() as f32 * k).round() as u32).max(1));
    let mut out = tiny_skia::Pixmap::new(w, h)?;
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, png.as_ref(), &paint, tiny_skia::Transform::from_scale(k, k), None);
    Some((out.take(), w, h))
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

pub struct Animation;

impl Animation {
    pub fn open(_path: &Path, _side: u32) -> Option<Animation> {
        None
    }

    pub fn len(&self) -> usize {
        0
    }

    pub fn is_empty(&self) -> bool {
        true
    }

    pub fn frame(&self, _i: usize) -> Option<((Vec<u8>, u32, u32), f64)> {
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

/// No dialogs yet: nothing is done that needs asking first.
pub fn confirm(_title: &str, _message: &str, _ok: &str, _cancel: &str) -> bool {
    false
}

/// No dialogs yet: settings that need text are made in the settings file.
pub fn ask_text(_title: &str, _message: &str, _initial: &str, _ok: &str, _cancel: &str) -> Option<String> {
    None
}

/// No floating window yet: `floating::SUPPORTED` is false, so the menu does not offer it.
pub struct FloatingWindow;

impl FloatingWindow {
    pub fn new(_on_event: impl Fn(Event) + 'static) -> Self {
        Self
    }

    pub fn apply(&mut self, _settings: &WindowSettings, _strip: (u32, u32)) {}

    pub fn stay_under(&mut self, _other: Option<isize>) {}

    pub fn edit(&mut self, _size: Option<(u32, u32)>) -> f64 {
        1.0
    }

    pub fn move_with_mouse(&mut self) {}

    pub fn resize_edited(&mut self, _percent: u32) -> Option<f64> {
        None
    }

    pub fn sizes(&self) -> Vec<(u32, bool, bool)> {
        Vec::new()
    }

    pub fn show_picture(&mut self, _rgba: Vec<u8>, _width: u32, _height: u32, _theme: &'static crate::theme::Theme) {}

    pub fn hover(&mut self, _over: bool) {}

    pub fn find_mouse(&mut self) {}

    pub fn set_language(&mut self, _t: &crate::i18n::Strings) {}

    pub fn resize(&mut self, _percent: u32) -> bool {
        false
    }

    pub fn view(&self) -> Option<*const std::ffi::c_void> {
        None
    }

    pub fn frame(&self) -> Option<crate::floating::Frame> {
        None
    }

    pub fn picture_point(&self, _mouse: (f64, f64), _middle: (f64, f64)) -> Option<(f64, f64)> {
        None
    }
}

/// No gallery yet: layouts are edited in the floating window, which there is none of.
pub struct GalleryWindow;

impl GalleryWindow {
    pub fn new(_on_event: impl Fn(crate::gallery::Event) + 'static) -> Self {
        Self
    }

    pub fn is_open(&self) -> bool {
        false
    }

    pub fn open(&mut self, _shown: &crate::gallery::Shown, _beside: crate::floating::Frame) {}

    pub fn close(&mut self) {}

    pub fn follow(&mut self, _shown: &crate::gallery::Shown) {}

    pub fn say(&self, _problem: Option<&str>) {}

    pub fn stay_under(&mut self, _other: Option<isize>) {}
}

/// No settings window yet: `settings_window::SUPPORTED` is false, so the menu opens the settings file.
pub struct SettingsWindow;

impl SettingsWindow {
    pub fn new(_on_change: impl Fn(crate::settings_window::Change) + 'static) -> Self {
        Self
    }

    pub fn open(&mut self, _status: &crate::engine::Status) {}

    pub fn show(&mut self, _status: &crate::engine::Status) {}

    pub fn number(&self) -> Option<isize> {
        None
    }

    pub fn show_login(&self) {}
}

/// No keyboard shortcuts yet, so the menu shows none.
pub struct DesktopShortcuts;

impl DesktopShortcuts {
    pub fn new(_on_press: impl Fn(i32) + 'static) -> Self {
        Self
    }
}
