//! The settings window on Linux: a tab per subject, each a form of GTK's own
//! controls, which work with the keyboard and screen readers as anywhere else.
//! It is made when first opened, follows the settings while it is open, and is
//! made again in another language.

use super::fonts::{chinese_in_use, latin_in_use};
use super::gtk::{self, Object};
use crate::config::{Appearance, BRIGHTNESS_MIN, Language, Orientation, ReplySettings, WindowKind, WindowSettings};
use crate::engine::Status;
use crate::i18n::{Lang, Strings};
use crate::platform::{self, LoginItem};
use crate::settings_window::{BRIGHTNESS_STEP, Change, Script, font_items, panel_items, panel_text, rotation_items, snap};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_int};
use std::ptr::null_mut;
use std::rc::Rc;

/// Room round the tabs and round each form, and between its lines and columns, in points.
const EDGE: u32 = 10;
const MARGIN: u32 = 18;
const LINES: u32 = 10;
const COLUMNS: u32 = 14;
/// How wide the controls are, and how high the list of desktops is.
const CONTROL: c_int = 260;
const LIST: c_int = 190;
/// About how many characters wide a line of a note gets.
const NOTE: c_int = 46;
/// GDK_KEY_Escape, and GTK_ICON_SIZE_MENU.
const ESCAPE: u32 = 0xFF1B;
const SMALL: c_int = 1;

type OnChange = Rc<dyn Fn(Change)>;

/// The controls are being brought up to date: what they tell of that is not the user's doing.
type Quiet = Rc<Cell<bool>>;

fn is_on(button: Object) -> bool {
    // SAFETY: a control of our own, on GTK's thread, as for all in this module.
    unsafe { gtk::gtk_toggle_button_get_active(button) != 0 }
}

fn set_on(button: Object, on: bool) {
    // SAFETY: as above.
    unsafe { gtk::gtk_toggle_button_set_active(button, on as c_int) };
}

fn enable(control: Object, on: bool) {
    // SAFETY: as above.
    unsafe { gtk::gtk_widget_set_sensitive(control, on as c_int) };
}

fn say(label: Object, words: &str) {
    // SAFETY: as above; the text is copied.
    unsafe { gtk::gtk_label_set_text(label, gtk::text(words).as_ptr()) };
}

/// A list to choose one of, and the value of each of its lines.
struct Choice<T> {
    combo: Object,
    values: Rc<RefCell<Vec<T>>>,
}

impl<T: PartialEq> Choice<T> {
    fn fill(&self, items: Vec<(T, String)>) {
        // SAFETY: as above; the texts are copied.
        unsafe {
            gtk::gtk_combo_box_text_remove_all(self.combo);
            for (_, title) in &items {
                gtk::gtk_combo_box_text_append_text(self.combo, gtk::text(title).as_ptr());
            }
        }
        *self.values.borrow_mut() = items.into_iter().map(|(value, _)| value).collect();
    }

    /// Shows `value` as chosen; false if there is no line for it.
    fn select(&self, value: &T) -> bool {
        let at = self.values.borrow().iter().position(|v| v == value);
        if let Some(i) = at {
            // SAFETY: as above.
            unsafe { gtk::gtk_combo_box_set_active(self.combo, i as c_int) };
        }
        at.is_some()
    }
}

/// Makes the controls of one tab, one line under the other: labels on the left, controls beside them.
struct Form<'a> {
    grid: Object,
    line: c_int,
    t: &'static Strings,
    on_change: &'a OnChange,
    quiet: &'a Quiet,
}

