//! What Linux has: fonts by fontconfig, HID devices by hidraw, the language
//! and region by the environment, the appearance by the desktop's portal; and
//! where there is a desktop, the menu and the windows, by GTK.

mod alerts;
mod apps;
mod chinese;
mod dialogs;
mod floating;
mod fonts;
mod gallery;
pub mod gtk;
mod heif;
mod hid;
mod media;
pub mod session;
mod settings_window;
pub mod shell;

pub use alerts::{notify, play_sound};
pub use apps::bring_forward;
pub use dialogs::{ask_text, choose_media, confirm};
pub use floating::FloatingWindow;
pub use fonts::{fallback_faces, font_family, font_set};
pub use gallery::GalleryWindow;
pub use hid::HidDevice;
pub use media::{Video, decode_image, open_gif};
pub use settings_window::SettingsWindow;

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

/// Whether there is a desktop to show windows on, and FleetStrip was started for that.
pub fn has_desktop() -> bool {
    gtk::is_started()
}

/// Whether the bar the icon goes in is dark: GNOME's always is, others follow the desktop.
pub fn taskbar_dark() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    ["GNOME", "Unity"].iter().any(|d| desktop.split(':').any(|n| n.eq_ignore_ascii_case(d))) || system_dark()
}

/// Whether a file of the user's own has the desktop start FleetStrip.
pub fn login_item() -> LoginItem {
    match session::login_file() {
        Some(file) if std::fs::read_to_string(&file).is_ok_and(|entry| session::starts_at_login(&entry)) => LoginItem::On,
        Some(_) => LoginItem::Off,
        None => LoginItem::Unavailable,
    }
}

/// Has the desktop start it then, from where it is now, or no more.
pub fn set_login_item(on: bool) -> Result<LoginItem, String> {
    let file = session::login_file().ok_or("there is no home folder")?;
    let done = if on {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, session::login_entry(&program)))
    } else {
        std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    done.map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(login_item())
}

/// Opens an address, a file or a folder with the program the desktop has for it.
pub fn open_address(address: &str) {
    let address = address.to_string();
    std::thread::spawn(move || Command::new("xdg-open").arg(address).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status());
}

pub fn open_for_editing(path: &Path) {
    open_address(&path.display().to_string());
}

/// Notifications need no asking first: the desktop has a setting for each program.
pub fn ask_to_notify() {}

/// No keyboard shortcuts of its own, which a program on Wayland cannot have:
/// desktops run `fleetstrip desktop next` for the keys one gives them.
pub struct DesktopShortcuts;

impl DesktopShortcuts {
    pub fn new(_on_press: impl Fn(i32) + 'static) -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GTK is for one thread, and so all with windows is in this one test. It
    /// goes without where there is no desktop to show them on.
    #[test]
    fn menus_and_windows_work_on_a_desktop() {
        if session::desktop().is_none() || gtk::start().is_err() {
            return;
        }
        shell::check();
        floating::check();
        gallery::check();
        settings_window::check();
        apps::check();
    }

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
