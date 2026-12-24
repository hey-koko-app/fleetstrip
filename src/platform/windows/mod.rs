//! What Windows has: HID devices by hid.dll, fonts by the registry's list of
//! them, and the language, region and colours the user set.

pub mod floating;
mod alerts;
mod apps;
mod dialogs;
mod fonts;
mod gallery;
mod hid;
pub mod install;
mod media;
pub mod quit;
pub mod settings_window;
mod shortcuts;
pub mod sqlite;

pub use alerts::{ask_to_notify, notify, play_sound};
pub use apps::{bring_forward, open_address};
pub use dialogs::{ask_text, choose_media, confirm, tell};
pub use floating::FloatingWindow;
pub use fonts::{fallback_faces, font_family, font_set};
pub use gallery::GalleryWindow;
pub use hid::HidDevice;
pub use media::{Animation, Video, decode_image};
pub use settings_window::SettingsWindow;
pub use shortcuts::DesktopShortcuts;

use crate::platform::LoginItem;
use std::ffi::{CStr, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, FILETIME, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, SYSTEMTIME};
use windows_sys::Win32::Globalization::{
    GetLocaleInfoEx, GetUserPreferredUILanguages, LCMAP_SIMPLIFIED_CHINESE, LCMAP_TRADITIONAL_CHINESE, LCMapStringEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_SISO3166CTRYNAME, MUI_LANGUAGE_NAME,
};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows_sys::Win32::System::RemoteDesktop::{WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx};

/// `s` as Windows takes text: UTF-16 with a 0 at its end.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Text from Windows, up to its first 0.
pub fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|&c| c == 0).next().unwrap_or_default())
}

/// The texts of a list Windows gives: each ends with a 0, and the list with an empty one.
pub fn texts(wide: &[u16]) -> Vec<String> {
    wide.split(|&c| c == 0).take_while(|t| !t.is_empty()).map(String::from_utf16_lossy).collect()
}

/// Writes to the terminal this was started from, if there is one: a program
/// made for the desktop has none by itself. What goes to a file or another
/// program still goes there.
pub fn use_terminal() {
    const OUTPUTS: [STD_HANDLE; 2] = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    // SAFETY: only sets where this program writes to, back to what it was given.
    unsafe {
        let given = OUTPUTS.map(|o| GetStdHandle(o));
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            for (output, handle) in OUTPUTS.into_iter().zip(given) {
                if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                    SetStdHandle(output, handle);
                }
            }
        }
    }
}

/// A handle closed when it goes.
pub struct Handle(pub HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle of our own, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A library that comes with Windows or with a driver, loaded from the system's own folder. It stays loaded.
pub fn library(name: &str) -> Option<*mut c_void> {
    // SAFETY: a valid name.
    let library = unsafe { LoadLibraryExW(wide(name).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    (!library.is_null()).then_some(library)
}

/// The address of the library's function `name`, null if it has none.
pub fn address(library: *mut c_void, name: &CStr) -> *mut c_void {
    // SAFETY: a library loaded, and a valid name.
    unsafe { GetProcAddress(library, name.as_ptr().cast()) }.map_or(null_mut(), |f| f as *mut c_void)
}

/// The library's function `name`, as the type `F`, which has to be its own.
unsafe fn function<F: Copy>(library: *mut c_void, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    let f = address(library, name);
    // SAFETY: a function, taken as a pointer of the same size.
    (!f.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, F>(&f) })
}

/// A number in the registry.
pub fn registry_number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY: valid names, and room for the number.
    let e = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut value).cast(), &mut size) };
    (e == 0).then_some(value)
}

/// A text in the registry.
pub fn registry_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut value = [0u16; 512];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: valid names, and as much room as said.
    let e = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), value.as_mut_ptr().cast(), &mut size) };
    (e == 0).then(|| text(&value).trim().to_string()).filter(|v| !v.is_empty())
}

