//! The settings window: the choices it offers and what it tells the app. The
//! window itself is in `platform`; what it does not offer, such as the list of
//! machines, is in the settings file, which it opens.

use crate::config::{Appearance, Language, Orientation, ReplySettings, WindowKind};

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
#[cfg(target_os = "macos")]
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

#[cfg(target_os = "linux")]
pub const CHINESE_FONTS: [(&str, &str); 7] = [
    ("Noto Sans CJK SC", "思源黑体"),
    ("Noto Serif CJK SC", "思源宋体"),
    ("LXGW WenKai", "霞鹜文楷"),
    ("WenQuanYi Micro Hei", "文泉驿微米黑"),
    ("WenQuanYi Zen Hei", "文泉驿正黑"),
    ("AR PL UKai CN", "文鼎楷体"),
    ("AR PL UMing CN", "文鼎明体"),
];

/// The fonts offered for letters and digits.
#[cfg(target_os = "linux")]
pub const LATIN_FONTS: [&str; 9] = ["Ubuntu Sans", "Ubuntu", "Cantarell", "Inter", "Noto Sans", "Noto Serif", "DejaVu Sans", "Liberation Sans", "JetBrains Mono"];
#[cfg(windows)]
pub const LATIN_FONTS: [&str; 6] = ["Segoe UI Variable", "Segoe UI", "Bahnschrift", "Georgia", "Cascadia Mono", "Consolas"];
#[cfg(target_os = "macos")]
pub const LATIN_FONTS: [&str; 5] = ["SF Pro Rounded", "New York", "Avenir Next", "Helvetica Neue", "SF Mono"];

/// The brightness slider's steps, in percent.
pub const BRIGHTNESS_STEP: u32 = 5;

/// The step nearest to `value`, within `range`.
pub fn snap(value: f64, (min, max): (u32, u32), step: u32) -> u32 {
    let stepped = (value / step as f64).round() * step as f64;
    (stepped.max(0.0) as u32).clamp(min, max)
}

/// What the choices are where the system's own lists show no line as one that cannot be chosen.
#[cfg(not(target_os = "macos"))]
pub use listed::*;

#[cfg(not(target_os = "macos"))]
mod listed {
    use super::{CHINESE_FONTS, LATIN_FONTS, Script};
    use crate::config::RotationSettings;
    use crate::engine::{self, Status};
    use crate::i18n::Strings;
    use crate::platform;

    /// The fonts to choose from for a script: those offered that are installed,
    /// `used` if it is another, and one to ask for others.
    pub fn font_items(t: &Strings, script: Script, used: &str) -> Vec<(Option<String>, String)> {
        let offered: Vec<(&str, &str)> = match script {
            Script::Chinese => CHINESE_FONTS.map(|(family, chinese)| (family, (t.named)(family, chinese))).to_vec(),
            Script::Latin => LATIN_FONTS.map(|family| (family, family)).to_vec(),
        };
        let known = offered.iter().any(|(family, _)| *family == used);
        let installed = offered.into_iter().filter(|(family, _)| platform::font_family(family).is_some());
        let mut items: Vec<_> = installed.map(|(family, title)| (Some(family.to_string()), title.to_string())).collect();
        if !known {
            items.push((Some(used.to_string()), used.to_string()));
        }
        items.push((None, t.font_other.to_string()));
        items
    }

    /// The panels plugged in, or a line that says there is none.
    pub fn panel_items(t: &Strings, panels: &[(String, String)]) -> Vec<(String, String)> {
        if panels.is_empty() { vec![(String::new(), t.panel_none.to_string())] } else { panels.to_vec() }
    }

    /// How often desktops take turns: the choices, and `now` if the settings file has another.
    pub fn rotation_items(t: &Strings, now: u32) -> Vec<(u32, String)> {
        let mut minutes = RotationSettings::CHOICES.to_vec();
        if !minutes.contains(&now) {
            minutes.push(now);
            minutes.sort_unstable();
        }
        minutes.into_iter().map(|m| (m, (t.rotation_every)(m))).collect()
    }

    /// All there is to say about the panel, a line each.
    pub fn panel_text(s: &Status) -> Vec<String> {
        engine::panel_info(s.lang.strings(), &s.panel, s.panel_identity.as_ref())
    }
}

/// What a window in a test shows: two panels, and three desktops, one of them the user's own.
#[cfg(all(test, not(target_os = "macos")))]
pub fn status() -> crate::engine::Status {
    use crate::config::WindowSettings;
    use crate::engine::{PanelState, Status};
    use crate::i18n::Lang;
    use crate::layout::Board;
    use crate::panel::models::{Identity, Wire};
    Status {
        panel: PanelState::Connected,
        panel_identity: Identity::of(Wire::Hid, 128, 1, Some("4250315A".into()), None),
        panels: vec![("0416:5302".into(), "Trofeo Vision 1280 × 480".into()), ("0416:5408".into(), "Trofeo Vision 11.3\"".into())],
        panel_id: Some("0416:5302".into()),
        board: Board::Strip,
        strip: Board::Strip,
        boards: Vec::new(),
        fleet: None,
        orientation: Orientation::Horizontal,
        rotate_180: false,
        brightness: 90,
        language: Language::ZhHans,
        appearance: Appearance::Dark,
        font: Default::default(),
        lang: Lang::ZhHans,
        window: WindowSettings { show: WindowKind::Strip, ..Default::default() },
        window_resize: 0,
        desktops: ["Fleet", "Local", "桌面 3"].map(String::from).to_vec(),
        desktop: 0,
        showing: 0,
        units: Vec::new(),
        claude: Default::default(),
        rotation: 0,
        rotating: vec![true, false, true],
        builtin: vec![true, true, false],
        codex: Default::default(),
    }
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
