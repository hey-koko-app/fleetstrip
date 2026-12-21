//! The menu bar app: an icon with a menu, the floating window, the settings
//! window, and the engine behind them; editing layouts and desktops in the
//! floating window.

use crate::config::{
    self, Appearance, FontSettings, ReplySettings, Language, Orientation, RotationSettings, TemperatureUnit, WindowKind, WindowSettings,
};
use crate::desktop::{self, Desktop};
use crate::editor::{Editor, Target};
use crate::engine::{Engine, Frame, Move, PanelState, Replies, Status};
use crate::feeds::stocks;
use crate::floating::Pointer;
use crate::i18n::{Lang, Strings};
use crate::layout::{Board, Fit, Kind, Preset, Speed, Widget};
use crate::panel::trofeo::Identity;
use crate::settings_window::{self, CHINESE_FONTS, Change, LATIN_FONTS, Script};
use crate::{floating, icon, platform};
use platform::LoginItem;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
    /// A picture for the floating window.
    Frame(Frame),
    /// The floating window was moved or clicked.
    Window(floating::Event),
    /// Something was chosen in the settings window.
    Setting(Change),
    /// Claude Code sessions or Codex threads replied, and a notification or sound is wanted.
    Replied(Replies),
}

fn tray_icon(ok: bool) -> Option<Icon> {
    let (rgba, w, h) = icon::tray(ok);
    Icon::from_rgba(rgba, w, h).ok()
}