impl Form<'_> {
    /// Puts a control on the line, beside its label.
    fn put(&self, control: Object) {
        // SAFETY: as above.
        unsafe {
            gtk::gtk_widget_set_halign(control, gtk::ALIGN_START);
            gtk::gtk_grid_attach(self.grid, control, 1, self.line, 1, 1);
        }
    }

    fn next(&mut self) {
        self.line += 1;
    }

    fn label(&self, label: &str, align: c_int) {
        // SAFETY: as above; the text is copied.
        unsafe {
            let l = gtk::gtk_label_new(gtk::text(&(self.t.field)(label)).as_ptr());
            gtk::gtk_widget_set_halign(l, gtk::ALIGN_END);
            gtk::gtk_widget_set_valign(l, align);
            gtk::gtk_grid_attach(self.grid, l, 0, self.line, 1, 1);
        }
    }

    /// Has `f` called when the user, not the program, uses a control.
    fn on(&self, control: Object, signal: &CStr, f: impl Fn() + 'static) {
        let quiet = self.quiet.clone();
        gtk::on(control, signal, move || {
            if !quiet.get() {
                f();
            }
        });
    }

    fn choice<T: Clone + PartialEq + 'static>(&mut self, label: &str, items: Vec<(T, String)>, change: impl Fn(T) -> Change + 'static) -> Choice<T> {
        self.label(label, gtk::ALIGN_CENTER);
        // SAFETY: as above.
        let combo = unsafe {
            let combo = gtk::gtk_combo_box_text_new();
            gtk::gtk_widget_set_size_request(combo, CONTROL, -1);
            combo
        };
        self.put(combo);
        let choice = Choice { combo, values: Rc::default() };
        choice.fill(items);
        let (values, on_change) = (choice.values.clone(), self.on_change.clone());
        self.on(combo, c"changed", move || {
            // SAFETY: as above.
            let i = unsafe { gtk::gtk_combo_box_get_active(combo) };
            let chosen = usize::try_from(i).ok().and_then(|i| values.borrow().get(i).cloned());
            if let Some(value) = chosen {
                on_change(change(value));
            }
        });
        self.next();
        choice
    }

    fn checkbox(&mut self, title: &str) -> Object {
        // SAFETY: as above; the text is copied.
        let button = unsafe { gtk::gtk_check_button_new_with_label(gtk::text(title).as_ptr()) };
        self.put(button);
        self.next();
        button
    }

    /// A checkbox which says whether it is on.
    fn toggle(&mut self, title: &str, change: impl Fn(bool) -> Change + 'static) -> Object {
        let button = self.checkbox(title);
        let on_change = self.on_change.clone();
        self.on(button, c"toggled", move || on_change(change(is_on(button))));
        button
    }

    /// The two checkboxes for what happens when a session replies, a label before the first.
    fn replies(&mut self, label: &str, notify: &str, sound: &str, change: fn(ReplySettings) -> Change) -> [Object; 2] {
        self.label(label, gtk::ALIGN_CENTER);
        let boxes = [notify, sound].map(|title| self.checkbox(title));
        for button in boxes {
            let on_change = self.on_change.clone();
            self.on(button, c"toggled", move || on_change(change(ReplySettings { notify: is_on(boxes[0]), sound: is_on(boxes[1]) })));
        }
        boxes
    }

    fn button(&mut self, title: &str, change: Change) {
        // SAFETY: as above; the text is copied.
        let button = unsafe { gtk::gtk_button_new_with_label(gtk::text(title).as_ptr()) };
        self.put(button);
        let on_change = self.on_change.clone();
        self.on(button, c"clicked", move || on_change(change.clone()));
        self.next();
    }

    /// Words broken into lines, beside the labels.
    fn note(&mut self, words: &str) -> Object {
        // SAFETY: as above; the text is copied.
        let note = unsafe {
            let note = gtk::gtk_label_new(gtk::text(words).as_ptr());
            gtk::gtk_label_set_line_wrap(note, 1);
            gtk::gtk_label_set_max_width_chars(note, NOTE);
            gtk::gtk_label_set_xalign(note, 0.0);
            note
        };
        self.put(note);
        self.next();
        note
    }
}

/// The list of desktops: whether each takes turns, its name, and buttons to move and delete it.
struct Desktops {
    /// What the lines are in, which are made anew for every change.
    inside: Object,
    lines: Cell<Object>,
    /// What the lines show: the names, which take turns, and which are FleetStrip's own.
    made: RefCell<Option<(Vec<String>, Vec<bool>, Vec<bool>)>>,
    /// The fields the names are typed in.
    fields: RefCell<Vec<Object>>,
    t: &'static Strings,
    on_change: OnChange,
}