/// `text` with its Chinese characters simplified or traditional, one by one.
pub fn chinese_as(text: &str, traditional: bool) -> Option<String> {
    let source: Vec<u16> = text.encode_utf16().collect();
    if source.is_empty() {
        return Some(String::new());
    }
    let (locale, how) = if traditional { ("zh-TW", LCMAP_TRADITIONAL_CHINESE) } else { ("zh-CN", LCMAP_SIMPLIFIED_CHINESE) };
    let mut out = vec![0u16; source.len() * 2];
    // SAFETY: both texts are as long as said.
    let n = unsafe { LCMapStringEx(wide(locale).as_ptr(), how, source.as_ptr(), source.len() as i32, out.as_mut_ptr(), out.len() as i32, null(), null(), 0) };
    (n > 0).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

/// The user's display languages in order of preference, such as ["zh-Hans-CN", "en-US"].
pub fn preferred_languages() -> Vec<String> {
    let mut list = [0u16; 512];
    let (mut count, mut size) = (0, list.len() as u32);
    // SAFETY: as much room as said.
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, list.as_mut_ptr(), &mut size) };
    if ok == 0 { Vec::new() } else { texts(&list) }
}

/// What the user's region says about `what`.
fn region(what: u32) -> Option<String> {
    let mut out = [0u16; 32];
    // SAFETY: as much room as said; no name stands for the user's own region.
    let n = unsafe { GetLocaleInfoEx(null(), what, out.as_mut_ptr(), out.len() as i32) };
    (n > 0).then(|| text(&out))
}

/// The day weeks start on as the user's region has it: 0 for Sunday, 1 for Monday.
pub fn first_weekday() -> u32 {
    // Windows counts from Monday.
    region(LOCALE_IFIRSTDAYOFWEEK).and_then(|d| d.parse::<u32>().ok()).map_or(1, |d| (d + 1) % 7)
}

pub fn fahrenheit() -> bool {
    region(LOCALE_SISO3166CTRYNAME).is_some_and(|r| super::fahrenheit_region(&format!("en-{r}")))
}

/// Where the programs are listed that start as the user logs in, and which of them were turned off in Task Manager.
const START: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const START_ALLOWED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Whether FleetStrip starts as the user logs in.
pub fn login_item() -> LoginItem {
    if starts(START, START_ALLOWED) { LoginItem::On } else { LoginItem::Off }
}

/// Has it start then, from where it is now, or no more.
pub fn set_login_item(on: bool) -> Result<LoginItem, String> {
    set_start(START, START_ALLOWED, &std::env::current_exe().map_err(|e| e.to_string())?, on)?;
    Ok(login_item())
}

const START_NAME: &str = "FleetStrip";

fn starts(list: &str, allowed: &str) -> bool {
    let mut state = [0u8; 12];
    let mut size = state.len() as u32;
    // SAFETY: valid names, and as much room as said.
    let e = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(allowed).as_ptr(), wide(START_NAME).as_ptr(), RRF_RT_REG_BINARY, null_mut(), state.as_mut_ptr().cast(), &mut size) };
    // An odd first byte is off; without any, nobody turned it off.
    registry_text(HKEY_CURRENT_USER, list, START_NAME).is_some() && (e != 0 || state[0] % 2 == 0)
}

fn set_start(list: &str, allowed: &str, program: &Path, on: bool) -> Result<(), String> {
    let (list, allowed, name) = (wide(list), wide(allowed), wide(START_NAME));
    // SAFETY: valid names, and a text as long as said.
    let e = unsafe {
        if on {
            let command = wide(format!("\"{}\"", program.display()));
            // Turned off in Task Manager before, it is on again.
            RegDeleteKeyValueW(HKEY_CURRENT_USER, allowed.as_ptr(), name.as_ptr());
            RegSetKeyValueW(HKEY_CURRENT_USER, list.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), (command.len() * 2) as u32)
        } else {
            match RegDeleteKeyValueW(HKEY_CURRENT_USER, list.as_ptr(), name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => 0,
                e => e,
            }
        }
    };
    if e == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(e as i32).to_string()) }
}

const COLORS: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Whether apps are to be dark, as set in Settings > Personalization > Colors.
pub fn system_dark() -> bool {
    registry_number(HKEY_CURRENT_USER, COLORS, "AppsUseLightTheme") == Some(0)
}

/// Whether the taskbar is dark, which has a setting of its own.
pub fn taskbar_dark() -> bool {
    registry_number(HKEY_CURRENT_USER, COLORS, "SystemUsesLightTheme") != Some(1)
}

