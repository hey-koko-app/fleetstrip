//! What Linux has: fonts by fontconfig, HID devices by hidraw, the language
//! and region by the environment.

mod fonts;
mod hid;

pub use fonts::{fallback_faces, font_family, font_set};
pub use hid::HidDevice;

use std::path::{Path, PathBuf};

/// Chinese characters are not converted yet.
pub fn chinese_as(_text: &str, _traditional: bool) -> Option<String> {
    None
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
    let out = std::process::Command::new("date").env("TZ", zone).args(["-d", &format!("@{unix}"), "+%z"]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let z = text.trim();
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let (h, m) = (z.get(1..3)?.parse::<i32>().ok()?, z.get(3..5)?.parse::<i32>().ok()?);
    Some(sign * (h * 3600 + m * 60))
}

/// The day weeks start on: Monday, as ISO 8601 has it, until the system is asked.
pub fn first_weekday() -> u32 {
    1
}

pub fn system_dark() -> bool {
    false
}

pub fn screen_locked() -> bool {
    false
}

/// From LC_ALL or LANG, for example "en_US.UTF-8".
pub fn fahrenheit() -> bool {
    ["LC_ALL", "LC_MEASUREMENT", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .is_some_and(|v| crate::platform::fahrenheit_region(&v))
}

/// The program a process runs.
pub fn program_path(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

pub fn open_for_editing(path: &Path) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
