//! What Linux has: fonts by fontconfig, HID devices by hidraw, the language
//! and region by the environment, the appearance by the desktop's portal.

mod chinese;
mod fonts;
mod heif;
mod hid;
mod media;

pub use fonts::{fallback_faces, font_family, font_set};
pub use hid::HidDevice;
pub use media::{Video, decode_image, open_gif};

use crate::config::WindowSettings;
use crate::floating::Event;
use crate::platform::LoginItem;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// `text`, the name of a place, with its Chinese characters as Traditional
/// Chinese writes them, or else as Simplified Chinese does.
pub fn chinese_as(text: &str, traditional: bool) -> Option<String> {
    chinese::written(text, traditional)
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

/// How many seconds clocks in the time zone called `zone` are ahead of UTC at
/// `unix`, as the system's `date` works it out. None for a name it does not know.
pub fn utc_offset(zone: &str, unix: i64) -> Option<i32> {
    let known = ["/usr/share/zoneinfo", "/usr/lib/zoneinfo"].iter().any(|d| Path::new(d).join(zone).is_file());
    if !known || zone.contains("..") {
        return None;
    }
    let out = Command::new("date").env("TZ", zone).args(["-d", &format!("@{unix}"), "+%z"]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let z = text.trim();
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let (h, m) = (z.get(1..3)?.parse::<i32>().ok()?, z.get(3..5)?.parse::<i32>().ok()?);
    Some(sign * (h * 3600 + m * 60))
}

/// The locale for one kind of thing, such as LC_TIME for dates: "en_US.UTF-8".
fn locale_for(kind: &str) -> Option<String> {
    ["LC_ALL", kind, "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// The day weeks start on, 0 for Sunday, as the locale for dates has it. Monday,
/// as ISO 8601 has it, where that is of no region ("C") or not installed.
pub fn first_weekday() -> u32 {
    // The environment stays the same while FleetStrip runs.
    static DAY: OnceLock<u32> = OnceLock::new();
    let ask = || {
        locale_for("LC_TIME").filter(|l| !["C", "POSIX"].contains(&l.split('.').next().unwrap_or("")))?;
        let out = Command::new("locale").args(["first_weekday", "week-1stday"]).output().ok()?;
        // It complains of a locale not installed, and answers for "C".
        out.stderr.is_empty().then(|| weekday(&String::from_utf8_lossy(&out.stdout)))?
    };
    *DAY.get_or_init(|| ask().unwrap_or(1))
}

/// The day weeks start on, from what `locale` says of it: which day of the week
/// that is, counted from 1, and the date of one that counts as day 1.
fn weekday(said: &str) -> Option<u32> {
    let mut lines = said.lines().map(str::trim);
    let first: u32 = lines.next()?.parse().ok().filter(|n| (1..=7).contains(n))?;
    let day_one = match lines.next()? {
        "19971130" => 0, // a Sunday
        "19971201" => 1,
        _ => return None,
    };
    Some((day_one + first - 1) % 7)
}

/// Whether the desktop is dark, which its portal tells programs. Also dark
/// without a desktop to go by, as on a machine nobody is logged in to.
pub fn system_dark() -> bool {
    let out = Command::new("busctl")
        // A portal that does not run is not started: there is no desktop then.
        .args(["--user", "--auto-start=no", "--timeout=1", "call", "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop"])
        .args(["org.freedesktop.portal.Settings", "Read", "ss", "org.freedesktop.appearance", "color-scheme"])
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(out) if out.status.success() => prefers_dark(&String::from_utf8_lossy(&out.stdout)),
        _ => true,
    }
}

/// From the portal's answer, such as "v v u 1": 1 is dark, 2 light, and 0 no
/// preference, which desktops show as light.
fn prefers_dark(answer: &str) -> bool {
    answer.trim_end().ends_with("u 1")
}

pub fn screen_locked() -> bool {
    false
}

pub fn fahrenheit() -> bool {
    locale_for("LC_MEASUREMENT").is_some_and(|v| crate::platform::fahrenheit_region(&v))
}

/// The program a process runs.
pub fn program_path(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

pub fn open_for_editing(path: &Path) {
    let _ = Command::new("xdg-open").arg(path).spawn();
}

/// No floating window here: `floating::SUPPORTED` is false.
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

/// No dialogs here: the settings file takes a path.
pub fn choose_media(_message: &str, _choose: &str, _start: Option<&Path>) -> Option<PathBuf> {
    None
}

/// Nothing is done that needs asking first.
pub fn confirm(_title: &str, _message: &str, _ok: &str, _cancel: &str) -> bool {
    false
}

/// Settings that need text are made in the settings file.
pub fn ask_text(_title: &str, _message: &str, _initial: &str, _ok: &str, _cancel: &str) -> Option<String> {
    None
}

/// No gallery: layouts are edited in the floating window, which there is none of.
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

pub fn login_item() -> LoginItem {
    LoginItem::Unavailable
}

pub fn set_login_item(_on: bool) -> Result<LoginItem, String> {
    Err("not supported on Linux: see docs/linux.md for the service".into())
}

/// No settings window: `settings_window::SUPPORTED` is false.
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

/// Nothing is clicked here: there is no floating window.
pub fn bring_forward(_pid: i32, _folder: Option<&str>) {}

pub fn open_address(_address: &str) {}

/// No notifications or sounds.
pub fn ask_to_notify() {}

pub fn notify(_title: &str, _body: &str) {}

pub fn play_sound() {}

/// No keyboard shortcuts: there is no menu either.
pub struct DesktopShortcuts;

impl DesktopShortcuts {
    pub fn new(_on_press: impl Fn(i32) + 'static) -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_start_as_the_locale_says() {
        // en_US, en_GB, and one that counts from a Monday.
        assert_eq!(weekday("1\n19971130\n"), Some(0));
        assert_eq!(weekday("2\n19971130\n"), Some(1));
        assert_eq!(weekday("1\n19971201\n"), Some(1));
        assert_eq!(weekday("7\n19971130\n"), Some(6));
        assert_eq!((weekday(""), weekday("0\n19971130\n"), weekday("1\n\n")), (None, None, None));
    }

    #[test]
    fn a_desktop_says_whether_it_is_dark() {
        assert!(prefers_dark("v v u 1\n"));
        assert!(!prefers_dark("v v u 2\n") && !prefers_dark("v v u 0\n") && !prefers_dark(""));
    }
}
