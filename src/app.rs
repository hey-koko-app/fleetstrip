//! The menu bar app: an icon with a menu, the floating window, and the engine behind them.

use crate::config::{self, Appearance, FleetSource, Language, Orientation, WindowKind, WindowSettings};
use crate::engine::{Engine, Frame, PanelState, Status};
use crate::i18n::{Lang, Strings};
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
    window: Submenu,
    window_kinds: Vec<(WindowKind, CheckMenuItem)>,
    window_sizes: Vec<(u32, CheckMenuItem)>,
    appearance: Submenu,
    appearances: Vec<(Appearance, CheckMenuItem)>,
    language: Submenu,
    languages: Vec<(Language, CheckMenuItem)>,
    settings: MenuItem,
    login: CheckMenuItem,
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
            fleet_line: MenuItem::new(t.fleet_connecting, false, None),
            calibrate: MenuItem::new(t.show_calibration, true, None),
            orientation: Submenu::new(t.orientation, true),
            orientations: vec![
                (Orientation::Horizontal, CheckMenuItem::new(t.horizontal, true, false, None)),
                (Orientation::Vertical, CheckMenuItem::new(t.vertical, true, false, None)),
            ],
            rotate: CheckMenuItem::new(t.rotate, true, false, None),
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
            appearance: Submenu::new(t.appearance, true),
            appearances: vec![
                (Appearance::Auto, CheckMenuItem::new(t.match_system, true, false, None)),
                (Appearance::Light, CheckMenuItem::new(t.light, true, false, None)),
                (Appearance::Dark, CheckMenuItem::new(t.dark, true, false, None)),
            ],
            language: Submenu::new(t.language, true),
            languages,
            settings: MenuItem::new(t.edit_settings, true, None),
            login: CheckMenuItem::new(
                t.start_at_login,
                login_state != LoginItem::Unavailable,
                login_state == LoginItem::On,
                None,
            ),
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
        let _ = self.language.append(&self.languages[0].1);
        let _ = self.language.append(&PredefinedMenuItem::separator());
        for (_, item) in &self.languages[1..] {
            let _ = self.language.append(item);
        }
        for (_, item) in &self.window_kinds {
            let _ = self.window.append(item);
        }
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
        if floating::SUPPORTED {
            let _ = menu.append(&self.window);
        }
        let _ = menu.append_items(&[
            &self.appearance,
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
    fn relabel(&self, t: &Strings) {
        self.calibrate.set_text(t.show_calibration);
        self.orientation.set_text(t.orientation);
        for (o, item) in &self.orientations {
            item.set_text(match o {
                Orientation::Horizontal => t.horizontal,
                Orientation::Vertical => t.vertical,
            });
        }
        self.rotate.set_text(t.rotate);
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
        self.language.set_text(t.language);
        self.languages[0].1.set_text(t.match_system);
        self.settings.set_text(t.edit_settings);
        self.login.set_text(t.start_at_login);
        self.quit.set_text(t.quit);
    }

    fn show(&self, s: &Status) {
        let t = s.lang.strings();
        self.panel_line.set_text(match &s.panel {
            PanelState::Connected => t.panel_connected.to_string(),
            PanelState::Searching => t.panel_searching.to_string(),
            PanelState::Problem(e) => (t.panel_problem)(&e.localized(t)),
        });
        self.fleet_line.set_text(match (s.source, s.fleet) {
            (FleetSource::Off, _) => t.fleet_off.to_string(),
            (FleetSource::SparkDash, Some((online, total))) => (t.fleet_online)(online, total),
            (FleetSource::SparkDash, None) => t.fleet_not_running.to_string(),
            (FleetSource::Machines, Some((online, total))) => (t.machines_online)(online, total),
            (FleetSource::Machines, None) => t.machines_connecting.to_string(),
        });
        for (o, item) in &self.orientations {
            item.set_checked(*o == s.orientation);
        }
        self.rotate.set_checked(s.rotate_180);
        self.check_window(s.window.show, (s.window.fraction() * 100.0).round() as u32);
        for (a, item) in &self.appearances {
            item.set_checked(*a == s.appearance);
        }
        for (l, item) in &self.languages {
            item.set_checked(*l == s.language);
        }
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
    let mut engine = Some(Engine::start(
        move |s| {
            let _ = proxy.send_event(UserEvent::Status(s));
        },
        move |f| {
            let _ = frames.send_event(UserEvent::Frame(f));
        },
    ));
    let proxy = event_loop.create_proxy();
    let mut window = platform::FloatingWindow::new(move |e| {
        let _ = proxy.send_event(UserEvent::Window(e));
    });
    let awake = platform::keep_awake();

    let mut lang = config::Store::open().current.language.resolve();
    let items = Items::new(lang.strings());
    let menu = items.menu();
    let mut tray: Option<TrayIcon> = None;
    let mut shown_ok: Option<bool> = None;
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
                    items.relabel(lang.strings());
                }
                items.show(&s);
                window.apply(&s.window);
                let ok = s.panel == PanelState::Connected;
                if shown_ok != Some(ok) {
                    if let Some(t) = &tray {
                        let _ = t.set_icon_templated(tray_icon(ok));
                    }
                    shown_ok = Some(ok);
                }
            }
            Event::UserEvent(UserEvent::Frame(f)) => window.show_picture(f.rgba, f.width, f.height, f.outline),
            Event::UserEvent(UserEvent::Window(e)) => {
                let Some(eng) = &engine else { return };
                match e {
                    floating::Event::Moved(position) => eng.window_moved(position),
                    floating::Event::Backing(scale) => eng.set_backing_scale(scale),
                    floating::Event::Menu => show_menu_at(&menu, &window),
                }
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(eng) = &engine else { return };
                if e.id == items.calibrate.id() {
                    eng.calibrate(15);
                } else if let Some(o) = items.orientation_for(&e.id) {
                    for (other, item) in &items.orientations {
                        item.set_checked(*other == o);
                    }
                    eng.set_orientation(o);
                } else if e.id == items.rotate.id() {
                    eng.set_rotate(items.rotate.is_checked());
                } else if let Some(a) = items.appearance_for(&e.id) {
                    for (other, item) in &items.appearances {
                        item.set_checked(*other == a);
                    }
                    eng.set_appearance(a);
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
                    if let Some(p) = config::path() {
                        platform::open_for_editing(&p);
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
