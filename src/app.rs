//! The menu bar app: an icon with a menu, the floating window, the settings
//! window, and the engine behind them; editing layouts and desktops in the
//! floating window.

use crate::config::{self, TemperatureUnit, WindowKind};
use crate::desktop::{self, Desktop};
use crate::editor::{Editor, Target};
use crate::engine::{self, Engine, Frame, Move, PanelState, Replies, Status};
use crate::feeds::stocks;
use crate::floating::Pointer;
use crate::i18n::{Lang, Strings};
use crate::layout::{Board, Fit, Kind, Preset, Speed, Widget};
#[cfg(target_os = "linux")]
use crate::platform::linux::{
    session::{Asked, Running},
    shell::{self, CheckMenuItem, ControlFlow, Event, EventLoopBuilder, Icon, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, StartCause, Submenu, TrayIcon, TrayIconBuilder, accelerator::{Accelerator, Code, Modifiers}},
};
use crate::settings_window::{Change, Script};
use crate::snapshot::Look;
#[cfg(unix)]
use crate::signals;
use crate::{floating, gallery, icon, platform};
// Linux has the same of its own, in `shell`.
#[cfg(not(target_os = "linux"))]
use tao::{
    event::{Event, StartCause},
    event_loop::{ControlFlow, EventLoopBuilder},
};
#[cfg(not(target_os = "linux"))]
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu, accelerator::{Accelerator, Code, Modifiers}},
};

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
    /// A picture for the floating window.
    Frame(Frame),
    /// The floating window was moved or clicked.
    Window(floating::Event),
    /// A widget was dragged or clicked in the gallery.
    Gallery(gallery::Event),
    /// Something was chosen in the settings window.
    Setting(Change),
    /// The shortcut for the next desktop (1) or the one before (-1) was pressed.
    Step(i32),
    /// Claude Code sessions or Codex threads replied, and a notification or sound is wanted.
    Replied(Replies),
    /// Asked to stop by a signal, as `kill` or Control-C send: quits as the menu does.
    Quit,
    /// Started once more: opens the settings, for one who does not find the icon.
    #[cfg(target_os = "linux")]
    Again,
}

#[cfg(target_os = "linux")]
impl shell::Newest for UserEvent {
    fn replaces(&self, older: &Self) -> bool {
        matches!((self, older), (Self::Frame(_), Self::Frame(_)) | (Self::Status(_), Self::Status(_)))
    }
}

/// The menu's text for going to the desktop before or after, with the keys for
/// it where the menu does not write them by itself, as `platform::DesktopShortcuts` has them.
fn with_keys(text: &str, arrow: &str) -> String {
    if cfg!(windows) { format!("{text}\tCtrl+Alt+Win+{arrow}") } else { text.to_string() }
}

fn tray_icon(ok: bool) -> Option<Icon> {
    #[cfg(target_os = "macos")]
    let (rgba, w, h) = icon::tray(ok);
    #[cfg(not(target_os = "macos"))]
    let (rgba, w, h) = icon::taskbar(ok, platform::taskbar_dark());
    Icon::from_rgba(rgba, w, h).ok()
}

struct Items {
    panel_line: MenuItem,
    fleet_line: MenuItem,
    /// The panels plugged in, in the menu only while there are several, and their IDs.
    panels: Submenu,
    panel_items: Vec<(CheckMenuItem, String)>,
    panels_made: Vec<(String, String)>,
    /// What the menu shows now, so that only what changes is touched.
    shown: Option<Status>,
    desktop: Submenu,
    /// One item per desktop, made for these names and this line on a fallback shown.
    desktop_items: Vec<CheckMenuItem>,
    desktop_made: (Vec<String>, String),
    previous_desktop: MenuItem,
    next_desktop: MenuItem,
    new_desktop: MenuItem,
    /// Whether the floating window is shown.
    window: CheckMenuItem,
    edit_layout: MenuItem,
    settings: MenuItem,
    about: MenuItem,
    quit: MenuItem,
}