impl Desktops {
    fn show(self: &Rc<Self>, s: &Status) {
        let wanted = (s.desktops.clone(), s.rotating.clone(), s.builtin.clone());
        // A name being typed is left alone: it is told once the field is left.
        // SAFETY: as above.
        let typing = self.fields.borrow().iter().any(|f| unsafe { gtk::gtk_widget_has_focus(*f) } != 0);
        let known = self.made.borrow().as_ref().is_some_and(|m| *m == wanted || (typing && m.0.len() == wanted.0.len()));
        if known {
            return;
        }
        let old = self.lines.replace(null_mut());
        self.fields.borrow_mut().clear();
        // SAFETY: as above; the lines there were are not used after this.
        unsafe {
            if !old.is_null() {
                gtk::gtk_widget_destroy(old);
            }
            let grid = gtk::gtk_grid_new();
            gtk::gtk_grid_set_column_spacing(grid, 4);
            gtk::gtk_container_set_border_width(grid, 6);
            for (i, name) in s.desktops.iter().enumerate() {
                self.line(grid, i, name, s);
            }
            gtk::gtk_box_pack_start(self.inside, grid, 0, 1, 0);
            gtk::gtk_widget_show_all(grid);
            self.lines.set(grid);
        }
        self.made.replace(Some(wanted));
    }

    /// The line of the desktop at `i`.
    unsafe fn line(self: &Rc<Self>, grid: Object, i: usize, name: &str, s: &Status) {
        let own = s.builtin.get(i) != Some(&false);
        let y = i as c_int;
        // SAFETY: the caller's: controls of our own on GTK's thread; texts are copied.
        unsafe {
            let turns = gtk::gtk_check_button_new();
            set_on(turns, s.rotating.get(i).copied().unwrap_or(true));
            gtk::gtk_grid_attach(grid, turns, 0, y, 1, 1);
            let on_change = self.on_change.clone();
            gtk::on(turns, c"toggled", move || on_change(Change::Rotating(i, is_on(turns))));

            let field = if own {
                let label = gtk::gtk_label_new(gtk::text(name).as_ptr());
                gtk::gtk_label_set_xalign(label, 0.0);
                label
            } else {
                let entry = gtk::gtk_entry_new();
                gtk::gtk_entry_set_text(entry, gtk::text(name).as_ptr());
                gtk::gtk_entry_set_has_frame(entry, 0);
                self.fields.borrow_mut().push(entry);
                let was = name.to_string();
                let on_change = self.on_change.clone();
                let told = Rc::new(RefCell::new(was));
                let tell = move || {
                    let typed = gtk::read(gtk::gtk_entry_get_text(entry)).trim().to_string();
                    if typed.is_empty() {
                        gtk::gtk_entry_set_text(entry, gtk::text(&told.borrow()).as_ptr());
                    } else if *told.borrow() != typed {
                        told.replace(typed.clone());
                        on_change(Change::RenameDesktop(i, typed));
                    }
                };
                let tell = Rc::new(tell);
                let again = tell.clone();
                gtk::on(entry, c"activate", move || tell());
                gtk::on_event(entry, c"focus-out-event", move |_| {
                    again();
                    false
                });
                entry
            };
            gtk::gtk_widget_set_hexpand(field, 1);
            gtk::gtk_grid_attach(grid, field, 1, y, 1, 1);

            let last = s.desktops.len() - 1;
            let buttons = [
                (c"go-up-symbolic", self.t.move_up, i > 0, Change::MoveDesktop(i, -1)),
                (c"go-down-symbolic", self.t.move_down, i < last, Change::MoveDesktop(i, 1)),
                (c"user-trash-symbolic", self.t.delete, !own && last > 0, Change::DeleteDesktop(i)),
            ];
            for (n, (icon, tip, on, change)) in buttons.into_iter().enumerate() {
                let button = gtk::gtk_button_new_from_icon_name(icon.as_ptr(), SMALL);
                gtk::gtk_widget_set_tooltip_text(button, gtk::text(tip).as_ptr());
                enable(button, on);
                gtk::gtk_grid_attach(grid, button, 2 + n as c_int, y, 1, 1);
                let on_change = self.on_change.clone();
                gtk::on(button, c"clicked", move || on_change(change.clone()));
            }
        }
    }
}