/// Whether the screen of the session this runs in is locked.
pub fn screen_locked() -> bool {
    /// WTS_SESSIONSTATE_LOCK; Windows 7 had it the other way round.
    const LOCKED: i32 = 0;
    let (mut info, mut size) = (null_mut(), 0);
    // SAFETY: what comes back is as said by its size, and freed after it is read.
    unsafe {
        if WTSQuerySessionInformationW(null_mut(), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut info, &mut size) == 0 || info.is_null() {
            return false;
        }
        let locked = size as usize >= size_of::<WTSINFOEXW>() && {
            let info = info.cast::<WTSINFOEXW>().read_unaligned();
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == LOCKED
        };
        WTSFreeMemory(info.cast());
        locked
    }
}

/// 100 ns steps from 1601, which Windows counts time in, to 1970.
const BEFORE_1970: i64 = 116_444_736_000_000_000;

fn system_time(unix: i64) -> Option<SYSTEMTIME> {
    let steps = unix.checked_mul(10_000_000)?.checked_add(BEFORE_1970).filter(|s| *s >= 0)?;
    let file = FILETIME { dwLowDateTime: steps as u32, dwHighDateTime: (steps >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: plain values in and out.
    (unsafe { FileTimeToSystemTime(&file, &mut time) } != 0).then_some(time)
}

/// How many seconds this machine's clock is ahead of UTC at `unix`.
pub fn local_offset(unix: i64) -> i32 {
    let ahead = || {
        let utc = system_time(unix)?;
        let (mut local, mut file) = (SYSTEMTIME::default(), FILETIME::default());
        // SAFETY: plain values in and out; no time zone stands for the machine's own.
        let ok = unsafe { SystemTimeToTzSpecificLocalTimeEx(null(), &utc, &mut local) != 0 && SystemTimeToFileTime(&local, &mut file) != 0 };
        let steps = (file.dwHighDateTime as i64) << 32 | file.dwLowDateTime as i64;
        ok.then(|| ((steps - BEFORE_1970) / 10_000_000 - unix) as i32)
    };
    ahead().unwrap_or(0)
}

type Calendar = *mut c_void;

/// What is used of the ICU library in Windows, as ucal.h has it.
struct Icu {
    open: unsafe extern "C" fn(*const u16, i32, *const u8, i32, *mut i32) -> Calendar,
    close: unsafe extern "C" fn(Calendar),
    set: unsafe extern "C" fn(Calendar, f64, *mut i32),
    get: unsafe extern "C" fn(Calendar, i32, *mut i32) -> i32,
    zone: unsafe extern "C" fn(Calendar, *mut u16, i32, *mut i32) -> i32,
    own: unsafe extern "C" fn(*mut u16, i32, *mut i32) -> i32,
}

fn icu() -> Option<&'static Icu> {
    static ICU: std::sync::OnceLock<Option<Icu>> = std::sync::OnceLock::new();
    let found = ICU.get_or_init(|| {
        let lib = library("icu.dll")?;
        // SAFETY: the types are the functions' own.
        unsafe {
            Some(Icu {
                open: function(lib, c"ucal_open")?,
                close: function(lib, c"ucal_close")?,
                set: function(lib, c"ucal_setMillis")?,
                get: function(lib, c"ucal_get")?,
                zone: function(lib, c"ucal_getTimeZoneID")?,
                own: function(lib, c"ucal_getDefaultTimeZone")?,
            })
        }
    });
    found.as_ref()
}

/// The machine's own time zone, such as America/Chicago.
pub fn time_zone() -> Option<String> {
    let (mut name, mut status) = ([0u16; 128], 0);
    // SAFETY: as much room as said. Above 0, a status is an error.
    unsafe { (icu()?.own)(name.as_mut_ptr(), name.len() as i32, &mut status) };
    Some(text(&name)).filter(|n| status <= 0 && n.contains('/'))
}

/// How many seconds clocks in the time zone called `zone` (Asia/Tokyo, UTC)
/// are ahead of UTC at `unix`, by the ICU library in Windows. None for a name it does not know.
pub fn utc_offset(zone: &str, unix: i64) -> Option<i32> {
    /// UCAL_ZONE_OFFSET and UCAL_DST_OFFSET.
    const FIELDS: [i32; 2] = [15, 16];
    /// What ICU makes of a name it does not know.
    const UNKNOWN: &str = "Etc/Unknown";
    let icu = icu()?;
    let name: Vec<u16> = zone.encode_utf16().collect();
    let mut status = 0;
    // SAFETY: a valid name of the length said; the calendar is closed on every way out. Above 0, a status is an error.
    unsafe {
        let calendar = (icu.open)(name.as_ptr(), name.len() as i32, c"en".as_ptr().cast(), 0, &mut status);
        if status > 0 || calendar.is_null() {
            return None;
        }
        let mut known = [0u16; 128];
        (icu.zone)(calendar, known.as_mut_ptr(), known.len() as i32, &mut status);
        (icu.set)(calendar, unix as f64 * 1000.0, &mut status);
        let ms = FIELDS.map(|f| (icu.get)(calendar, f, &mut status));
        (icu.close)(calendar);
        (status <= 0 && text(&known) != UNKNOWN).then_some((ms[0] + ms[1]) / 1000)
    }
}

fn process(pid: i32) -> Option<Handle> {
    // SAFETY: a handle that only lets the process be asked about.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
    (!handle.is_null()).then_some(Handle(handle))
}

/// Whether the process is there and has not ended.
pub fn process_runs(pid: i32) -> bool {
    let mut code = 0;
    // SAFETY: an open process.
    process(pid).is_some_and(|p| unsafe { GetExitCodeProcess(p.0, &mut code) } != 0 && code == STILL_ACTIVE as u32)
}

/// The program a process runs.
pub fn program_path(pid: i32) -> Option<PathBuf> {
    let process = process(pid)?;
    let mut path = [0u16; 1024];
    let mut size = path.len() as u32;
    // SAFETY: an open process, and as much room as said.
    let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut size) };
    (ok != 0).then(|| std::ffi::OsString::from_wide(&path[..size as usize]).into())
}