impl Items {
    fn new(t: &Strings) -> Self {
        // Menus of the taskbar take no keys.
        let key = |modifiers, key| cfg!(target_os = "macos").then(|| Accelerator::new(modifiers, key));
        // As `platform::DesktopShortcuts` has them.
        let arrow = |arrow| key(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META, arrow);
        Self {
            panel_line: MenuItem::new((t.panel_line)(t.panel_searching), false, None),
            fleet_line: MenuItem::new(t.machines_connecting, false, None),
            panels: Submenu::new(t.panel_used, true),
            panel_items: Vec::new(),
            panels_made: Vec::new(),
            shown: None,
            desktop: Submenu::new(t.desktop, true),
            desktop_items: Vec::new(),
            desktop_made: (Vec::new(), String::new()),
            previous_desktop: MenuItem::new(with_keys(t.previous_desktop, "←"), true, arrow(Code::ArrowLeft)),
            next_desktop: MenuItem::new(with_keys(t.next_desktop, "→"), true, arrow(Code::ArrowRight)),
            // A new desktop opens in the editor.
            new_desktop: MenuItem::new(t.new_desktop, true, None),
            window: CheckMenuItem::new(t.floating_window, true, false, None),
            edit_layout: MenuItem::new(t.edit_layout, true, None),
            settings: MenuItem::new(t.settings, true, key(Modifiers::META, Code::Comma)),
            about: MenuItem::new(format!("FleetStrip {}", env!("CARGO_PKG_VERSION")), false, None),
            quit: MenuItem::new(t.quit, true, key(Modifiers::META, Code::KeyQ)),
        }
    }

    fn menu(&self) -> Menu {
        let menu = Menu::new();
        let _ = menu.append_items(&[
            &self.panel_line,
            &self.fleet_line,
            &self.about,
            &PredefinedMenuItem::separator(),
            &self.desktop,
            &self.previous_desktop,
            &self.next_desktop,
            &self.window,
            &self.edit_layout,
            &PredefinedMenuItem::separator(),
            &self.settings,
            &PredefinedMenuItem::separator(),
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
        self.panels.set_text(t.panel_used);
        self.desktop.set_text(t.desktop);
        self.previous_desktop.set_text(with_keys(t.previous_desktop, "←"));
        self.next_desktop.set_text(with_keys(t.next_desktop, "→"));
        self.new_desktop.set_text(t.new_desktop);
        self.window.set_text(t.floating_window);
        self.settings.set_text(t.settings);
        self.quit.set_text(t.quit);
    }

    /// Brings the menu up to date with `s`, touching only the items that change:
    /// an open menu lays itself out again for each item changed.
    fn show(&mut self, s: &Status, menu: &Menu) {
        let t = s.lang.strings();
        let before = self.shown.replace(s.clone());
        let changed = |same: fn(&Status, &Status) -> bool| before.as_ref().is_none_or(|b| !same(b, s));
        if changed(|a, b| a.desktops == b.desktops && a.desktop == b.desktop && a.showing == b.showing && a.lang == b.lang) {
            self.show_desktops(s, t);
        }
        if changed(|a, b| a.panel == b.panel && a.panel_identity == b.panel_identity && a.lang == b.lang) {
            // The settings window has it in full.
            let info = engine::panel_info(t, &s.panel, s.panel_identity.as_ref()).join(" · ");
            self.panel_line.set_text(shorten(&(t.panel_line)(&info), MENU_LINE));
        }
        if changed(|a, b| a.panels == b.panels && a.panel_id == b.panel_id) {
            self.show_panels(s, menu);
        }
        if changed(|a, b| a.window.show == b.window.show) {
            self.window.set_checked(s.window.show != WindowKind::Off);
        }
        if changed(|a, b| a.fleet == b.fleet && a.lang == b.lang) {
            self.fleet_line.set_text(match s.fleet {
                Some((online, total)) => (t.machines_online)(online, total),
                None => t.machines_connecting.to_string(),
            });
        }
    }

    /// The panels to choose from, the one in use checked; none where there is no choice.
    fn show_panels(&mut self, s: &Status, menu: &Menu) {
        if self.panels_made != s.panels {
            while self.panels.remove_at(0).is_some() {}
            self.panel_items = s.panels.iter().map(|(id, name)| (CheckMenuItem::new(name, true, false, None), id.clone())).collect();
            for (item, _) in &self.panel_items {
                let _ = self.panels.append(item);
            }
            let (was, is) = (self.panels_made.len() > 1, s.panels.len() > 1);
            if is && !was {
                let _ = menu.insert(&self.panels, PANELS_AT);
            } else if was && !is {
                let _ = menu.remove(&self.panels);
            }
            self.panels_made.clone_from(&s.panels);
        }
        self.check_panel(s.panel_id.as_deref());
    }

    fn check_panel(&self, id: Option<&str>) {
        for (item, own) in &self.panel_items {
            item.set_checked(Some(own.as_str()) == id);
        }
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
            let _ = self.desktop.append_items(&[&PredefinedMenuItem::separator(), &self.new_desktop]);
            if !wanted.1.is_empty() {
                let _ = self.desktop.append_items(&[&PredefinedMenuItem::separator(), &MenuItem::new(&wanted.1, false, None)]);
            }
            self.desktop_made = wanted;
        }
        self.check_desktop(s.desktop);
        self.previous_desktop.set_enabled(s.desktops.len() > 1);
        self.next_desktop.set_enabled(s.desktops.len() > 1);
    }

    fn check_desktop(&self, index: usize) {
        for (i, item) in self.desktop_items.iter().enumerate() {
            item.set_checked(i == index);
        }
    }

    fn desktop_for(&self, id: &MenuId) -> Option<usize> {
        self.desktop_items.iter().position(|i| i.id() == id)
    }
}

/// What a choice in the editing menu does.
#[derive(Clone, Debug)]
enum Action {
    /// Opens the gallery, for widgets to be added near this cell.
    Gallery([u8; 2]),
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
    /// Fits the picture's layout from another panel's, and has it follow that.
    Follow,
    /// Puts the picture back to a built-in layout, or empties it.
    Reset(Option<Preset>),
    Done,
}

/// Where in the menu the panels come: first under the lines on what is connected and the line after them.
const PANELS_AT: usize = 4;

/// How long the menu's line on the panel gets, in columns: it would make the whole menu as wide as itself.
const MENU_LINE: usize = 40;

/// The columns a line takes, a Chinese character two.
fn columns(line: &str) -> usize {
    line.chars().map(|c| if c >= '\u{2E80}' { 2 } else { 1 }).sum()
}

/// `line` in at most `most` columns, with an ellipsis for what is left out: cut
/// between two of its parts if that keeps half of it, and anywhere otherwise.
fn shorten(line: &str, most: usize) -> String {
    if columns(line) <= most {
        return line.to_string();
    }
    let fits = |end: &usize| columns(&line[..*end]) < most;
    let between = line.match_indices(" · ").map(|(i, _)| i).filter(fits).last().filter(|&i| columns(&line[..i]) >= most / 2);
    let end = between.or_else(|| line.char_indices().map(|(i, _)| i).filter(fits).last()).unwrap_or(0);
    format!("{}…", line[..end].trim_end())
}

/// Asks for a font not listed by its family name, until one installed is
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
    let home = config::home();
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
    /// How the gallery's previews look.
    look: Look,
    /// The cell a widget clicked in the gallery goes near.
    near: [u8; 2],
}