struct Items {
    panel_line: MenuItem,
    fleet_line: MenuItem,
    calibrate: MenuItem,
    orientation: Submenu,
    orientations: Vec<(Orientation, CheckMenuItem)>,
    rotate: CheckMenuItem,
    /// The panel's brightness: on macOS a slider (put in by `add_slider`),
    /// elsewhere a submenu of steps.
    brightness_menu: Submenu,
    brightness_steps: Vec<(u32, CheckMenuItem)>,
    brightness_now: u32,
    #[cfg(target_os = "macos")]
    slider: Option<platform::MenuSlider>,
    /// What the menu shows now, so that only what changes is touched.
    shown: Option<Status>,
    window: Submenu,
    window_kinds: Vec<(WindowKind, CheckMenuItem)>,
    window_sizes: Vec<(u32, CheckMenuItem)>,
    desktop: Submenu,
    /// One item per desktop, made for these names and this line on a fallback shown.
    desktop_items: Vec<CheckMenuItem>,
    desktop_made: (Vec<String>, String),
    previous_desktop: MenuItem,
    next_desktop: MenuItem,
    new_desktop: MenuItem,
    /// Desktops taking turns: how often, then each desktop and whether it takes its turn.
    rotation: Submenu,
    rotation_times: Vec<(u32, CheckMenuItem)>,
    rotation_header: MenuItem,
    rotation_desktops: Vec<CheckMenuItem>,
    appearance: Submenu,
    appearances: Vec<(Appearance, CheckMenuItem)>,
    /// The fonts: the Chinese ones offered and one of the user's own, then the same for letters and digits.
    font: Submenu,
    font_chinese: MenuItem,
    chinese_fonts: Vec<(&'static str, CheckMenuItem)>,
    chinese_other: CheckMenuItem,
    font_latin: MenuItem,
    latin_fonts: Vec<(&'static str, CheckMenuItem)>,
    latin_other: CheckMenuItem,
    language: Submenu,
    languages: Vec<(Language, CheckMenuItem)>,
    settings: MenuItem,
    login: CheckMenuItem,
    edit_layout: MenuItem,
    claude: Submenu,
    claude_notify: CheckMenuItem,
    claude_sound: CheckMenuItem,
    codex: Submenu,
    codex_notify: CheckMenuItem,
    codex_sound: CheckMenuItem,
    about: MenuItem,
    quit: MenuItem,
}

impl Items {
    fn new(t: &Strings) -> Self {
        let login_state = platform::login_item();
        let mut languages = vec![(Language::Auto, CheckMenuItem::new(t.match_system, true, false, None))];
        for lang in Lang::ALL {
            languages.push((Language::of(lang), CheckMenuItem::new(lang.native_name(), true, false, None)));
        }
        Self {
            panel_line: MenuItem::new(t.panel_searching, false, None),
            fleet_line: MenuItem::new(t.machines_connecting, false, None),
            calibrate: MenuItem::new(t.show_calibration, true, None),
            orientation: Submenu::new(t.orientation, true),
            orientations: vec![
                (Orientation::Horizontal, CheckMenuItem::new(t.horizontal, true, false, None)),
                (Orientation::Vertical, CheckMenuItem::new(t.vertical, true, false, None)),
            ],
            rotate: CheckMenuItem::new(t.rotate, true, false, None),
            brightness_menu: Submenu::new(t.brightness_title, true),
            brightness_steps: BRIGHTNESS_STEPS.iter().map(|&n| (n, CheckMenuItem::new(format!("{n}%"), true, false, None))).collect(),
            brightness_now: 0,
            #[cfg(target_os = "macos")]
            slider: None,
            shown: None,
            window: Submenu::new(t.floating_window, true),
            window_kinds: vec![
                (WindowKind::Off, CheckMenuItem::new(t.window_off, true, false, None)),
                (WindowKind::Strip, CheckMenuItem::new(t.window_strip, true, false, None)),
                (WindowKind::Square, CheckMenuItem::new(t.window_square, true, false, None)),
            ],
            window_sizes: WindowSettings::SIZES
                .iter()
                .map(|&n| (n, CheckMenuItem::new(format!("{n}%"), true, false, None)))
                .collect(),
            desktop: Submenu::new(t.desktop, true),
            desktop_items: Vec::new(),
            desktop_made: (Vec::new(), String::new()),
            previous_desktop: MenuItem::new(t.previous_desktop, true, None),
            next_desktop: MenuItem::new(t.next_desktop, true, None),
            // A new desktop opens in the editor, which only the floating window has.
            new_desktop: MenuItem::new(t.new_desktop, floating::SUPPORTED, None),
            rotation: Submenu::new(t.rotation, true),
            rotation_times: RotationSettings::CHOICES.iter().map(|&m| (m, CheckMenuItem::new((t.rotation_every)(m), true, false, None))).collect(),
            rotation_header: MenuItem::new(t.rotation_desktops, false, None),
            rotation_desktops: Vec::new(),
            appearance: Submenu::new(t.appearance, true),
            appearances: vec![
                (Appearance::Auto, CheckMenuItem::new(t.match_system, true, false, None)),
                (Appearance::Light, CheckMenuItem::new(t.light, true, false, None)),
                (Appearance::Dark, CheckMenuItem::new(t.dark, true, false, None)),
            ],
            font: Submenu::new(t.font, true),
            font_chinese: MenuItem::new(t.font_chinese, false, None),
            // A font this Mac does not have is shown, but cannot be chosen.
            chinese_fonts: CHINESE_FONTS
                .iter()
                .map(|&(family, chinese)| (family, CheckMenuItem::new((t.named)(family, chinese), platform::font_family(family).is_some(), false, None)))
                .collect(),
            chinese_other: CheckMenuItem::new(t.font_other, true, false, None),
            font_latin: MenuItem::new(t.font_latin, false, None),
            latin_fonts: LATIN_FONTS
                .iter()
                .map(|&family| (family, CheckMenuItem::new(family, platform::font_family(family).is_some(), false, None)))
                .collect(),
            latin_other: CheckMenuItem::new(t.font_other, true, false, None),
            language: Submenu::new(t.language, true),
            languages,
            settings: MenuItem::new(t.settings, true, Some(Accelerator::new(Modifiers::META, Code::Comma))),
            login: CheckMenuItem::new(
                t.start_at_login,
                login_state != LoginItem::Unavailable,
                login_state == LoginItem::On,
                None,
            ),
            edit_layout: MenuItem::new(t.edit_layout, true, None),
            claude: Submenu::new(t.claude_code, true),
            claude_notify: CheckMenuItem::new(t.claude_notify, true, false, None),
            claude_sound: CheckMenuItem::new(t.claude_sound, true, false, None),
            codex: Submenu::new(t.codex, true),
            codex_notify: CheckMenuItem::new(t.codex_notify, true, false, None),
            codex_sound: CheckMenuItem::new(t.codex_sound, true, false, None),
            about: MenuItem::new(format!("FleetStrip {}", env!("CARGO_PKG_VERSION")), false, None),
            quit: MenuItem::new(t.quit, true, Some(Accelerator::new(Modifiers::META, Code::KeyQ))),
        }
    }

    fn menu(&self) -> Menu {
        let menu = Menu::new();
        for (_, item) in &self.orientations {
            let _ = self.orientation.append(item);
        }
        for (_, item) in &self.appearances {
            let _ = self.appearance.append(item);
        }
        let _ = self.font.append(&self.font_chinese);
        for (_, item) in &self.chinese_fonts {
            let _ = self.font.append(item);
        }
        let _ = self.font.append_items(&[&self.chinese_other, &PredefinedMenuItem::separator(), &self.font_latin]);
        for (_, item) in &self.latin_fonts {
            let _ = self.font.append(item);
        }
        let _ = self.font.append(&self.latin_other);
        let _ = self.language.append(&self.languages[0].1);
        let _ = self.language.append(&PredefinedMenuItem::separator());
        for (_, item) in &self.languages[1..] {
            let _ = self.language.append(item);
        }
        for (_, item) in &self.window_kinds {
            let _ = self.window.append(item);
        }
        let _ = self.claude.append_items(&[&self.claude_notify, &self.claude_sound]);
        let _ = self.codex.append_items(&[&self.codex_notify, &self.codex_sound]);
        let _ = self.window.append(&PredefinedMenuItem::separator());
        for (_, item) in &self.window_sizes {
            let _ = self.window.append(item);
        }
        let _ = menu.append_items(&[
            &self.panel_line,
            &self.fleet_line,
            &PredefinedMenuItem::separator(),
            &self.calibrate,
            &self.orientation,
            &self.rotate,
        ]);
        if !cfg!(target_os = "macos") {
            for (_, item) in &self.brightness_steps {
                let _ = self.brightness_menu.append(item);
            }
            let _ = menu.append(&self.brightness_menu);
        }
        if floating::SUPPORTED {
            let _ = menu.append(&self.window);
        }
        let _ = menu.append(&self.desktop);
        if floating::SUPPORTED {
            let _ = menu.append(&self.edit_layout);
        }
        let _ = menu.append_items(&[
            &self.claude,
            &self.codex,
            &self.appearance,
            &self.font,
            &self.language,
            &PredefinedMenuItem::separator(),
            &self.settings,
            &self.login,
            &PredefinedMenuItem::separator(),
            &self.about,
            &self.quit,
        ]);
        menu
    }

    /// Puts every label in the language `t`.
    fn relabel(&self, t: &Strings, editing: bool) {
        if editing {
            set_bold(&self.edit_layout, t.done_editing);
        } else {
            self.edit_layout.set_text(t.edit_layout);
        }
        self.claude_notify.set_text(t.claude_notify);
        self.claude_sound.set_text(t.claude_sound);
        self.codex.set_text(t.codex);
        self.codex_notify.set_text(t.codex_notify);
        self.codex_sound.set_text(t.codex_sound);
        self.calibrate.set_text(t.show_calibration);
        self.orientation.set_text(t.orientation);
        for (o, item) in &self.orientations {
            item.set_text(match o {
                Orientation::Horizontal => t.horizontal,
                Orientation::Vertical => t.vertical,
            });
        }
        self.rotate.set_text(t.rotate);
        self.brightness_menu.set_text((t.brightness)(self.brightness_now));
        #[cfg(target_os = "macos")]
        if let Some(slider) = &self.slider {
            slider.set_title(t.brightness_title);
        }
        self.desktop.set_text(t.desktop);
        self.previous_desktop.set_text(t.previous_desktop);
        self.next_desktop.set_text(t.next_desktop);
        self.new_desktop.set_text(t.new_desktop);
        self.rotation.set_text(t.rotation);
        for (m, item) in &self.rotation_times {
            item.set_text((t.rotation_every)(*m));
        }
        self.rotation_header.set_text(t.rotation_desktops);
        self.window.set_text(t.floating_window);
        for (k, item) in &self.window_kinds {
            item.set_text(match k {
                WindowKind::Off => t.window_off,
                WindowKind::Strip => t.window_strip,
                WindowKind::Square => t.window_square,
            });
        }
        self.appearance.set_text(t.appearance);
        for (a, item) in &self.appearances {
            item.set_text(match a {
                Appearance::Auto => t.match_system,
                Appearance::Light => t.light,
                Appearance::Dark => t.dark,
            });
        }
        self.font.set_text(t.font);
        self.font_chinese.set_text(t.font_chinese);
        self.font_latin.set_text(t.font_latin);
        for (i, (family, item)) in self.chinese_fonts.iter().enumerate() {
            item.set_text((t.named)(family, CHINESE_FONTS[i].1));
        }
        self.language.set_text(t.language);
        self.languages[0].1.set_text(t.match_system);
        self.settings.set_text(t.settings);
        self.login.set_text(t.start_at_login);
        self.quit.set_text(t.quit);
    }

    /// Brings the menu up to date with `s`, touching only the items that change:
    /// an open menu lays itself out again for each item changed, which would
    /// drop a drag on the brightness slider.
    fn show(&mut self, s: &Status) {
        let t = s.lang.strings();
        let before = self.shown.replace(s.clone());
        let changed = |same: fn(&Status, &Status) -> bool| before.as_ref().is_none_or(|b| !same(b, s));
        if changed(|a, b| a.desktops == b.desktops && a.desktop == b.desktop && a.showing == b.showing && a.lang == b.lang) {
            self.show_desktops(s, t);
        }
        if changed(|a, b| a.panel == b.panel && a.panel_identity == b.panel_identity && a.lang == b.lang) {
            self.panel_line.set_text(match &s.panel {
                PanelState::Connected => connected_line(t, s.panel_identity.as_ref()),
                PanelState::Searching => t.panel_searching.to_string(),
                PanelState::Problem(e) => (t.panel_problem)(&e.localized(t)),
            });
        }
        if changed(|a, b| a.fleet == b.fleet && a.lang == b.lang) {
            self.fleet_line.set_text(match s.fleet {
                Some((online, total)) => (t.machines_online)(online, total),
                None => t.machines_connecting.to_string(),
            });
        }
        if changed(|a, b| a.orientation == b.orientation) {
            for (o, item) in &self.orientations {
                item.set_checked(*o == s.orientation);
            }
        }
        if changed(|a, b| a.rotate_180 == b.rotate_180) {
            self.rotate.set_checked(s.rotate_180);
        }
        if changed(|a, b| a.brightness == b.brightness && a.lang == b.lang) {
            self.show_brightness(t, s.brightness);
        }
        if changed(|a, b| a.claude == b.claude) {
            self.claude_notify.set_checked(s.claude.notify);
            self.claude_sound.set_checked(s.claude.sound);
        }
        if changed(|a, b| a.codex == b.codex) {
            self.codex_notify.set_checked(s.codex.notify);
            self.codex_sound.set_checked(s.codex.sound);
        }
        if changed(|a, b| a.window == b.window) {
            self.check_window(s.window.show, (s.window.fraction() * 100.0).round() as u32);
        }
        if changed(|a, b| a.appearance == b.appearance) {
            for (a, item) in &self.appearances {
                item.set_checked(*a == s.appearance);
            }
        }
        if changed(|a, b| a.language == b.language) {
            for (l, item) in &self.languages {
                item.set_checked(*l == s.language);
            }
        }
        if changed(|a, b| a.font == b.font && a.lang == b.lang) {
            self.check_fonts(t, &s.font);
        }
        if changed(|a, b| a.rotation == b.rotation && a.rotating == b.rotating) {
            self.check_rotation(s);
        }
    }

    /// Checks how often desktops take turns, and which take theirs.
    fn check_rotation(&self, s: &Status) {
        for (m, item) in &self.rotation_times {
            item.set_checked(*m == s.rotation);
        }
        for (i, item) in self.rotation_desktops.iter().enumerate() {
            item.set_checked(s.rotating.get(i).copied().unwrap_or(true));
        }
    }

    fn rotation_time_for(&self, id: &MenuId) -> Option<u32> {
        self.rotation_times.iter().find(|(_, i)| i.id() == id).map(|(m, _)| *m)
    }

    fn rotating_for(&self, id: &MenuId) -> Option<usize> {
        self.rotation_desktops.iter().position(|i| i.id() == id)
    }

    /// Checks the fonts in use: one listed, or the item for others, named.
    fn check_fonts(&self, t: &Strings, font: &FontSettings) {
        let check = |items: &[(&str, CheckMenuItem)], other: &CheckMenuItem, chosen: &str| {
            let listed = items.iter().any(|(f, _)| f.eq_ignore_ascii_case(chosen));
            for (f, item) in items {
                item.set_checked(f.eq_ignore_ascii_case(chosen));
            }
            other.set_checked(!listed);
            other.set_text(if listed { t.font_other.to_string() } else { (t.font_other_named)(chosen) });
        };
        check(&self.chinese_fonts, &self.chinese_other, &font.chinese);
        check(&self.latin_fonts, &self.latin_other, &font.latin);
    }

    /// The fonts as they are, and as they would be with the font of item `id`
    /// chosen; for an item of a font not listed, the name asked for.
    fn font_for(&self, t: &Strings, id: &MenuId) -> Option<(FontSettings, Option<FontSettings>)> {
        let now = self.shown.as_ref().map(|s| s.font.clone()).unwrap_or_default();
        let mut chosen = now.clone();
        if let Some((f, _)) = self.chinese_fonts.iter().find(|(_, i)| i.id() == id) {
            chosen.chinese = f.to_string();
        } else if let Some((f, _)) = self.latin_fonts.iter().find(|(_, i)| i.id() == id) {
            chosen.latin = f.to_string();
        } else if id == self.chinese_other.id() {
            let name = ask_font(t, t.font_chinese_title, &now.chinese);
            return Some((now.clone(), name.map(|chinese| FontSettings { chinese, ..now })));
        } else if id == self.latin_other.id() {
            let name = ask_font(t, t.font_latin_title, &now.latin);
            return Some((now.clone(), name.map(|latin| FontSettings { latin, ..now })));
        } else {
            return None;
        }
        Some((now, Some(chosen)))
    }

    /// The desktops, the one chosen checked, and a line when its fallback is shown instead.
    fn show_desktops(&mut self, s: &Status, t: &Strings) {
        let note = match s.desktops.get(s.showing) {
            Some(name) if s.showing != s.desktop => (t.desktop_falling_back)(name),
            _ => String::new(),
        };
        let wanted = (s.desktops.clone(), note);
        if self.desktop_made != wanted {
            while self.desktop.remove_at(0).is_some() {}
            self.desktop_items = s.desktops.iter().map(|n| CheckMenuItem::new(n, true, false, None)).collect();
            for item in &self.desktop_items {
                let _ = self.desktop.append(item);
            }
            let _ = self.desktop.append_items(&[
                &PredefinedMenuItem::separator(),
                &self.previous_desktop,
                &self.next_desktop,
                &PredefinedMenuItem::separator(),
                &self.new_desktop,
                &PredefinedMenuItem::separator(),
                &self.rotation,
            ]);
            // Taking turns: how often, then a check for each desktop.
            while self.rotation.remove_at(0).is_some() {}
            for (_, item) in &self.rotation_times {
                let _ = self.rotation.append(item);
            }
            let _ = self.rotation.append_items(&[&PredefinedMenuItem::separator(), &self.rotation_header]);
            self.rotation_desktops = s.desktops.iter().map(|n| CheckMenuItem::new(n, true, false, None)).collect();
            for item in &self.rotation_desktops {
                let _ = self.rotation.append(item);
            }
            if !wanted.1.is_empty() {
                let _ = self.desktop.append_items(&[&PredefinedMenuItem::separator(), &MenuItem::new(&wanted.1, false, None)]);
            }
            self.desktop_made = wanted;
            self.check_rotation(s);
        }
        self.check_desktop(s.desktop);
        self.previous_desktop.set_enabled(s.desktops.len() > 1);
        self.next_desktop.set_enabled(s.desktops.len() > 1);
    }

    fn show_brightness(&mut self, t: &Strings, percent: u32) {
        self.brightness_now = percent;
        #[cfg(target_os = "macos")]
        if let Some(slider) = &self.slider {
            slider.set(percent);
            return;
        }
        self.brightness_menu.set_text((t.brightness)(percent));
        for (n, item) in &self.brightness_steps {
            item.set_checked(*n == percent);
        }
    }

    /// Puts the brightness slider under Rotate Picture 180°, telling `control` each value it is dragged to.
    #[cfg(target_os = "macos")]
    fn add_slider(&mut self, menu: &Menu, t: &Strings, percent: u32, control: impl Fn(u32) + 'static) {
        use tray_icon::menu::ContextMenu;
        self.brightness_now = percent;
        let range = (config::BRIGHTNESS_MIN, 100);
        let show: fn(u32) -> String = |p| format!("{p}%");
        self.slider = platform::MenuSlider::insert(menu.ns_menu(), t.rotate, t.brightness_title, percent, range, 5, show, control);
    }

    fn brightness_for(&self, id: &MenuId) -> Option<u32> {
        self.brightness_steps.iter().find(|(_, i)| i.id() == id).map(|(n, _)| *n)
    }

    fn check_desktop(&self, index: usize) {
        for (i, item) in self.desktop_items.iter().enumerate() {
            item.set_checked(i == index);
        }
    }

    fn desktop_for(&self, id: &MenuId) -> Option<usize> {
        self.desktop_items.iter().position(|i| i.id() == id)
    }

    fn orientation_for(&self, id: &MenuId) -> Option<Orientation> {
        self.orientations.iter().find(|(_, i)| i.id() == id).map(|(o, _)| *o)
    }

    fn appearance_for(&self, id: &MenuId) -> Option<Appearance> {
        self.appearances.iter().find(|(_, i)| i.id() == id).map(|(a, _)| *a)
    }

    fn language_for(&self, id: &MenuId) -> Option<Language> {
        self.languages.iter().find(|(_, i)| i.id() == id).map(|(l, _)| *l)
    }

    fn window_kind_for(&self, id: &MenuId) -> Option<WindowKind> {
        self.window_kinds.iter().find(|(_, i)| i.id() == id).map(|(k, _)| *k)
    }

    fn window_size_for(&self, id: &MenuId) -> Option<u32> {
        self.window_sizes.iter().find(|(_, i)| i.id() == id).map(|(n, _)| *n)
    }

    fn check_window(&self, kind: WindowKind, size: u32) {
        for (k, item) in &self.window_kinds {
            item.set_checked(*k == kind);
        }
        for (n, item) in &self.window_sizes {
            item.set_checked(*n == size);
        }
    }
}

/// What a choice in the editing menu does.
#[derive(Clone, Debug)]
enum Action {
    Add(Kind, [u8; 2]),
    Size(usize, [u8; 2]),
    Remove(usize),
    Machine(usize, String),
    City(usize),
    /// The unit of a weather widget's temperatures.
    WeatherUnit(usize, TemperatureUnit),
    Cities(usize),
    CountdownTitle(usize),
    CountdownDate(usize),
    Symbols(usize),
    MediaChoose(usize),
    MediaSeconds(usize, u32),
    MediaFit(usize, Fit),
    MediaShuffle(usize, bool),
    MediaSpeed(usize, Speed),
    Board(Board),
    /// Edits the desktop at this place.
    Desktop(usize),
    NewDesktop,
    DuplicateDesktop,
    RenameDesktop,
    DeleteDesktop,
    /// Moves the desktop edited one place earlier (-1) or later (1).
    MoveDesktop(i32),
    /// The desktop shown while no machine answers, by place; None for none.
    Fallback(Option<usize>),
    /// Puts the picture back to a built-in layout, or empties it.
    Reset(Option<Preset>),
    Done,
}

/// "Panel: connected", followed by the panel's name and serial number where it gives them.
fn connected_line(t: &Strings, identity: Option<&Identity>) -> String {
    let mut parts = vec![t.panel_connected.to_string()];
    if let Some(id) = identity {
        parts.extend(id.name().map(str::to_string));
        parts.extend(id.serial.as_deref().map(t.panel_serial));
    }
    parts.join(" · ")
}

/// Asks for a font not in the menu by its family name, until one installed is
/// named. Its name as the system writes it; None if cancelled.
fn ask_font(t: &Strings, title: &str, current: &str) -> Option<String> {
    let (mut message, mut text) = (t.font_message.to_string(), current.to_string());
    loop {
        let answer = platform::ask_text(title, &message, &text, t.ok, t.cancel)?;
        let answer = answer.trim();
        if answer.is_empty() {
            return None;
        }
        match platform::font_family(answer) {
            Some(family) => return Some(family),
            None => (message, text) = ((t.font_not_found)(answer), answer.to_string()),
        }
    }
}

/// The panel's brightness in percent where there is no slider, from the menu.
const BRIGHTNESS_STEPS: [u32; 5] = [100, 90, 70, 50, 30];

/// How long a picture can be shown for, from the menu, in seconds.
const MEDIA_SECONDS: [u32; 6] = [5, 10, 30, 60, 300, 1800];

/// Asks which pictures or videos the media widget at `i` shows. Returns whether it changed.
fn choose_media(t: &Strings, ed: &mut Editing, i: usize) -> bool {
    let current = match ed.editor.items.get(i).map(|p| &p.widget) {
        Some(Widget::Media { path, .. }) => path.clone(),
        _ => return false,
    };
    let start = (!current.is_empty()).then(|| std::path::PathBuf::from(&current));
    let Some(chosen) = platform::choose_media(t.media_choose_message, t.media_choose_button, start.as_deref()) else { return false };
    set_media_path(ed, i, chosen)
}

fn set_media_path(ed: &mut Editing, i: usize, chosen: std::path::PathBuf) -> bool {
    // Under the home folder, written as ~/…, so the settings file reads well and moves with the user.
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let path = match home.as_deref().and_then(|h| chosen.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => chosen.display().to_string(),
    };
    change_media(ed, i, |w| *w.path = path)
}

/// A media widget's options, to change one.
struct MediaOptions<'a> {
    path: &'a mut String,
    seconds: &'a mut u32,
    fit: &'a mut Fit,
    shuffle: &'a mut bool,
    speed: &'a mut Speed,
}

/// Changes the options of the media widget at `i`. Returns whether it changed.
fn change_media(ed: &mut Editing, i: usize, f: impl FnOnce(MediaOptions)) -> bool {
    match ed.editor.items.get(i).map(|p| p.widget.clone()) {
        Some(mut w @ Widget::Media { .. }) => {
            if let Widget::Media { path, seconds, fit, shuffle, speed } = &mut w {
                f(MediaOptions { path, seconds, fit, shuffle, speed });
            }
            ed.editor.set_widget(i, w)
        }
        _ => false,
    }
}

/// A layout being edited in the floating window.
struct Editing {
    editor: Editor,
    /// The fraction of the picture's size the window shows it at.
    fraction: f64,
    /// Every desktop as last kept; the editor's is at `editor.desktop`.
    desktops: Vec<Desktop>,
    /// The menu last opened on the window, and what its items do.
    menu: Option<(Menu, Vec<(MenuId, Action)>)>,
}

/// The menu for a right-click on the layout being edited: on a widget, its
/// size, options and removal; on a free cell, the widgets that fit there; then
/// the desktops, which picture to edit, and putting it back.
fn edit_menu(t: &Strings, e: &Editor, target: Target, units: &[String], desktops: &[Desktop]) -> (Menu, Vec<(MenuId, Action)>) {
    let menu = Menu::new();
    let mut actions = Vec::new();
    let mut item = |text: &str, enabled: bool, action: Action| {
        let i = MenuItem::new(text, enabled, None);
        actions.push((i.id().clone(), action));
        i
    };
    let mut checks: Vec<(CheckMenuItem, Action)> = Vec::new();
    let mut check = |text: &str, enabled: bool, checked: bool, action: Action| {
        let i = CheckMenuItem::new(text, enabled, checked, None);
        checks.push((i.clone(), action));
        i
    };
    match target {
        Target::Widget(i) => {
            let p = &e.items[i];
            let _ = menu.append(&MenuItem::new((t.widget_name)(p.widget.kind()), false, None));
            let sizes = Submenu::new(t.size, true);
            for (size, fits) in e.sizes(i) {
                let _ = sizes.append(&check(&format!("{} × {}", size[0], size[1]), fits, size == p.size, Action::Size(i, size)));
            }
            let _ = menu.append(&sizes);
            match &p.widget {
                Widget::Machine { name } => {
                    let machines = Submenu::new(t.show_machine, !units.is_empty());
                    for u in units {
                        let _ = machines.append(&check(u, true, u.eq_ignore_ascii_case(name), Action::Machine(i, u.clone())));
                    }
                    let _ = menu.append(&machines);
                }
                Widget::Weather { unit, .. } => {
                    let _ = menu.append(&item(t.set_city, true, Action::City(i)));
                    let units = Submenu::new(t.temperature_unit, true);
                    for u in TemperatureUnit::ALL {
                        let _ = units.append(&check((t.temperature_unit_name)(u), true, u == *unit, Action::WeatherUnit(i, u)));
                    }
                    let _ = menu.append(&units);
                }
                Widget::Sun { .. } | Widget::AirQuality { .. } | Widget::Sky { .. } | Widget::AnalogClock { .. } => {
                    let _ = menu.append(&item(t.set_city, true, Action::City(i)));
                }
                Widget::WorldClock { .. } => {
                    let _ = menu.append(&item(t.set_cities, true, Action::Cities(i)));
                }
                Widget::Countdown { .. } => {
                    let _ = menu.append(&item(t.set_countdown_title, true, Action::CountdownTitle(i)));
                    let _ = menu.append(&item(t.set_countdown_date, true, Action::CountdownDate(i)));
                }
                Widget::Stocks { .. } => {
                    let _ = menu.append(&item(t.set_symbols, true, Action::Symbols(i)));
                }
                Widget::Media { seconds, fit, shuffle, speed, .. } => {
                    let _ = menu.append(&item(t.media_choose, true, Action::MediaChoose(i)));
                    let each = Submenu::new(t.media_each, true);
                    for s in MEDIA_SECONDS {
                        let _ = each.append(&check(&(t.media_seconds)(s), true, s == *seconds, Action::MediaSeconds(i, s)));
                    }
                    let _ = menu.append(&each);
                    let fits = Submenu::new(t.media_fit, true);
                    for f in Fit::ALL {
                        let _ = fits.append(&check((t.media_fit_name)(f), true, f == *fit, Action::MediaFit(i, f)));
                    }
                    let _ = menu.append(&fits);
                    let speeds = Submenu::new(t.media_speed, true);
                    for s in Speed::CHOICES {
                        let _ = speeds.append(&check(&(t.media_speed_name)(s), true, s == *speed, Action::MediaSpeed(i, s)));
                    }
                    let _ = menu.append(&speeds);
                    let _ = menu.append(&check(t.media_shuffle, true, *shuffle, Action::MediaShuffle(i, !*shuffle)));
                }
                _ => {}
            }
            let _ = menu.append(&item(t.remove, true, Action::Remove(i)));
        }
        Target::Cell(cell) => {
            let add = Submenu::new(t.add_widget, true);
            let groups = [(t.widgets_this_mac, &Kind::LOCAL[..]), (t.widgets_fleet, &Kind::FLEET[..]), (t.widgets_more, &Kind::OTHER[..])];
            for (n, (title, kinds)) in groups.into_iter().enumerate() {
                if n > 0 {
                    let _ = add.append(&PredefinedMenuItem::separator());
                }
                let _ = add.append(&MenuItem::new(title, false, None));
                for &k in kinds {
                    let _ = add.append(&item((t.widget_name)(k), e.can_add(k, cell), Action::Add(k, cell)));
                }
            }
            let _ = menu.append(&add);
        }
    }
    let _ = menu.append(&PredefinedMenuItem::separator());
    let here = e.desktop;
    let d = Submenu::new(t.desktop, true);
    for (i, desk) in desktops.iter().enumerate() {
        let _ = d.append(&check(&desk.name, true, i == here, Action::Desktop(i)));
    }
    let _ = d.append(&PredefinedMenuItem::separator());
    let many = desktops.len() > 1;
    let _ = d.append_items(&[
        &item(t.new_desktop, true, Action::NewDesktop),
        &item(t.duplicate_desktop, true, Action::DuplicateDesktop),
        &item(t.rename_desktop, true, Action::RenameDesktop),
        &item(t.delete_desktop, many, Action::DeleteDesktop),
        &PredefinedMenuItem::separator(),
        &item(t.move_desktop_left, here > 0, Action::MoveDesktop(-1)),
        &item(t.move_desktop_right, here + 1 < desktops.len(), Action::MoveDesktop(1)),
        &PredefinedMenuItem::separator(),
    ]);
    let fallback = Submenu::new(t.desktop_fallback, many);
    let current = desktops.get(here).map_or("", |d| d.fallback.as_str());
    let _ = fallback.append(&check(t.desktop_fallback_none, true, current.is_empty(), Action::Fallback(None)));
    for (i, desk) in desktops.iter().enumerate().filter(|&(i, _)| i != here) {
        let _ = fallback.append(&check(&desk.name, true, desk.name == current, Action::Fallback(Some(i))));
    }
    let _ = d.append(&fallback);
    let boards = Submenu::new(t.editing_board, true);
    for b in Board::ALL {
        let _ = boards.append(&check((t.board_name)(b), true, b == e.board, Action::Board(b)));
    }
    let reset = Submenu::new(t.reset_layout, true);
    for to in [Some(Preset::Fleet), Some(Preset::Alone), None] {
        let _ = reset.append(&item((t.reset_to)(to), true, Action::Reset(to)));
    }
    let _ = menu.append_items(&[&d, &boards, &reset]);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::new(t.edit_hint, false, None));
    let done = item(t.done_editing, true, Action::Done);
    set_bold(&done, t.done_editing);
    let _ = menu.append(&done);
    actions.extend(checks.into_iter().map(|(i, a)| (i.id().clone(), a)));
    (menu, actions)
}