pub fn open_for_editing(path: &Path) {
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_texts_ends_at_an_empty_one() {
        assert_eq!(texts(&wide("zh-Hans-CN\0en-US\0")), ["zh-Hans-CN", "en-US"]);
        assert_eq!((texts(&[0, 0]), text(&[65, 66, 0, 67])), (Vec::new(), "AB".to_string()));
    }

    #[test]
    fn chinese_is_written_either_way() {
        assert_eq!(chinese_as("東京 台灣", false).as_deref(), Some("东京 台湾"));
        assert_eq!(chinese_as("东京", true).as_deref(), Some("東京"));
        assert_eq!(chinese_as("", true).as_deref(), Some(""));
    }

    #[test]
    fn time_zones_go_by_their_names() {
        assert_eq!(utc_offset("UTC", 0), Some(0));
        assert_eq!(utc_offset("Asia/Atlantis", 0), None);
        // This machine's own zone, with or without daylight saving time.
        let own = time_zone().unwrap();
        for unix in [1_767_225_600, 1_782_864_000] {
            assert_eq!(utc_offset(&own, unix), Some(local_offset(unix)));
        }
    }

    #[test]
    fn it_starts_at_login_once_told_to() {
        use windows_sys::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};
        // Not in the lists the system has, but in some of the test's own.
        let own = format!(r"Software\FleetStrip test {}", std::process::id());
        let (list, allowed) = (format!(r"{own}\Run"), format!(r"{own}\Allowed"));
        assert!(!starts(&list, &allowed));
        set_start(&list, &allowed, Path::new(r"C:\some where\it.exe"), false).unwrap();
        set_start(&list, &allowed, Path::new(r"C:\some where\it.exe"), true).unwrap();
        assert!(starts(&list, &allowed));
        let command = registry_text(HKEY_CURRENT_USER, &list, START_NAME).unwrap();
        assert_eq!(command, "\"C:\\some where\\it.exe\"");
        // Turned off in Task Manager.
        let off = [3u8; 12];
        // SAFETY: valid names, and bytes as many as said.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(&allowed).as_ptr(), wide(START_NAME).as_ptr(), REG_BINARY, off.as_ptr().cast(), 12) };
        let was_off = !starts(&list, &allowed);
        set_start(&list, &allowed, Path::new(r"C:\some where\it.exe"), true).unwrap();
        let on_again = starts(&list, &allowed);
        set_start(&list, &allowed, Path::new(r"C:\some where\it.exe"), false).unwrap();
        let gone = !starts(&list, &allowed);
        // SAFETY: a valid name.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&own).as_ptr()) };
        assert!(was_off && on_again && gone);
    }

    #[test]
    fn this_process_runs_its_program() {
        let me = std::process::id() as i32;
        assert!(process_runs(me));
        assert_eq!(program_path(me).unwrap().file_name(), std::env::current_exe().unwrap().file_name());
    }
}