/// The tabs and their controls, in one language.
struct Contents {
    lang: Lang,
    tabs: Object,
    /// What the panel says about itself, a line each, on the first tab.
    about: Object,
    language: Choice<Language>,
    appearance: Choice<Appearance>,
    chinese: Choice<Option<String>>,
    latin: Choice<Option<String>>,
    login: Object,
    panels: Choice<String>,
    /// The panels `panels` offers, by ID and name.
    panels_made: RefCell<Vec<(String, String)>>,
    slider: Object,
    percent: Object,
    /// The slider is held: it is not pulled back.
    held: Rc<Cell<bool>>,
    orientation: Choice<Orientation>,
    rotate: Object,
    window: Choice<WindowKind>,
    window_size: Choice<u32>,
    window_opacity: Choice<u32>,
    rotation: Choice<u32>,
    desktops: Rc<Desktops>,
    /// Whether to notify, and to play a sound, when a session replies.
    claude: [Object; 2],
    codex: [Object; 2],
}

impl Contents {
    fn new(s: &Status, on_change: &OnChange, quiet: &Quiet) -> Self {
        let t = s.lang.strings();
        // SAFETY: as above; texts are copied. All of it goes with the window.
        let tabs = unsafe { gtk::gtk_notebook_new() };
        let form = |title: &str| {
            // SAFETY: as above.
            let grid = unsafe {
                let grid = gtk::gtk_grid_new();
                gtk::gtk_grid_set_row_spacing(grid, LINES);
                gtk::gtk_grid_set_column_spacing(grid, COLUMNS);
                gtk::gtk_container_set_border_width(grid, MARGIN);
                gtk::gtk_widget_set_halign(grid, gtk::ALIGN_CENTER);
                gtk::gtk_notebook_append_page(tabs, grid, gtk::gtk_label_new(gtk::text(title).as_ptr()));
                grid
            };
            Form { grid, line: 0, t, on_change, quiet }
        };
        let item = |title: &str| title.to_string();

        let mut f = form(t.settings_general);
        f.label(t.settings_panel, gtk::ALIGN_START);
        let about = f.note("");
        // To copy the serial number.
        // SAFETY: as above.
        unsafe { gtk::gtk_label_set_selectable(about, 1) };
        let mut languages = vec![(Language::Auto, item(t.match_system))];
        languages.extend(Lang::ALL.map(|l| (Language::of(l), item(l.native_name()))));
        let language = f.choice(t.language, languages, Change::Language);
        let appearances = [(Appearance::Auto, t.match_system), (Appearance::Light, t.light), (Appearance::Dark, t.dark)];
        let appearance = f.choice(t.appearance, appearances.map(|(a, title)| (a, item(title))).to_vec(), Change::Appearance);
        let latin = f.choice(t.font_latin_title, font_items(t, Script::Latin, &latin_in_use(&s.font)), |family| Change::Font(Script::Latin, family));
        let chinese = f.choice(t.font_chinese_title, font_items(t, Script::Chinese, &chinese_in_use(&s.font)), |family| Change::Font(Script::Chinese, family));
        let login = f.toggle(t.start_at_login, Change::StartAtLogin);
        f.button(t.edit_settings, Change::OpenFile);
        f.note(t.edit_settings_note);

        let mut f = form(t.settings_panel);
        let panels = f.choice(t.panel_used, panel_items(t, &s.panels), Change::Panel);
        f.label(t.brightness_title, gtk::ALIGN_CENTER);
        let held = Rc::new(Cell::new(false));
        // SAFETY: as above.
        let (slider, percent) = unsafe {
            let row = gtk::gtk_box_new(0, 8);
            let slider = gtk::gtk_scale_new_with_range(0, BRIGHTNESS_MIN as f64, 100.0, BRIGHTNESS_STEP as f64);
            gtk::gtk_scale_set_draw_value(slider, 0);
            gtk::gtk_widget_set_size_request(slider, CONTROL, -1);
            let percent = gtk::gtk_label_new(c"".as_ptr());
            gtk::gtk_box_pack_start(row, slider, 0, 0, 0);
            gtk::gtk_box_pack_start(row, percent, 0, 0, 0);
            f.put(row);
            (slider, percent)
        };
        f.next();
        for (signal, down) in [(c"button-press-event", true), (c"button-release-event", false)] {
            let held = held.clone();
            gtk::on_event(slider, signal, move |_| {
                held.set(down);
                false
            });
        }
        let (told, tell) = (Cell::new(0), on_change.clone());
        f.on(slider, c"value-changed", move || {
            // SAFETY: as above.
            let value = snap(unsafe { gtk::gtk_range_get_value(slider) }, (BRIGHTNESS_MIN, 100), BRIGHTNESS_STEP);
            say(percent, &format!("{value}%"));
            if told.replace(value) != value {
                tell(Change::Brightness(value));
            }
        });
        let orientations = [(Orientation::Horizontal, t.horizontal), (Orientation::Vertical, t.vertical)];
        let orientation = f.choice(t.orientation, orientations.map(|(o, title)| (o, item(title))).to_vec(), Change::Orientation);
        let rotate = f.toggle(t.rotate, Change::Rotate);
        f.button(t.show_calibration, Change::Calibrate);

        let mut f = form(t.floating_window);
        let kinds = [(WindowKind::Off, t.window_off), (WindowKind::Strip, t.window_strip), (WindowKind::Square, t.window_square)];
        let window = f.choice(t.window_show, kinds.map(|(k, title)| (k, item(title))).to_vec(), Change::Window);
        let window_size = f.choice(t.size, WindowSettings::SIZES.map(|n| (n, format!("{n}%"))).to_vec(), Change::WindowSize);
        let window_opacity = f.choice(t.window_opacity, WindowSettings::OPACITIES.map(|n| (n, format!("{n}%"))).to_vec(), Change::WindowOpacity);

        let mut f = form(t.settings_desktops);
        let rotation = f.choice(t.rotation, rotation_items(t, s.rotation), Change::Rotation);
        f.label(t.settings_desktops, gtk::ALIGN_START);
        // SAFETY: as above.
        let (frame, inside) = unsafe {
            let frame = gtk::gtk_scrolled_window_new(null_mut(), null_mut());
            // Never sideways, and down where it takes that; sunk in, as lists are.
            gtk::gtk_scrolled_window_set_policy(frame, 2, 1);
            gtk::gtk_scrolled_window_set_shadow_type(frame, 1);
            gtk::gtk_scrolled_window_set_min_content_height(frame, LIST);
            gtk::gtk_widget_set_size_request(frame, CONTROL + 120, -1);
            let inside = gtk::gtk_box_new(1, 0);
            gtk::gtk_container_add(frame, inside);
            (frame, inside)
        };
        f.put(frame);
        f.next();
        let desktops = Rc::new(Desktops { inside, lines: Cell::new(null_mut()), made: RefCell::default(), fields: RefCell::default(), t, on_change: on_change.clone() });
        f.note(t.desktops_note);

        let mut f = form(t.settings_notifications);
        let claude = f.replies(t.claude_code, t.claude_notify, t.claude_sound, Change::Claude);
        let codex = f.replies(t.codex, t.codex_notify, t.codex_sound, Change::Codex);

        Self {
            lang: s.lang,
            tabs,
            about,
            language,
            appearance,
            chinese,
            latin,
            login,
            panels,
            panels_made: RefCell::new(s.panels.clone()),
            slider,
            percent,
            held,
            orientation,
            rotate,
            window,
            window_size,
            window_opacity,
            rotation,
            desktops,
            claude,
            codex,
        }
    }