/// Symbols typed as "AAPL, nvda ^GSPC", each as Yahoo takes it.
/// Asks for the city of the widget at `i`; `make` makes the widget again with the answer. Returns whether it changed.
fn ask_city(t: &Strings, ed: &mut Editing, i: usize, title: &str, message: &str, current: &str, make: impl FnOnce(String) -> Widget) -> bool {
    match platform::ask_text(title, message, current, t.ok, t.cancel) {
        Some(city) => ed.editor.set_widget(i, make(city.trim().to_string())),
        None => false,
    }
}

/// Cities written one after another, separated by commas or semicolons, in English or Chinese.
fn parse_cities(text: &str) -> Vec<String> {
    text.split([',', ';', '，', '；', '、']).map(str::trim).filter(|c| !c.is_empty()).map(str::to_string).collect()
}

fn parse_symbols(text: &str) -> Vec<String> {
    text.split([',', ' ', ';', '，']).filter_map(stocks::clean).collect()
}

pub fn run() -> ! {
    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
        let _ = proxy.send_event(UserEvent::Menu(e));
    })));
    let proxy = event_loop.create_proxy();
    let frames = event_loop.create_proxy();
    let replies = event_loop.create_proxy();
    let mut engine = Some(Engine::start(
        move |s| {
            let _ = proxy.send_event(UserEvent::Status(s));
        },
        move |f| {
            let _ = frames.send_event(UserEvent::Frame(f));
        },
        move |r| {
            let _ = replies.send_event(UserEvent::Replied(r));
        },
    ));
    let proxy = event_loop.create_proxy();
    let mut window = platform::FloatingWindow::new(move |e| {
        let _ = proxy.send_event(UserEvent::Window(e));
    });
    let proxy = event_loop.create_proxy();
    let mut settings_window = platform::SettingsWindow::new(move |c| {
        let _ = proxy.send_event(UserEvent::Setting(c));
    });
    let awake = platform::keep_awake();

    let settings = config::Store::open().current;
    let mut lang = settings.language.resolve();
    if settings.claude.notify || settings.codex.notify {
        platform::ask_to_notify();
    }
    let mut items = Items::new(lang.strings());
    let menu = items.menu();
    #[cfg(target_os = "macos")]
    if let Some(eng) = &engine {
        items.add_slider(&menu, lang.strings(), settings.brightness(), eng.brightness_control());
    }
    let mut tray: Option<TrayIcon> = None;
    let mut shown_ok: Option<bool> = None;
    let mut status: Option<Status> = None;
    let mut editing: Option<Editing> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep = &awake;
        match event {
            Event::NewEvents(StartCause::Init) => {
                // On macOS the icon may only be created once the event loop runs.
                let mut b = TrayIconBuilder::new().with_menu(Box::new(menu.clone())).with_tooltip("FleetStrip");
                if let Some(i) = tray_icon(false) {
                    b = b.with_icon_templated(i);
                }
                tray = b.build().ok();
            }
            Event::UserEvent(UserEvent::Status(s)) => {
                if s.lang != lang {
                    lang = s.lang;
                    items.relabel(lang.strings(), editing.is_some());
                }
                items.show(&s);
                settings_window.show(&s);
                window.apply(&s.window);
                let ok = s.panel == PanelState::Connected;
                if shown_ok != Some(ok) {
                    if let Some(t) = &tray {
                        let _ = t.set_icon_templated(tray_icon(ok));
                    }
                    shown_ok = Some(ok);
                }
                status = Some(s);
            }
            Event::UserEvent(UserEvent::Frame(f)) => window.show_picture(f.rgba, f.width, f.height, f.outline),
            Event::UserEvent(UserEvent::Replied(r)) => {
                let t = lang.strings();
                if r.notify {
                    let said = if r.codex { t.codex_replied } else { t.claude_replied };
                    for s in &r.sessions {
                        platform::notify(&s.name, &said(s.folder()));
                    }
                }
                if r.sound {
                    platform::play_sound();
                }
            }
            Event::UserEvent(UserEvent::Window(e)) => {
                let Some(eng) = &engine else { return };
                match (e, editing.as_mut()) {
                    (floating::Event::Moved(position), _) => eng.window_moved(position),
                    (floating::Event::Backing(scale), _) => eng.set_backing_scale(scale),
                    (floating::Event::Menu(_), None) => show_menu_at(&menu, &window),
                    (floating::Event::Click(point), None) => eng.click(point),
                    (floating::Event::Click(_), Some(_)) => {}
                    (floating::Event::Menu(point), Some(ed)) => {
                        let (x, y) = at(&ed.editor, point);
                        let target = ed.editor.target(x, y);
                        ed.editor.select(match target {
                            Target::Widget(i) => Some(i),
                            Target::Cell(_) => None,
                        });
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                        let units = status.as_ref().map(|s| s.units.clone()).unwrap_or_default();
                        ed.menu = Some(edit_menu(lang.strings(), &ed.editor, target, &units, &ed.desktops));
                        if let Some((m, _)) = &ed.menu {
                            show_menu_at(m, &window);
                        }
                    }
                    (floating::Event::Pointer(kind, point), Some(ed)) => {
                        let (x, y) = at(&ed.editor, point);
                        let redraw = match kind {
                            Pointer::Move => ed.editor.hover(Some((x, y))),
                            Pointer::Leave => ed.editor.hover(None),
                            Pointer::Down => {
                                ed.editor.press(x, y);
                                true
                            }
                            Pointer::Drag => ed.editor.drag(x, y),
                            Pointer::Up => {
                                if ed.editor.release() {
                                    keep(eng, ed);
                                }
                                // What is under the mouse now, after the widget moved.
                                ed.editor.hover(Some((x, y)));
                                true
                            }
                        };
                        if redraw {
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        }
                    }
                    (floating::Event::Pointer(..), None) => {}
                    (floating::Event::Swipe(by), None) => eng.switch(Move::By(by)),
                    (floating::Event::Swipe(_), Some(_)) => {}
                }
            }
            Event::UserEvent(UserEvent::Setting(change)) => {
                let (Some(eng), Some(s)) = (&engine, &status) else { return };
                change_setting(change, eng, s, editing.as_mut(), &mut settings_window);
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(eng) = &engine else { return };
                let action = editing
                    .as_ref()
                    .and_then(|ed| ed.menu.as_ref())
                    .and_then(|(_, actions)| actions.iter().find(|(id, _)| *id == e.id))
                    .map(|(_, a)| a.clone());
                if let Some(action) = action {
                    let t = lang.strings();
                    let Some(ed) = editing.as_mut() else { return };
                    let changed = match action {
                        Action::Add(kind, cell) => {
                            let added = ed.editor.add(kind, cell);
                            // A new media widget asks at once what to show.
                            if added && kind == Kind::Media {
                                choose_media(t, ed, ed.editor.items.len() - 1);
                            }
                            added
                        }
                        Action::MediaChoose(i) => choose_media(t, ed, i),
                        Action::MediaSeconds(i, s) => change_media(ed, i, |w| *w.seconds = s),
                        Action::MediaFit(i, f) => change_media(ed, i, |w| *w.fit = f),
                        Action::MediaShuffle(i, on) => change_media(ed, i, |w| *w.shuffle = on),
                        Action::MediaSpeed(i, s) => change_media(ed, i, |w| *w.speed = s),
                        Action::Size(i, size) => ed.editor.resize(i, size),
                        Action::Remove(i) => ed.editor.remove(i),
                        Action::Machine(i, name) => ed.editor.set_widget(i, Widget::Machine { name }),
                        Action::WeatherUnit(i, unit) => match ed.editor.items.get(i).map(|p| p.widget.clone()) {
                            Some(Widget::Weather { city, .. }) => ed.editor.set_widget(i, Widget::Weather { city, unit }),
                            _ => false,
                        },
                        Action::City(i) => match ed.editor.items.get(i).map(|p| p.widget.clone()) {
                            Some(Widget::Weather { city, unit }) => {
                                ask_city(t, ed, i, t.city_title, t.city_message, &city, |city| Widget::Weather { city, unit })
                            }
                            Some(Widget::Sun { city }) => {
                                let title = (t.city_for)((t.widget_name)(Kind::Sun));
                                ask_city(t, ed, i, &title, t.city_message, &city, |city| Widget::Sun { city })
                            }
                            Some(Widget::AirQuality { city }) => {
                                let title = (t.city_for)((t.widget_name)(Kind::AirQuality));
                                ask_city(t, ed, i, &title, t.city_message, &city, |city| Widget::AirQuality { city })
                            }
                            Some(Widget::Sky { city }) => {
                                let title = (t.city_for)((t.widget_name)(Kind::Sky));
                                ask_city(t, ed, i, &title, t.city_message, &city, |city| Widget::Sky { city })
                            }
                            Some(Widget::AnalogClock { city }) => {
                                ask_city(t, ed, i, t.clock_city_title, t.clock_city_message, &city, |city| Widget::AnalogClock { city })
                            }
                            _ => false,
                        },
                        Action::Cities(i) => match ed.editor.items.get(i).map(|p| p.widget.places()) {
                            Some(current) if ed.editor.items[i].widget.kind() == Kind::WorldClock => {
                                // This Mac's place, "" in the settings, is written as its city.
                                let here = crate::feeds::weather::zone_city().unwrap_or_default();
                                let text = current.iter().map(|c| if c.is_empty() { here.as_str() } else { c }).collect::<Vec<_>>().join(", ");
                                match platform::ask_text(t.cities_title, t.cities_message, &text, t.ok, t.cancel) {
                                    Some(text) => {
                                        // Written back as "", so that it follows this Mac wherever it is.
                                        let cities = parse_cities(&text).into_iter().map(|c| if c.eq_ignore_ascii_case(&here) { String::new() } else { c });
                                        ed.editor.set_widget(i, Widget::WorldClock { cities: cities.collect() })
                                    }
                                    None => false,
                                }
                            }
                            _ => false,
                        },
                        Action::CountdownTitle(i) | Action::CountdownDate(i) => match ed.editor.items.get(i).map(|p| p.widget.clone()) {
                            Some(Widget::Countdown { title, date }) => {
                                let naming = matches!(action, Action::CountdownTitle(_));
                                let (heading, message, current) = if naming {
                                    (t.countdown_title_title, t.countdown_title_message, &title)
                                } else {
                                    (t.countdown_date_title, t.countdown_date_message, &date)
                                };
                                match platform::ask_text(heading, message, current, t.ok, t.cancel) {
                                    Some(text) => {
                                        let text = text.trim().to_string();
                                        let (title, date) = if naming { (text, date) } else { (title, text) };
                                        ed.editor.set_widget(i, Widget::Countdown { title, date })
                                    }
                                    None => false,
                                }
                            }
                            _ => false,
                        },
                        Action::Symbols(i) => {
                            let current = match ed.editor.items.get(i).map(|p| &p.widget) {
                                Some(Widget::Stocks { symbols }) if !symbols.is_empty() => symbols.join(", "),
                                _ => crate::layout::DEFAULT_SYMBOLS.join(", "),
                            };
                            match platform::ask_text(t.symbols_title, t.symbols_message, &current, t.ok, t.cancel) {
                                Some(text) => ed.editor.set_widget(i, Widget::Stocks { symbols: parse_symbols(&text) }),
                                None => false,
                            }
                        }
                        Action::Board(board) => {
                            ed.fraction = window.edit(Some(board.size()));
                            let here = ed.editor.desktop;
                            ed.editor = Editor::new(board, here, ed.desktops[here].get(board));
                            false
                        }
                        Action::Desktop(i) => {
                            edit_desktop(ed, eng, i);
                            false
                        }
                        Action::NewDesktop => {
                            if let Some(name) = ask_new_desktop(t, &ed.desktops) {
                                add_desktop(ed, eng, &name);
                            }
                            false
                        }
                        Action::DuplicateDesktop => {
                            let mut copy = ed.desktops[ed.editor.desktop].clone();
                            copy.name = (t.desktop_copy)(&copy.name);
                            let i = desktop::add(&mut ed.desktops, ed.editor.desktop, copy);
                            edit_desktop(ed, eng, i);
                            false
                        }
                        Action::RenameDesktop => {
                            let here = ed.editor.desktop;
                            let old = ed.desktops[here].name.clone();
                            let name = platform::ask_text(t.desktop_name_title, t.rename_desktop_message, &old, t.ok, t.cancel);
                            if name.is_some_and(|n| desktop::rename(&mut ed.desktops, here, &n)) {
                                eng.set_desktops(ed.desktops.clone(), here);
                            }
                            false
                        }
                        Action::DeleteDesktop => {
                            let here = ed.editor.desktop;
                            let title = (t.delete_desktop_title)(&ed.desktops[here].name);
                            if ed.desktops.len() > 1 && platform::confirm(&title, t.delete_desktop_message, t.delete, t.cancel) {
                                let i = desktop::remove(&mut ed.desktops, here);
                                edit_desktop(ed, eng, i);
                            }
                            false
                        }
                        Action::MoveDesktop(by) => {
                            ed.editor.desktop = desktop::shift(&mut ed.desktops, ed.editor.desktop, by);
                            eng.set_desktops(ed.desktops.clone(), ed.editor.desktop);
                            false
                        }
                        Action::Fallback(to) => {
                            desktop::set_fallback(&mut ed.desktops, ed.editor.desktop, to);
                            eng.set_desktops(ed.desktops.clone(), ed.editor.desktop);
                            false
                        }
                        Action::Reset(to) => {
                            ed.editor.reset(to);
                            ed.desktops[ed.editor.desktop].reset(ed.editor.board, to);
                            eng.set_desktops(ed.desktops.clone(), ed.editor.desktop);
                            false
                        }
                        Action::Done => {
                            stop_editing(&mut editing, eng, &mut window, &items, t);
                            return;
                        }
                    };
                    if changed {
                        keep(eng, ed);
                    }
                    eng.edit(Some((ed.editor.view(), ed.fraction)));
                    return;
                }
                if e.id == items.edit_layout.id() {
                    let t = lang.strings();
                    if editing.is_some() {
                        stop_editing(&mut editing, eng, &mut window, &items, t);
                    } else {
                        editing = Some(start_editing(status.as_ref(), &mut window, eng));
                        set_bold(&items.edit_layout, t.done_editing);
                    }
                    return;
                }
                if e.id == items.new_desktop.id() {
                    let t = lang.strings();
                    let known = match &editing {
                        Some(ed) => ed.desktops.clone(),
                        None => config::Store::open().current.desktops(),
                    };
                    let Some(name) = ask_new_desktop(t, &known) else { return };
                    // A new desktop is empty: it opens in the editor, for widgets to be added.
                    if editing.is_none() {
                        editing = Some(start_editing(status.as_ref(), &mut window, eng));
                        set_bold(&items.edit_layout, t.done_editing);
                    }
                    if let Some(ed) = editing.as_mut() {
                        add_desktop(ed, eng, &name);
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                    }
                    return;
                }
                if e.id == items.claude_notify.id() || e.id == items.claude_sound.id() {
                    let c = ReplySettings { notify: items.claude_notify.is_checked(), sound: items.claude_sound.is_checked() };
                    if c.notify && e.id == items.claude_notify.id() {
                        platform::ask_to_notify();
                    }
                    eng.set_claude(c);
                    return;
                }
                if e.id == items.codex_notify.id() || e.id == items.codex_sound.id() {
                    let c = ReplySettings { notify: items.codex_notify.is_checked(), sound: items.codex_sound.is_checked() };
                    if c.notify && e.id == items.codex_notify.id() {
                        platform::ask_to_notify();
                    }
                    eng.set_codex(c);
                    return;
                }
                if let Some(i) = items.desktop_for(&e.id) {
                    // A check item checks itself when chosen, even when it was already.
                    items.check_desktop(i);
                    match editing.as_mut() {
                        Some(ed) => {
                            edit_desktop(ed, eng, i);
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        }
                        None => eng.switch(Move::To(i)),
                    }
                    return;
                }
                if let Some(m) = items.rotation_time_for(&e.id) {
                    for (other, item) in &items.rotation_times {
                        item.set_checked(*other == m);
                    }
                    eng.set_rotation(m);
                    return;
                }
                if let Some(i) = items.rotating_for(&e.id) {
                    // The click has turned the check over already.
                    let on = items.rotation_desktops[i].is_checked();
                    match editing.as_mut() {
                        Some(ed) => {
                            if let Some(d) = ed.desktops.get_mut(i) {
                                d.rotate = on;
                            }
                            keep(eng, ed);
                        }
                        None => eng.set_rotating(i, on),
                    }
                    return;
                }
                if e.id == items.previous_desktop.id() || e.id == items.next_desktop.id() {
                    let by = if e.id == items.next_desktop.id() { 1 } else { -1 };
                    match editing.as_mut() {
                        Some(ed) => {
                            let n = ed.desktops.len() as i64;
                            edit_desktop(ed, eng, (ed.editor.desktop as i64 + by as i64).rem_euclid(n) as usize);
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        }
                        None => eng.switch(Move::By(by)),
                    }
                    return;
                }
                if e.id == items.calibrate.id() {
                    eng.calibrate(15);
                } else if let Some(o) = items.orientation_for(&e.id) {
                    for (other, item) in &items.orientations {
                        item.set_checked(*other == o);
                    }
                    eng.set_orientation(o);
                } else if e.id == items.rotate.id() {
                    eng.set_rotate(items.rotate.is_checked());
                } else if let Some(n) = items.brightness_for(&e.id) {
                    for (other, item) in &items.brightness_steps {
                        item.set_checked(*other == n);
                    }
                    eng.set_brightness(n);
                } else if let Some(a) = items.appearance_for(&e.id) {
                    for (other, item) in &items.appearances {
                        item.set_checked(*other == a);
                    }
                    eng.set_appearance(a);
                } else if let Some((now, chosen)) = items.font_for(lang.strings(), &e.id) {
                    // A click toggles the item it is on: check what is chosen, or what was.
                    items.check_fonts(lang.strings(), chosen.as_ref().unwrap_or(&now));
                    if let Some(f) = chosen {
                        eng.set_font(f);
                    }
                } else if let Some(l) = items.language_for(&e.id) {
                    for (other, item) in &items.languages {
                        item.set_checked(*other == l);
                    }
                    eng.set_language(l);
                } else if let Some(k) = items.window_kind_for(&e.id) {
                    let size = items.window_sizes.iter().find(|(_, i)| i.is_checked()).map_or(50, |(n, _)| *n);
                    items.check_window(k, size);
                    eng.set_window(k);
                } else if let Some(n) = items.window_size_for(&e.id) {
                    let kind = items.window_kinds.iter().find(|(_, i)| i.is_checked()).map_or(WindowKind::Off, |(k, _)| *k);
                    items.check_window(kind, n);
                    eng.set_window_size(n);
                } else if e.id == items.settings.id() {
                    if !settings_window::SUPPORTED {
                        open_settings_file();
                    } else if let Some(s) = &status {
                        settings_window.open(s);
                    }
                } else if e.id == items.login.id() {
                    let state = platform::set_login_item(items.login.is_checked()).unwrap_or_else(|err| {
                        eprintln!("FleetStrip: login item not changed: {err}");
                        platform::login_item()
                    });
                    items.login.set_checked(state == LoginItem::On);
                } else if e.id == items.quit.id() {
                    if let Some(mut eng) = engine.take() {
                        eng.stop();
                    }
                    tray = None;
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    })
}

