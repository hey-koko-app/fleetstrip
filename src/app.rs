//! The menu bar app: an icon with a menu, and the engine behind it.

use crate::config::{self, Appearance, FleetSource, Language};
use crate::engine::{Engine, PanelState, Status};
use crate::i18n::{Lang, Strings};
use crate::{icon, platform};
use platform::LoginItem;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
}

fn tray_icon(ok: bool) -> Option<Icon> {
    let (rgba, w, h) = icon::tray(ok);
    Icon::from_rgba(rgba, w, h).ok()
}

struct Items {
    panel_line: MenuItem,
    fleet_line: MenuItem,
    calibrate: MenuItem,
    rotate: CheckMenuItem,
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
            rotate: CheckMenuItem::new(t.rotate, true, false, None),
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
        for (_, item) in &self.appearances {
            let _ = self.appearance.append(item);
        }
        let _ = self.language.append(&self.languages[0].1);
        let _ = self.language.append(&PredefinedMenuItem::separator());
        for (_, item) in &self.languages[1..] {
            let _ = self.language.append(item);
        }
        let _ = menu.append_items(&[
            &self.panel_line,
            &self.fleet_line,
            &PredefinedMenuItem::separator(),
            &self.calibrate,
            &self.rotate,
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
        self.rotate.set_text(t.rotate);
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
        self.rotate.set_checked(s.rotate_180);
        for (a, item) in &self.appearances {
            item.set_checked(*a == s.appearance);
        }
        for (l, item) in &self.languages {
            item.set_checked(*l == s.language);
        }
    }

    fn appearance_for(&self, id: &MenuId) -> Option<Appearance> {
        self.appearances.iter().find(|(_, i)| i.id() == id).map(|(a, _)| *a)
    }

    fn language_for(&self, id: &MenuId) -> Option<Language> {
        self.languages.iter().find(|(_, i)| i.id() == id).map(|(l, _)| *l)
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
    let mut engine = Some(Engine::start(move |s| {
        let _ = proxy.send_event(UserEvent::Status(s));
    }));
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
                let ok = s.panel == PanelState::Connected;
                if shown_ok != Some(ok) {
                    if let Some(t) = &tray {
                        let _ = t.set_icon_templated(tray_icon(ok));
                    }
                    shown_ok = Some(ok);
                }
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let Some(eng) = &engine else { return };
                if e.id == items.calibrate.id() {
                    eng.calibrate(15);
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