    fn show(&self, s: &Status) {
        let t = self.lang.strings();
        say(self.about, &panel_text(s).join("\n"));
        self.language.select(&s.language);
        self.appearance.select(&s.appearance);
        for (script, choice, used) in [(Script::Chinese, &self.chinese, chinese_in_use(&s.font)), (Script::Latin, &self.latin, latin_in_use(&s.font))] {
            if !choice.select(&Some(used.clone())) {
                choice.fill(font_items(t, script, &used));
                choice.select(&Some(used));
            }
        }
        if *self.panels_made.borrow() != s.panels {
            self.panels.fill(panel_items(t, &s.panels));
            self.panels_made.borrow_mut().clone_from(&s.panels);
        }
        enable(self.panels.combo, !s.panels.is_empty());
        self.panels.select(&s.panel_id.clone().filter(|_| !s.panels.is_empty()).unwrap_or_default());
        if !self.held.get() {
            // SAFETY: as above.
            unsafe { gtk::gtk_range_set_value(self.slider, s.brightness as f64) };
            say(self.percent, &format!("{}%", s.brightness));
        }
        self.orientation.select(&s.orientation);
        set_on(self.rotate, s.rotate_180);
        self.window.select(&s.window.show);
        self.window_size.select(&((s.window.fraction() * 100.0).round() as u32));
        self.window_opacity.select(&s.window.opacity());
        if !self.rotation.select(&s.rotation) {
            self.rotation.fill(rotation_items(t, s.rotation));
            self.rotation.select(&s.rotation);
        }
        self.desktops.show(s);
        for (boxes, replies) in [(self.claude, s.claude), (self.codex, s.codex)] {
            set_on(boxes[0], replies.notify);
            set_on(boxes[1], replies.sound);
        }
    }