/// Does what was chosen in the settings window.
fn change_setting(change: Change, eng: &Engine, s: &Status, editing: Option<&mut Editing>, window: &mut platform::SettingsWindow) {
    match change {
        Change::Language(l) => eng.set_language(l),
        Change::Appearance(a) => eng.set_appearance(a),
        Change::Font(script, family) => {
            let t = s.lang.strings();
            let mut font = s.font.clone();
            let (title, one) = match script {
                Script::Chinese => (t.font_chinese_title, &mut font.chinese),
                Script::Latin => (t.font_latin_title, &mut font.latin),
            };
            match family.or_else(|| ask_font(t, title, one)) {
                Some(family) => {
                    *one = family;
                    eng.set_font(font);
                }
                // Cancelled: the window goes back to the font in use.
                None => window.show(s),
            }
        }
        Change::StartAtLogin(on) => {
            if let Err(err) = platform::set_login_item(on) {
                eprintln!("FleetStrip: login item not changed: {err}");
            }
            window.show_login();
        }
        Change::OpenFile => open_settings_file(),
        Change::Brightness(percent) => eng.set_brightness(percent),
        Change::Orientation(o) => eng.set_orientation(o),
        Change::Rotate(on) => eng.set_rotate(on),
        Change::Calibrate => eng.calibrate(15),
        Change::Window(kind) => eng.set_window(kind),
        Change::WindowSize(percent) => eng.set_window_size(percent),
        Change::Rotation(minutes) => eng.set_rotation(minutes),
        Change::Rotating(i, on) => match editing {
            Some(ed) => {
                if let Some(d) = ed.desktops.get_mut(i) {
                    d.rotate = on;
                }
                keep(eng, ed);
            }
            None => eng.set_rotating(i, on),
        },
        Change::Claude(c) => {
            if c.notify && !s.claude.notify {
                platform::ask_to_notify();
            }
            eng.set_claude(c);
        }
        Change::Codex(c) => {
            if c.notify && !s.codex.notify {
                platform::ask_to_notify();
            }
            eng.set_codex(c);
        }
    }
}

