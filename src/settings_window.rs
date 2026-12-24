//! The settings window: the choices it offers and what it tells the app. The
//! window itself is in `platform`; what it does not offer, such as the list of
//! machines, is in the settings file, which it opens.

use crate::config::{Appearance, Language, Orientation, ReplySettings, WindowKind};

/// Whether this platform has the window yet. Without it, Settings… opens the settings file.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", windows));

/// What the user changed or asked for in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Language(Language),
    Appearance(Appearance),
    /// The font for one of the scripts, by its family name; None to ask for one not listed.
    Font(Script, Option<String>),
    StartAtLogin(bool),
    /// Opens the settings file.
    OpenFile,
    /// The panel's brightness in percent, sent all along while the slider is dragged.
    Brightness(u32),
    /// The panel to use, by its ID.
    Panel(String),
    Orientation(Orientation),
    Rotate(bool),
    Calibrate,
    Window(WindowKind),
    WindowSize(u32),
    /// How opaque the floating window is, in percent.
    WindowOpacity(u32),
    /// Minutes each desktop shows before the next one's turn; 0 for never.
    Rotation(u32),
    /// Whether the desktop at this place takes its turn.
    Rotating(usize, bool),
    /// A new name for the desktop at this place, as typed.
    RenameDesktop(usize, String),
    /// Moves the desktop at this place one place up (-1) or down (1).
    MoveDesktop(usize, i32),
    /// Deletes the desktop at this place, once the user says so.
    DeleteDesktop(usize),
    Claude(ReplySettings),
    Codex(ReplySettings),
    /// Nothing changed: the window came to the front, or no longer is there.
    Front(bool),
}

/// What a font is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Chinese,
    /// Letters and digits.
    Latin,
}

/// The Chinese fonts offered: their family names, and what they are called in Chinese.
#[cfg(not(windows))]
pub const CHINESE_FONTS: [(&str, &str); 8] = [
    ("Yuanti SC", "圆体"),
    ("PingFang SC", "苹方"),
    ("Hiragino Sans GB", "冬青黑体"),
    ("Lantinghei SC", "兰亭黑"),
    ("Songti SC", "宋体"),
    ("Kaiti SC", "楷体"),
    ("Hannotate SC", "手札体"),
    ("HanziPen SC", "翩翩体"),
];

#[cfg(windows)]
pub const CHINESE_FONTS: [(&str, &str); 6] =
    [("Microsoft YaHei", "微软雅黑"), ("DengXian", "等线"), ("SimHei", "黑体"), ("SimSun", "宋体"), ("KaiTi", "楷体"), ("FangSong", "仿宋")];

/// The fonts offered for letters and digits.
#[cfg(windows)]
pub const LATIN_FONTS: [&str; 6] = ["Segoe UI Variable", "Segoe UI", "Bahnschrift", "Georgia", "Cascadia Mono", "Consolas"];
#[cfg(not(windows))]
pub const LATIN_FONTS: [&str; 5] = ["SF Pro Rounded", "New York", "Avenir Next", "Helvetica Neue", "SF Mono"];

/// The brightness slider's steps, in percent.
pub const BRIGHTNESS_STEP: u32 = 5;

/// The step nearest to `value`, within `range`.
pub fn snap(value: f64, (min, max): (u32, u32), step: u32) -> u32 {
    let stepped = (value / step as f64).round() * step as f64;
    (stepped.max(0.0) as u32).clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::snap;

    #[test]
    fn values_snap_to_steps_within_the_range() {
        assert_eq!(snap(62.4, (10, 100), 5), 60);
        assert_eq!(snap(62.6, (10, 100), 5), 65);
        assert_eq!(snap(3.0, (10, 100), 5), 10);
        assert_eq!(snap(100.0, (10, 100), 5), 100);
    }
}