    /// Shows whether the app starts at login; greyed out where it cannot.
    fn show_login(&self) {
        let state = platform::login_item();
        enable(self.login, state != LoginItem::Unavailable);
        set_on(self.login, state == LoginItem::On);
    }
}

/// What the window's signals and the app work on, both on the main thread.
struct State {
    on_change: OnChange,
    window: Cell<Object>,
    contents: RefCell<Option<Rc<Contents>>>,
    quiet: Quiet,
}

impl State {
    fn is_open(&self) -> bool {
        // SAFETY: a window of our own.
        !self.window.get().is_null() && unsafe { gtk::gtk_widget_get_visible(self.window.get()) } != 0
    }

    fn contents(&self) -> Option<Rc<Contents>> {
        self.contents.borrow().clone()
    }

    /// Brings the window up to date with `s`.
    fn follow(&self, s: &Status) {
        self.quiet.set(true);
        if self.contents().is_none_or(|c| c.lang != s.lang) {
            let old = self.contents.replace(None);
            let made = Rc::new(Contents::new(s, &self.on_change, &self.quiet));
            let title = s.lang.strings().settings.trim_end_matches('…');
            // SAFETY: a window of our own; the old tabs are not used after this.
            unsafe {
                let tab = old.as_ref().map(|c| gtk::gtk_notebook_get_current_page(c.tabs));
                if let Some(c) = old {
                    gtk::gtk_widget_destroy(c.tabs);
                }
                gtk::gtk_container_add(self.window.get(), made.tabs);
                gtk::gtk_window_set_title(self.window.get(), gtk::text(&format!("FleetStrip · {title}")).as_ptr());
                made.show(s);
                gtk::gtk_widget_show_all(made.tabs);
                // Only one that shows can be turned to.
                gtk::gtk_notebook_set_current_page(made.tabs, tab.unwrap_or(0));
            }
            made.show_login();
            self.contents.replace(Some(made));
        } else if let Some(c) = self.contents() {
            c.show(s);
        }
        self.quiet.set(false);
    }

    fn show_login(&self) {
        if let Some(c) = self.contents() {
            let was = self.quiet.replace(true);
            c.show_login();
            self.quiet.set(was);
        }
    }

    fn close(&self) {
        // SAFETY: a window of our own.
        unsafe { gtk::gtk_widget_hide(self.window.get()) };
        (self.on_change)(Change::Front(false));
    }

    fn create(self: &Rc<Self>) {
        // SAFETY: GTK is started, on this thread; the window stays until `SettingsWindow` goes.
        let window = unsafe {
            let window = gtk::gtk_window_new(gtk::TOPLEVEL);
            gtk::gtk_window_set_position(window, 1);
            gtk::gtk_window_set_resizable(window, 0);
            gtk::gtk_container_set_border_width(window, EDGE);
            window
        };
        self.window.set(window);
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"delete-event", move |_| {
            if let Some(s) = weak.upgrade() {
                s.close();
            }
            true
        });
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"key-press-event", move |event| {
            let mut key = 0;
            // SAFETY: what the signal comes with, while it is given.
            unsafe { gtk::gdk_event_get_keyval(event, &mut key) };
            match weak.upgrade().filter(|_| key == ESCAPE) {
                Some(s) => {
                    s.close();
                    true
                }
                None => false,
            }
        });
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"notify::is-active", move |_| {
            if let Some(s) = weak.upgrade().filter(|s| s.is_open()) {
                // SAFETY: a window of our own.
                let front = unsafe { gtk::gtk_window_is_active(s.window.get()) } != 0;
                if front {
                    // It may have been changed in the desktop's own settings meanwhile.
                    s.show_login();
                }
                (s.on_change)(Change::Front(front));
            }
            false
        });
    }
}

pub struct SettingsWindow {
    state: Rc<State>,
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        let window = self.state.window.replace(null_mut());
        if !window.is_null() {
            // SAFETY: a window of our own, not used after this.
            unsafe { gtk::gtk_widget_destroy(window) };
        }
    }
}