fn open_settings_file() {
    if let Some(p) = config::path() {
        platform::open_for_editing(&p);
    }
}

/// A point of the window's picture, given as fractions, in the layout's units.
fn at(editor: &Editor, (x, y): (f64, f64)) -> (f32, f32) {
    let (w, h) = editor.board.size();
    (x as f32 * w as f32, y as f32 * h as f32)
}

/// Keeps the layout being edited, in the settings and for switching back to it.
fn keep(eng: &Engine, ed: &mut Editing) {
    let here = ed.editor.desktop;
    ed.desktops[here].set(ed.editor.board, Some(ed.editor.items.clone()));
    eng.set_desktops(ed.desktops.clone(), here);
}

/// Edits the desktop at `index`, which becomes the one chosen, on the same picture.
fn edit_desktop(ed: &mut Editing, eng: &Engine, index: usize) {
    let index = index.min(ed.desktops.len().saturating_sub(1));
    let board = ed.editor.board;
    ed.editor = Editor::new(board, index, ed.desktops.get(index).map(|d| d.get(board)).unwrap_or_default());
    eng.set_desktops(ed.desktops.clone(), index);
}

/// Starts editing the desktop chosen, also while its fallback is shown, on the
/// picture the panel or the window shows.
fn start_editing(status: Option<&Status>, window: &mut platform::FloatingWindow, eng: &Engine) -> Editing {
    let board = match status {
        Some(s) if s.window.show == WindowKind::Square => Board::Square,
        Some(s) if s.orientation == Orientation::Vertical => Board::Standing,
        _ => Board::Strip,
    };
    let settings = config::Store::open().current;
    let desktops = settings.desktops();
    let here = desktop::find(&desktops, &settings.current_desktop);
    let editor = Editor::new(board, here, desktops[here].get(board));
    let fraction = window.edit(Some(board.size()));
    eng.edit(Some((editor.view(), fraction)));
    Editing { editor, fraction, desktops, menu: None }
}