impl Editing {
    /// What the gallery shows for this.
    fn gallery(&self, lang: Lang) -> gallery::Shown {
        gallery::Shown { lang, board: self.editor.board, fraction: self.fraction, look: self.look.clone() }
    }
}

/// The menu of the button that resizes the floating window, and the size each
/// item is for: the sizes in percent, each with whether it is offered and
/// whether it is the one shown.
fn size_menu(sizes: &[(u32, bool, bool)]) -> (Menu, Vec<(MenuId, u32)>) {
    let menu = Menu::new();
    let mut items = Vec::new();
    for &(percent, offered, shown) in sizes {
        let i = CheckMenuItem::new(format!("{percent}%"), offered, shown, None);
        let _ = menu.append(&i);
        items.push((i.id().clone(), percent));
    }
    (menu, items)
}

/// The menu for a right-click on the layout being edited: on a widget, its
/// size, options and removal; on a free cell, the gallery of widgets; then the
/// desktops, which picture to edit, and putting it back.
fn edit_menu(t: &Strings, e: &Editor, target: Target, units: &[String], desktops: &[Desktop], pictures: &[(Board, (u32, u32))]) -> (Menu, Vec<(MenuId, Action)>) {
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
            let _ = menu.append(&item(&format!("{}…", t.add_widget), true, Action::Gallery(cell)));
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
        &item(t.rename_desktop, desktops.get(here).is_some_and(|d| !d.builtin), Action::RenameDesktop),
        &item(t.delete_desktop, desktop::deletable(desktops, here), Action::DeleteDesktop),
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
    for &(b, size) in pictures {
        let _ = boards.append(&check(&(t.board_name)(b, size), true, b == e.board, Action::Board(b)));
    }
    let reset = Submenu::new(t.reset_layout, true);
    if let Some((desk, from)) = desktops.get(here).and_then(|d| Some((d, d.source(e.board)?))) {
        // One known by its grid only goes by the panel that has it.
        let size = pictures.iter().find(|(b, _)| b.grid() == from.grid()).map_or(from.size(), |(_, size)| *size);
        let _ = reset.append(&check(&(t.follow_layout)(size), true, !desk.has_own(e.board), Action::Follow));
        let _ = reset.append(&PredefinedMenuItem::separator());
    }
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

/// Runs the app. On Linux GTK is started, and `running` hears the other FleetStrips.
pub fn run(#[cfg(target_os = "linux")] mut running: Running) -> ! {
    #[cfg(unix)]
    let held = signals::hold();
    #[cfg(windows)]
    let Some(running) = platform::windows::quit::only_one() else {
        eprintln!("FleetStrip is running already");
        std::process::exit(1)
    };
    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    #[cfg(windows)]
    {
        use tao::platform::windows::EventLoopBuilderExtWindows;
        builder.with_msg_hook(platform::windows::settings_window::seen_to);
    }
    #[allow(unused_mut)]
    let mut event_loop = builder.build();
    #[cfg(unix)]
    {
        let proxy = event_loop.create_proxy();
        std::thread::spawn(move || {
            if signals::wait(&held) {
                let _ = proxy.send_event(UserEvent::Quit);
                // A dialog that is open keeps the event loop from hearing of it.
                #[cfg(target_os = "linux")]
                {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    shell::end(0);
                }
            }
        });
    }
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
    let chosen = event_loop.create_proxy();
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
    #[cfg(windows)]
    {
        let proxy = event_loop.create_proxy();
        let stop = engine.as_ref().map(Engine::stopper);
        platform::windows::quit::when_asked(running, move || {
            let _ = proxy.send_event(UserEvent::Quit);
            // `taskkill` without /F closes the window the event loop hears by, and it hears of nothing any more.
            std::thread::sleep(std::time::Duration::from_secs(1));
            if let Some(stop) = stop {
                stop();
            }
            std::process::exit(0)
        });
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(e) = &engine {
            shell::when_ended(e.stopper());
        }
        let proxy = event_loop.create_proxy();
        running.listen(move |asked| {
            let _ = match asked {
                // It is on one.
                Asked::Move(_) => Ok(()),
                Asked::Show(_) => proxy.send_event(UserEvent::Again),
                Asked::Quit => proxy.send_event(UserEvent::Quit),
            };
        });
    }
    let proxy = event_loop.create_proxy();
    let mut window = platform::FloatingWindow::new(move |e| {
        let _ = proxy.send_event(UserEvent::Window(e));
    });
    let proxy = event_loop.create_proxy();
    let mut gallery_window = platform::GalleryWindow::new(move |e| {
        let _ = proxy.send_event(UserEvent::Gallery(e));
    });
    let proxy = event_loop.create_proxy();
    let mut settings_window = platform::SettingsWindow::new(move |c| {
        let _ = proxy.send_event(UserEvent::Setting(c));
    });
    let proxy = event_loop.create_proxy();
    let shortcuts = platform::DesktopShortcuts::new(move |by| {
        let _ = proxy.send_event(UserEvent::Step(by));
    });
    let awake = platform::keep_awake();

    let settings = config::Store::open().current;
    let mut lang = settings.language.resolve();
    window.set_language(lang.strings());
    if settings.claude.notify || settings.codex.notify {
        platform::ask_to_notify();
    }
    let mut items = Items::new(lang.strings());
    let menu = items.menu();
    let mut tray: Option<TrayIcon> = None;
    let mut shown_ok: Option<bool> = None;
    let mut status: Option<Status> = None;
    let mut editing: Option<Editing> = None;
    // The menu last opened from the button that resizes the window.
    let mut sizes: Option<(Menu, Vec<(MenuId, u32)>)> = None;
    // How often the window changed its size itself.
    let mut resizes = 0;
    event_loop.run(move |event, _, control_flow| {
        // Awake when the widgets in the way of one being dragged are due to make way.
        *control_flow = match editing.as_ref().and_then(|ed| ed.editor.due()) {
            Some(due) => ControlFlow::WaitUntil(due),
            None => ControlFlow::Wait,
        };
        let _keep = (&awake, &shortcuts);
        match event {
            Event::NewEvents(StartCause::Init) => {
                // On macOS the icon may only be created once the event loop runs.
                let mut b = TrayIconBuilder::new().with_menu(Box::new(menu.clone())).with_tooltip("FleetStrip");
                if let Some(i) = tray_icon(false) {
                    #[cfg(target_os = "macos")]
                    let with = b.with_icon_templated(i);
                    #[cfg(not(target_os = "macos"))]
                    let with = b.with_icon(i);
                    b = with;
                }
                tray = b.build().ok();
                platform::edit_keys();
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                if let (Some(eng), Some(ed)) = (&engine, editing.as_mut()) {
                    if ed.editor.tick(std::time::Instant::now()) {
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                    }
                }
            }
            Event::UserEvent(UserEvent::Status(s)) => {
                if s.lang != lang {
                    lang = s.lang;
                    items.relabel(lang.strings(), editing.is_some());
                    window.set_language(lang.strings());
                }
                items.show(&s, &menu);
                settings_window.show(&s);
                // From before the window's last change of size, it would undo that; one that has it follows.
                if s.window_resize == resizes {
                    window.apply(&s.window, s.strip.size());
                }
                let ok = s.panel == PanelState::Connected;
                if shown_ok != Some(ok) {
                    if let Some(t) = &tray {
                        #[cfg(target_os = "macos")]
                        let _ = t.set_icon_templated(tray_icon(ok));
                        #[cfg(not(target_os = "macos"))]
                        let _ = t.set_icon(tray_icon(ok));
                    }
                    shown_ok = Some(ok);
                }
                status = Some(s);
            }
            Event::UserEvent(UserEvent::Frame(f)) => {
                // Each change to the layout, and each second, comes with a picture: the gallery keeps up with them.
                if let Some(ed) = editing.as_mut() {
                    ed.look.mode = f.theme.mode;
                    if let Some(s) = &status {
                        ed.look.font.clone_from(&s.font);
                    }
                    gallery_window.follow(&ed.gallery(lang));
                }
                window.show_picture(f.rgba, f.width, f.height, f.theme);
            }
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
            Event::UserEvent(UserEvent::Window(floating::Event::Close)) => {
                let Some(eng) = &engine else { return };
                if editing.is_some() {
                    stop_editing(&mut editing, eng, &mut window, &mut gallery_window, &items, lang.strings());
                } else {
                    // Off, as from the menu: it comes back as it was.
                    eng.set_window(WindowKind::Off);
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
                        let pictures = status.as_ref().map(|s| s.boards.clone()).unwrap_or_default();
                        ed.menu = Some(edit_menu(lang.strings(), &ed.editor, target, &units, &ed.desktops, &pictures));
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
                                // On no widget: the window moves with the mouse instead.
                                if !ed.editor.press(x, y) {
                                    window.move_with_mouse();
                                }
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
                    (floating::Event::Hover(over), _) => window.hover(over),
                    (floating::Event::Resize(percent), None) => {
                        if window.resize(percent) {
                            resizes += 1;
                            eng.window_resized(percent, resizes);
                        }
                    }
                    (floating::Event::Resize(percent), Some(ed)) => {
                        if let Some(fraction) = window.resize_edited(percent) {
                            ed.fraction = fraction;
                            eng.set_window_edit_size(percent);
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        }
                    }
                    (floating::Event::Sizes, _) => {
                        let menu = sizes.insert(size_menu(&window.sizes()));
                        show_menu_at(&menu.0, &window);
                        window.find_mouse();
                    }
                    (floating::Event::Add, Some(ed)) => {
                        if gallery_window.is_open() {
                            gallery_window.close();
                        } else {
                            open_gallery(ed, [0, 0], lang, &window, &mut gallery_window);
                        }
                    }
                    (floating::Event::Add, None) => {}
                    (floating::Event::Close, _) => {}
                }
            }
            Event::UserEvent(UserEvent::Gallery(e)) => {
                let (Some(eng), Some(ed)) = (&engine, editing.as_mut()) else { return };
                let t = lang.strings();
                let units = status.as_ref().map_or(&[][..], |s| &s.units);
                match e {
                    gallery::Event::Carry(kind, size, points) => {
                        let middle = points.and_then(|(mouse, middle)| window.picture_point(mouse, middle)).map(|p| at(&ed.editor, p));
                        if ed.editor.carry(kind, size, middle) {
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        }
                    }
                    gallery::Event::Drop => {
                        if ed.editor.release() {
                            gallery_window.say(None);
                            added(t, ed, eng, units);
                        }
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                    }
                    gallery::Event::Add(kind, size) => {
                        if ed.editor.add(kind, size, ed.near) {
                            gallery_window.say(None);
                            added(t, ed, eng, units);
                            eng.edit(Some((ed.editor.view(), ed.fraction)));
                        } else {
                            gallery_window.say(Some(t.gallery_no_room));
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::Setting(change)) => {
                let (Some(eng), Some(s)) = (&engine, &status) else { return };
                match change {
                    // The floating window and the gallery are above all others, but not above the settings.
                    Change::Front(front) => {
                        let over = settings_window.number().filter(|_| front);
                        window.stay_under(over);
                        gallery_window.stay_under(over);
                    }
                    change => change_setting(change, eng, s, editing.as_mut(), &mut settings_window),
                }
            }
            Event::UserEvent(UserEvent::Step(by)) => {
                if let Some(eng) = &engine {
                    step_desktop(by, eng, editing.as_mut());
                }
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(eng) = &engine else { return };
                // A size chosen is as good as the corner dragged to it.
                if let Some(&(_, percent)) = sizes.iter().flat_map(|(_, items)| items).find(|(id, _)| *id == e.id) {
                    let _ = chosen.send_event(UserEvent::Window(floating::Event::Resize(percent)));
                    return;
                }
                let action = editing
                    .as_ref()
                    .and_then(|ed| ed.menu.as_ref())
                    .and_then(|(_, actions)| actions.iter().find(|(id, _)| *id == e.id))
                    .map(|(_, a)| a.clone());
                if let Some(action) = action {
                    let t = lang.strings();
                    let Some(ed) = editing.as_mut() else { return };
                    let changed = match action {
                        Action::Gallery(cell) => {
                            open_gallery(ed, cell, lang, &window, &mut gallery_window);
                            false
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
                                open_gallery(ed, [0, 0], lang, &window, &mut gallery_window);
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
                            if desktop::deletable(&ed.desktops, here) && platform::confirm(&title, t.delete_desktop_message, t.delete, t.cancel) {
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
                        Action::Follow => {
                            let (here, board) = (ed.editor.desktop, ed.editor.board);
                            ed.desktops[here].set(board, None);
                            edit_desktop(ed, eng, here);
                            false
                        }
                        Action::Reset(to) => {
                            ed.editor.reset(to);
                            ed.desktops[ed.editor.desktop].reset(ed.editor.board, to);
                            eng.set_desktops(ed.desktops.clone(), ed.editor.desktop);
                            false
                        }
                        Action::Done => {
                            stop_editing(&mut editing, eng, &mut window, &mut gallery_window, &items, t);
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
                        stop_editing(&mut editing, eng, &mut window, &mut gallery_window, &items, t);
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
                        open_gallery(ed, [0, 0], lang, &window, &mut gallery_window);
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                    }
                    return;
                }
                if let Some((_, id)) = items.panel_items.iter().find(|(i, _)| *i.id() == e.id) {
                    // A check item checks itself when chosen, even when it was already.
                    items.check_panel(Some(id));
                    eng.use_panel(id.clone());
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
                if e.id == items.previous_desktop.id() || e.id == items.next_desktop.id() {
                    step_desktop(if e.id == items.next_desktop.id() { 1 } else { -1 }, eng, editing.as_mut());
                    return;
                }
                if e.id == items.window.id() {
                    if let Some(s) = &status {
                        eng.set_window(s.window.toggled());
                    }
                } else if e.id == items.settings.id() {
                    if let Some(s) = &status {
                        settings_window.open(s);
                    }
                } else if e.id == items.quit.id() {
                    if let Some(mut eng) = engine.take() {
                        eng.stop();
                    }
                    tray = None;
                    leave(control_flow);
                }
            }
            #[cfg(target_os = "linux")]
            Event::UserEvent(UserEvent::Again) => {
                if let Some(s) = &status {
                    settings_window.open(s);
                }
            }
            Event::UserEvent(UserEvent::Quit) => {
                if let Some(mut eng) = engine.take() {
                    eng.stop();
                }
                tray = None;
                leave(control_flow);
            }
            // Quit some other way, as by the system when logging out: the
            // engine lets the panel have the rest of a picture it is sending.
            Event::LoopDestroyed => {
                if let Some(mut eng) = engine.take() {
                    eng.stop();
                }
            }
            // Linux has no others.
            #[allow(unreachable_patterns)]
            _ => {}
        }
    })
}

/// Ends the program, the engine stopped and the icon gone.
fn leave(control_flow: &mut ControlFlow) {
    *control_flow = ControlFlow::Exit;
    // Started where there is no desktop to see, as over SSH, the event loop never comes to its end on Windows.
    #[cfg(windows)]
    std::process::exit(0)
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
        Change::Panel(id) => eng.use_panel(id),
        Change::Orientation(o) => eng.set_orientation(o),
        Change::Rotate(on) => eng.set_rotate(on),
        Change::Calibrate => eng.calibrate(15),
        Change::Front(_) => {}
        Change::Window(kind) => eng.set_window(kind),
        Change::WindowSize(percent) => eng.set_window_size(percent),
        Change::WindowOpacity(percent) => eng.set_window_opacity(percent),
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
        Change::RenameDesktop(i, name) => match editing {
            Some(ed) => {
                if desktop::rename(&mut ed.desktops, i, &name) {
                    keep(eng, ed);
                }
            }
            None => eng.rename_desktop(i, name),
        },
        Change::MoveDesktop(i, by) => match editing {
            Some(ed) => {
                // The desktop edited stays the one edited, wherever it goes.
                let edited = ed.desktops[ed.editor.desktop].name.clone();
                desktop::shift(&mut ed.desktops, i, by);
                ed.editor.desktop = desktop::find(&ed.desktops, &edited);
                keep(eng, ed);
            }
            None => eng.move_desktop(i, by),
        },
        Change::DeleteDesktop(i) => {
            let t = s.lang.strings();
            let Some(name) = s.desktops.get(i) else { return };
            if s.builtin.get(i) != Some(&false) || !platform::confirm(&(t.delete_desktop_title)(name), t.delete_desktop_message, t.delete, t.cancel) {
                return;
            }
            match editing {
                Some(ed) if desktop::deletable(&ed.desktops, i) => {
                    // The desktop edited stays the one edited, unless it is the one deleted.
                    let (here, edited) = (ed.editor.desktop, ed.desktops[ed.editor.desktop].name.clone());
                    let next = desktop::remove(&mut ed.desktops, i);
                    if i == here {
                        edit_desktop(ed, eng, next);
                        eng.edit(Some((ed.editor.view(), ed.fraction)));
                    } else {
                        ed.editor.desktop = desktop::find(&ed.desktops, &edited);
                        keep(eng, ed);
                    }
                }
                Some(_) => {}
                None => eng.delete_desktop(i),
            }
        }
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
/// One not changed stays none of the user's own, and goes on following another.
fn keep(eng: &Engine, ed: &mut Editing) {
    let here = ed.editor.desktop;
    if ed.desktops[here].get(ed.editor.board) != ed.editor.items {
        ed.desktops[here].set(ed.editor.board, Some(ed.editor.items.clone()));
    }
    eng.set_desktops(ed.desktops.clone(), here);
}

/// Edits the desktop at `index`, which becomes the one chosen, on the same picture.
fn edit_desktop(ed: &mut Editing, eng: &Engine, index: usize) {
    let index = index.min(ed.desktops.len().saturating_sub(1));
    let board = ed.editor.board;
    ed.editor = Editor::new(board, index, ed.desktops.get(index).map(|d| d.get(board)).unwrap_or_default());
    eng.set_desktops(ed.desktops.clone(), index);
}

/// Goes to the next desktop (1) or the one before (-1): the one edited, or the one shown.
fn step_desktop(by: i32, eng: &Engine, editing: Option<&mut Editing>) {
    match editing {
        Some(ed) => {
            let n = ed.desktops.len() as i64;
            edit_desktop(ed, eng, (ed.editor.desktop as i64 + by as i64).rem_euclid(n) as usize);
            eng.edit(Some((ed.editor.view(), ed.fraction)));
        }
        None => eng.switch(Move::By(by)),
    }
}

/// Starts editing the desktop chosen, also while its fallback is shown, on the
/// picture the panel or the window shows.
fn start_editing(status: Option<&Status>, window: &mut platform::FloatingWindow, eng: &Engine) -> Editing {
    let board = match status {
        Some(s) if s.window.show == WindowKind::Square => Board::Square,
        Some(s) => s.board,
        None => Board::Strip,
    };
    let settings = config::Store::open().current;
    let desktops = settings.desktops();
    let here = desktop::find(&desktops, &settings.current_desktop);
    let editor = Editor::new(board, here, desktops[here].get(board));
    let fraction = window.edit(Some(board.size()));
    eng.edit(Some((editor.view(), fraction)));
    let look = Look {
        mode: settings.appearance.resolve(platform::system_dark),
        fahrenheit: settings.weather.unit.fahrenheit(),
        red_rises: settings.stocks.rising.red(settings.language.resolve()),
        font: settings.font,
    };
    Editing { editor, fraction, desktops, menu: None, look, near: [0, 0] }
}

/// Opens the gallery beside the layout being edited; widgets clicked in it go near the cell `near`.
fn open_gallery(ed: &mut Editing, near: [u8; 2], lang: Lang, window: &platform::FloatingWindow, gallery: &mut platform::GalleryWindow) {
    ed.near = near;
    if let Some(beside) = window.frame() {
        gallery.open(&ed.gallery(lang), beside);
    }
}

/// A widget came from the gallery, the layout's last: it is kept, and one that
/// needs to be told what to show gets that. A machine's shows the first of
/// `units` that no other does; one for pictures asks which.
fn added(t: &Strings, ed: &mut Editing, eng: &Engine, units: &[String]) {
    let Some(last) = ed.editor.items.len().checked_sub(1) else { return };
    let kind = ed.editor.items[last].widget.kind();
    if kind == Kind::Machine {
        let shown = |u: &str| ed.editor.items.iter().any(|p| matches!(&p.widget, Widget::Machine { name } if name.eq_ignore_ascii_case(u)));
        if let Some(name) = units.iter().find(|u| !shown(u)).cloned() {
            ed.editor.set_widget(last, Widget::Machine { name });
        }
    }
    keep(eng, ed);
    if kind == Kind::Media {
        // It is there already while the dialog asks.
        eng.edit(Some((ed.editor.view(), ed.fraction)));
        if choose_media(t, ed, last) {
            keep(eng, ed);
        }
    }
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

fn stop_editing(
    editing: &mut Option<Editing>,
    eng: &Engine,
    window: &mut platform::FloatingWindow,
    gallery: &mut platform::GalleryWindow,
    items: &Items,
    t: &Strings,
) {
    *editing = None;
    gallery.close();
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
    #[cfg(not(target_os = "linux"))]
    use tray_icon::menu::ContextMenu;
    let Some(view) = window.view() else { return };
    // SAFETY: the view belongs to the window, which stays open while the menu is up.
    #[cfg(target_os = "macos")]
    unsafe {
        menu.show_context_menu_for_nsview(view, None)
    };
    #[cfg(windows)]
    platform::windows::floating::with_menu(view, |window| {
        // SAFETY: as above.
        unsafe { menu.show_context_menu_for_hwnd(window, None) };
    });
    #[cfg(target_os = "linux")]
    {
        let _ = view;
        menu.pop_up();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::PanelError;
    use crate::panel::models::{Identity, Wire};

    #[test]
    fn the_panel_line_is_cut_where_it_gets_long() {
        let of = |wire, model, kind| Identity::of(wire, model, kind, Some("0A1B2C3D".into()), None).unwrap();
        let id = of(Wire::Ly, 69, 2);
        let line = |lang: Lang, panel: PanelState, id: &Identity| {
            let t = lang.strings();
            (t.panel_line)(&engine::panel_info(t, &panel, Some(id)).join(" · "))
        };
        let full = line(Lang::En, PanelState::Connected, &id);
        assert_eq!(full, "Panel: connected · Trofeo Vision 11.3\" · S/N 0A1B2C3D");
        assert_eq!(shorten(&full, MENU_LINE), "Panel: connected · Trofeo Vision 11.3\"…");
        assert_eq!(shorten(&line(Lang::ZhHans, PanelState::Connected, &id), MENU_LINE), "屏幕：已连接 · Trofeo Vision 11.3\"…");
        // One without a name of its own goes by its size; and a panel not connected has no name.
        let other = of(Wire::Bulk, 9, 0);
        assert_eq!(shorten(&line(Lang::En, PanelState::Connected, &other), MENU_LINE), "Panel: connected · LCD 854 × 480…");
        assert_eq!(shorten(&line(Lang::En, PanelState::Searching, &id), MENU_LINE), "Panel: not found, check the USB cable");
        // One long part is cut inside.
        let busy = shorten(&line(Lang::ZhHans, PanelState::Problem(PanelError::Busy), &id), MENU_LINE);
        assert_eq!(busy, "屏幕：被其他程序占用（请先退出其他屏幕…");
        assert!(columns(&busy) <= MENU_LINE);
        assert_eq!(shorten("a · bcdefghijklmnop", 10), "a · bcdef…");
    }
}
