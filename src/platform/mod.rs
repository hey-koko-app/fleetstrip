//! What differs between operating systems: fonts, the user's language and
//! appearance, keeping the app awake, the login item, opening a file, the
//! floating window, the gallery of widgets, the settings window, HID devices.
//! Readings of the machine live in `metrics`.

use std::path::PathBuf;

/// One face in a font file, with the weight to select on a variable font.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceSource {
    pub path: PathBuf,
    pub index: u32,
    pub weight: Option<f32>,
}

/// Faces of a font for the three weights the screens use: medium, semibold, bold.
pub type Faces = [Option<FaceSource>; 3];

/// The fonts chosen: one for letters and digits, and one for each language
/// written in Chinese characters, in the order a character is looked for in them.
#[derive(Clone, Default)]
pub struct FontSet {
    pub latin: Faces,
    pub languages: Vec<Faces>,
}

/// Maps a font file once and keeps it for the life of the process. A CJK
/// collection is tens of megabytes, so it is never read into memory whole:
/// only the pages actually used are loaded.
pub fn map_file(path: &std::path::Path) -> Option<&'static [u8]> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static FILES: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();
    let mut files = FILES.get_or_init(Default::default).lock().ok()?;
    if let Some(d) = files.get(path) {
        return Some(d);
    }
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: system font files are not modified while we run.
    let mmap = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    let data: &'static [u8] = &Box::leak(Box::new(mmap))[..];
    files.insert(path.to_path_buf(), data);
    Some(data)
}

/// Index of the face called `postscript_name` inside a font collection.
pub fn collection_index(path: &std::path::Path, postscript_name: &str) -> Option<u32> {
    collection_index_where(path, |name| name == postscript_name)
}

/// Index of the first face inside a font collection whose PostScript name is as `wanted` says.
pub fn collection_index_where(path: &std::path::Path, wanted: impl Fn(&str) -> bool) -> Option<u32> {
    use rustybuzz::ttf_parser::{Face, PlatformId, fonts_in_collection, name_id};
    let data = map_file(path)?;
    (0..fonts_in_collection(data).unwrap_or(1)).find(|&i| {
        Face::parse(data, i).ok().is_some_and(|f| {
            f.names().into_iter().any(|n| {
                // Some fonts, such as Apple SD Gothic Neo, have it only in the Mac's own encoding, where a PostScript name is ASCII.
                let name = n.to_string().or_else(|| (n.platform_id == PlatformId::Macintosh).then(|| n.name.iter().map(|&b| b as char).collect()));
                n.name_id == name_id::POST_SCRIPT_NAME && name.is_some_and(|name| wanted(&name))
            })
        })
    })
}

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::floating::FloatingWindow;
#[cfg(target_os = "macos")]
pub use macos::gallery::GalleryWindow;
#[cfg(target_os = "macos")]
pub use macos::hid::HidDevice;
#[cfg(target_os = "macos")]
pub use macos::settings_window::SettingsWindow;
#[cfg(target_os = "macos")]
pub use macos::shortcuts::DesktopShortcuts;
#[cfg(target_os = "macos")]
pub use macos::video::{Animation, Video};
#[cfg(target_os = "macos")]
pub use macos::{
    ask_text, ask_to_notify, bold_menu_text, bring_forward, chinese_as, confirm, choose_media, decode_image, edit_keys, fahrenheit, fallback_faces, first_weekday, font_family, font_set, keep_awake, login_item, notify, open_address,
    open_for_editing, play_sound, preferred_languages, program_path, screen_locked, set_login_item, system_dark, utc_offset,
};

/// Whether there is a desktop to show windows on, as there always is but on Linux.
#[cfg(not(target_os = "linux"))]
pub fn has_desktop() -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
mod animated;
#[cfg(not(target_os = "macos"))]
pub use animated::Animation;
#[cfg(not(target_os = "macos"))]
mod previews;
#[cfg(not(target_os = "macos"))]
mod other;
#[cfg(not(target_os = "macos"))]
pub use other::{
    edit_keys, keep_awake,
};

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub use linux::{
    DesktopShortcuts, FloatingWindow, GalleryWindow, HidDevice, SettingsWindow, Video, ask_text, ask_to_notify, bring_forward, chinese_as, choose_media, confirm, decode_image, fahrenheit, fallback_faces, first_weekday, font_family, font_set, has_desktop, login_item,
    notify, open_address, open_for_editing, play_sound, preferred_languages, program_path, screen_locked, set_login_item, system_dark, taskbar_dark, utc_offset,
};

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows::{
    DesktopShortcuts, FloatingWindow, GalleryWindow, HidDevice, SettingsWindow, Video, ask_text, ask_to_notify, bring_forward, chinese_as, choose_media, confirm, decode_image, fahrenheit, fallback_faces, first_weekday, font_family, font_set, local_offset, login_item,
    notify, open_address, open_for_editing, play_sound, preferred_languages, process_runs, program_path, screen_locked, set_login_item, system_dark, taskbar_dark, utc_offset,
};

/// The library's function `name`, as the type `F`, which has to be its own.
///
/// # Safety
///
/// `library` is one loaded, and its function `name` is declared as `F` says.
#[cfg(not(target_os = "macos"))]
pub unsafe fn function<F: Copy>(library: *mut std::ffi::c_void, name: &std::ffi::CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*mut std::ffi::c_void>()) };
    // SAFETY: a library loaded; what is found is a function, taken as a pointer of the same size.
    unsafe {
        #[cfg(unix)]
        let f = libc::dlsym(library, name.as_ptr());
        #[cfg(windows)]
        let f = windows::address(library, name);
        (!f.is_null()).then(|| std::mem::transmute_copy::<*mut std::ffi::c_void, F>(&f))
    }
}

/// A program to run in the background. Windows would open a console window for it.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
}

/// Whether a locale such as "en_US" or "en-US" is of a region that measures in Fahrenheit.
pub fn fahrenheit_region(locale: &str) -> bool {
    let region = locale.split(['_', '-', '.', '@']).nth(1).unwrap_or("");
    ["US", "LR", "MM", "BS", "BZ", "KY", "PW", "FM", "MH"].contains(&region)
}

/// Whether the app starts by itself after the user logs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginItem {
    On,
    Off,
    /// Registered, but the user still has to allow it in System Settings.
    NeedsApproval,
    /// Not possible here, for example when not running from an app bundle.
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_that_use_fahrenheit() {
        assert!(fahrenheit_region("en_US"));
        assert!(fahrenheit_region("es-US"));
        assert!(!fahrenheit_region("zh_CN"));
        assert!(!fahrenheit_region("en_GB.UTF-8"));
        assert!(!fahrenheit_region(""));
    }
}