impl SettingsWindow {
    /// The window, not open yet. `on_change` hears what is changed in it.
    pub fn new(on_change: impl Fn(Change) + 'static) -> Self {
        let state = State { on_change: Rc::new(on_change), window: Cell::new(null_mut()), contents: RefCell::new(None), quiet: Quiet::default() };
        Self { state: Rc::new(state) }
    }

    /// Opens the window, or brings it to the front.
    pub fn open(&mut self, s: &Status) {
        if self.state.window.get().is_null() {
            self.state.create();
        }
        self.state.follow(s);
        // SAFETY: a window of our own.
        unsafe { gtk::bring_forward(self.state.window.get()) };
    }

    /// Brings the window up to date with `s` while it is open.
    pub fn show(&mut self, s: &Status) {
        if self.state.is_open() {
            self.state.follow(s);
        }
    }

    /// The window's number, for others to be put under it.
    pub fn number(&self) -> Option<isize> {
        Some(self.state.window.get() as isize).filter(|w| *w != 0)
    }

    /// Shows whether the app starts at login, after that was changed.
    pub fn show_login(&self) {
        self.state.show_login();
    }
}

/// Run from the one test that has GTK, on its thread.
#[cfg(test)]
pub fn check() {
    use crate::settings_window::status;
    let changes: Rc<RefCell<Vec<Change>>> = Rc::default();
    let heard = changes.clone();
    let mut w = SettingsWindow::new(move |c| {
        if !matches!(c, Change::Front(_)) {
            heard.borrow_mut().push(c);
        }
    });
    let took = || std::mem::take(&mut *changes.borrow_mut());
    let mut s = status();
    // Not open, it has nothing to follow.
    w.show(&s);
    assert!(w.number().is_none());
    w.open(&s);
    gtk::settle();
    assert!(w.state.is_open());
    let c = w.state.contents().unwrap();
    // To show the settings changes none of them.
    assert_eq!(took(), []);
    let words = |label: Object| unsafe { gtk::read(gtk::gtk_label_get_text(label)) };
    let now = |combo: Object| unsafe { gtk::gtk_combo_box_get_active(combo) };
    let choose = |combo: Object, i: c_int| unsafe { gtk::gtk_combo_box_set_active(combo, i) };
    assert_eq!(words(c.about), "已连接\nTrofeo Vision 1280 × 480\n序列号 4250315A");
    assert_eq!((now(c.language.combo), now(c.panels.combo), words(c.percent)), (2, 0, "90%".into()));
    choose(c.language.combo, 1);
    choose(c.panels.combo, 1);
    choose(c.window.combo, 2);
    set_on(c.rotate, true);
    set_on(c.claude[1], true);
    unsafe { gtk::gtk_range_set_value(c.slider, 62.0) };
    unsafe { gtk::gtk_range_set_value(c.slider, 61.0) };
    let told = took();
    let replies = ReplySettings { notify: s.claude.notify, sound: true };
    let wanted = [Change::Language(Language::En), Change::Panel("0416:5408".into()), Change::Window(WindowKind::Square), Change::Rotate(true), Change::Claude(replies), Change::Brightness(60)];
    assert_eq!(told, wanted);
    // The desktops: only one of the user's own has a field, for its name.
    let fields = c.desktops.fields.borrow().clone();
    assert_eq!(fields.len(), 1);
    unsafe {
        gtk::gtk_entry_set_text(fields[0], c"  Work ".as_ptr());
        gtk::gtk_widget_activate(fields[0]);
        gtk::gtk_widget_activate(fields[0]);
    }
    assert_eq!(took(), [Change::RenameDesktop(2, "Work".into())]);
    // It follows what is changed elsewhere, also the desktops there are.
    s.brightness = 30;
    s.desktops.remove(2);
    s.builtin.remove(2);
    s.rotating.remove(2);
    s.rotation = 7;
    w.show(&s);
    assert_eq!((words(c.percent), c.desktops.fields.borrow().len(), c.rotation.values.borrow().contains(&7)), ("30%".into(), 0, true));
    assert_eq!(took(), []);
    // In another language it is made again.
    s.lang = Lang::En;
    w.show(&s);
    assert!(words(w.state.contents().unwrap().about).starts_with("connected"));
    w.state.close();
    assert!(!w.state.is_open());
}