/// Asks for a new desktop's name, offering one not taken. None if cancelled or left empty.
fn ask_new_desktop(t: &Strings, desktops: &[Desktop]) -> Option<String> {
    let suggested = desktop::unique(desktops, &(t.desktop_numbered)(desktops.len() + 1), None);
    platform::ask_text(t.desktop_name_title, t.new_desktop_message, &suggested, t.ok, t.cancel).filter(|n| !n.trim().is_empty())
}

/// Adds an empty desktop after the one edited, and edits it.
fn add_desktop(ed: &mut Editing, eng: &Engine, name: &str) {
    let i = desktop::add(&mut ed.desktops, ed.editor.desktop, Desktop::empty(name));
    edit_desktop(ed, eng, i);
}

fn stop_editing(editing: &mut Option<Editing>, eng: &Engine, window: &mut platform::FloatingWindow, items: &Items, t: &Strings) {
    *editing = None;
    eng.edit(None);
    window.edit(None);
    items.edit_layout.set_text(t.edit_layout);
}

/// A menu item's text in bold, where menus can show it: for the way out of editing.
fn set_bold(item: &MenuItem, text: &str) {
    item.set_text(text);
    #[cfg(target_os = "macos")]
    item.set_attributed_title(Some(&platform::bold_menu_text(text)));
}

/// The menu bar menu, opened under the mouse on the floating window.
fn show_menu_at(menu: &Menu, window: &platform::FloatingWindow) {
    #[cfg(target_os = "macos")]
    if let Some(view) = window.view() {
        use tray_icon::menu::ContextMenu;
        // SAFETY: the view belongs to the window, which stays open while the menu is up.
        unsafe { menu.show_context_menu_for_nsview(view, None) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (menu, window);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_connected_line_names_the_panel_and_its_serial() {
        let t = Lang::En.strings();
        let id = Identity { model: 69, variant: 1, serial: Some("0A1B2C3D".into()), reported: (1920, 440) };
        assert_eq!(connected_line(t, Some(&id)), "Panel: connected · Trofeo Vision 11.3\" · S/N 0A1B2C3D");
        let unknown = Identity { model: 70, variant: 0, serial: None, ..id };
        assert_eq!(connected_line(t, Some(&unknown)), "Panel: connected");
    }
}
