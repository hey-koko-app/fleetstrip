//! The settings window on Windows: a tab per subject, each a form of the
//! system's own controls, which work with the keyboard and screen readers as
//! anywhere else. It is made when first opened, follows the settings while it
//! is open, and is made again in another language or on a screen of another scale.

use super::dialogs::{fonts, with_themes};
use super::floating::{Screen, is_visible, show};
use super::fonts::{chinese_in_use, latin_in_use};
use super::{text, wide};
use crate::config::{Appearance, BRIGHTNESS_MIN, Language, Orientation, ReplySettings, RotationSettings, WindowKind, WindowSettings};
use crate::engine::{self, Status};
use crate::i18n::{Lang, Strings};
use crate::platform::{self, LoginItem};
use crate::settings_window::{BRIGHTNESS_STEP, CHINESE_FONTS, Change, LATIN_FONTS, Script, snap};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, HFONT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, ETDT_ENABLE, ETDT_USETABTEXTURE, EnableThemeDialogTexture, ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, ICC_TAB_CLASSES, INITCOMMONCONTROLSEX, LVCF_WIDTH, LVCOLUMNW, LVIF_STATE, LVIF_TEXT, LVIS_FOCUSED,
    LVIS_SELECTED, LVIS_STATEIMAGEMASK, LVITEMW, LVM_DELETEALLITEMS, LVM_EDITLABELW, LVM_ENSUREVISIBLE, LVM_GETEDITCONTROL, LVM_GETITEMSTATE, LVM_GETNEXTITEM, LVM_INSERTCOLUMNW, LVM_INSERTITEMW,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETITEMSTATE, LVM_SETITEMTEXTW, LVN_BEGINLABELEDITW, LVN_ENDLABELEDITW, LVN_ITEMCHANGED, LVNI_SELECTED, LVSCW_AUTOSIZE_USEHEADER, LVS_EDITLABELS, LVS_EX_CHECKBOXES, LVS_EX_DOUBLEBUFFER,
    LVS_NOCOLUMNHEADER, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMHDR, NMLISTVIEW, NMLVDISPINFOW, SetWindowTheme, TBM_SETLINESIZE, TBM_SETPAGESIZE, TBM_SETPOS, TBM_SETRANGE, TBS_NOTICKS,
    TCIF_TEXT, TCITEMW, TCM_ADJUSTRECT, TCM_GETCURSEL, TCM_INSERTITEMW, TCM_SETCURSEL, TCN_SELCHANGE,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, DDC_DISABLE_ALL, SetDialogDpiChangeBehavior};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetCapture, GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CreateDialogIndirectParamW, CreateIconFromResourceEx,
    CreateWindowExW, DLGTEMPLATE, DS_CONTROL, DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, GetCursorPos, GetDlgCtrlID, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, HWND_TOP, IDCANCEL, IsDialogMessageW, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    WM_ACTIVATE, WM_ACTIVATEAPP, WM_CLOSE, WM_COMMAND, WM_DPICHANGED, WM_HSCROLL, WM_NOTIFY, WM_SETFONT, WM_SETICON, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS,
    WS_EX_CONTROLPARENT, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

/// Sizes in points: of the labels and of the controls beside them, the room
/// round a form, a line of it and the room above a new group of lines, a
/// control's height, a button's, and the list of desktops.
const LABELS: f64 = 150.0;
const CONTROLS: f64 = 330.0;
const CONTROL: f64 = 230.0;
const MARGIN: f64 = 18.0;
const LINE: f64 = 34.0;
const GROUP: f64 = 8.0;
const HEIGHT: f64 = 24.0;
const BUTTON: f64 = 26.0;
const LIST: f64 = 150.0;
const SMALL_BUTTON: f64 = 78.0;
/// Room round the tabs.
const EDGE: f64 = 10.0;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU;
/// TBM_GETPOS, which windows-sys counts among other messages.
const SLIDER_AT: u32 = 0x400;
/// SS_NOPREFIX: an & is one.
const PLAIN: u32 = 0x80;

type OnChange = Rc<dyn Fn(Change)>;

/// The window, for the event loop to have the keyboard work in it as in a dialog. 0 until it is made.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Whether a message of the event loop was for moving about in the window with the keyboard, and seen to.
pub fn seen_to(message: *const c_void) -> bool {
    let window = WINDOW.load(Ordering::Relaxed) as HWND;
    // SAFETY: a message of the event loop, and a window of our own on the same thread.
    !window.is_null() && is_visible(window) && unsafe { IsDialogMessageW(window, message.cast::<MSG>()) } != 0
}

fn send(window: HWND, message: u32, w: usize, l: isize) -> isize {
    // SAFETY: a control of our own; what `l` points to, if anything, outlives the call.
    unsafe { SendMessageW(window, message, w, l) }
}

fn enable(window: HWND, on: bool) {
    // SAFETY: a control of our own.
    unsafe {
        // A button that greys out under the keyboard would take it along.
        if !on && GetFocus() == window {
            SetFocus(null_mut());
        }
        EnableWindow(window, on as i32);
    }
}

fn is_on(button: HWND) -> bool {
    send(button, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
}

fn check(button: HWND, on: bool) {
    send(button, BM_SETCHECK, if on { BST_CHECKED as usize } else { 0 }, 0);
}

fn words(window: HWND) -> String {
    // SAFETY: a control of our own, and as much room as said.
    unsafe {
        let mut words = vec![0u16; GetWindowTextLengthW(window).max(0) as usize + 1];
        GetWindowTextW(window, words.as_mut_ptr(), words.len() as i32);
        text(&words)
    }
}

/// Changes a control's text, unless it has it already.
fn say(window: HWND, what: &str) {
    if words(window) != what {
        // SAFETY: a control of our own.
        unsafe { SetWindowTextW(window, wide(what).as_ptr()) };
    }
}

/// A list to choose one of, and the value of each of its lines.
struct Choice<T> {
    window: HWND,
    values: Rc<RefCell<Vec<T>>>,
}

impl<T: PartialEq> Choice<T> {
    fn fill(&self, items: Vec<(T, String)>) {
        send(self.window, CB_RESETCONTENT, 0, 0);
        for (_, title) in &items {
            send(self.window, CB_ADDSTRING, 0, wide(title).as_ptr() as isize);
        }
        *self.values.borrow_mut() = items.into_iter().map(|(value, _)| value).collect();
    }

    /// Shows `value` as chosen; false if there is no line for it.
    fn select(&self, value: &T) -> bool {
        let at = self.values.borrow().iter().position(|v| v == value);
        if let Some(i) = at.filter(|&i| send(self.window, CB_GETCURSEL, 0, 0) != i as isize) {
            send(self.window, CB_SETCURSEL, i, 0);
        }
        at.is_some()
    }
}

/// What a control does when it is used: its number, what it has to tell, and that.
type Act = (i32, u32, Box<dyn Fn()>);

/// Makes the controls of one tab, one line under the other.
struct Form<'a> {
    page: HWND,
    k: f64,
    font: HFONT,
    y: f64,
    on_change: &'a OnChange,
    acts: &'a mut Vec<Act>,
    /// The number of the control made last, on whichever tab.
    number: &'a Cell<i32>,
}

impl Form<'_> {
    fn px(&self, points: f64) -> i32 {
        (points * self.k).round() as i32
    }

    /// A control at (x, y) of this size, in points.
    fn control(&self, class: &str, title: &str, style: u32, (x, y, w, h): (f64, f64, f64, f64)) -> HWND {
        self.number.set(self.number.get() + 1);
        // SAFETY: a page of our own, and valid texts.
        unsafe {
            let window = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(title).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                self.px(x),
                self.px(y),
                self.px(w),
                self.px(h),
                self.page,
                self.number.get() as usize as *mut c_void,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(window, WM_SETFONT, self.font as WPARAM, 1);
            window
        }
    }

    /// Has a control do `act` when it tells `what`.
    fn on(&mut self, control: HWND, what: u32, act: impl Fn() + 'static) {
        // SAFETY: a control of our own.
        self.acts.push((unsafe { GetDlgCtrlID(control) }, what, Box::new(act)));
    }

    fn label(&self, label: &str, t: &Strings) {
        self.control("STATIC", &(t.field)(label), PLAIN, (MARGIN, self.y + 4.0, LABELS - 8.0, HEIGHT));
    }

    /// Goes on to the next line, `high` points further down.
    fn next(&mut self, high: f64) {
        self.y += high;
    }

    fn choice<T: Clone + PartialEq + 'static>(&mut self, items: Vec<(T, String)>, change: impl Fn(T) -> Change + 'static) -> Choice<T> {
        // As high as with the list open.
        let window = self.control("COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP, (MARGIN + LABELS, self.y, CONTROL, 320.0));
        let choice = Choice { window, values: Rc::default() };
        choice.fill(items);
        let (values, on_change) = (choice.values.clone(), self.on_change.clone());
        self.on(window, CBN_SELCHANGE, move || {
            let chosen = values.borrow().get(send(window, CB_GETCURSEL, 0, 0) as usize).cloned();
            if let Some(value) = chosen {
                on_change(change(value));
            }
        });
        self.next(LINE);
        choice
    }

    /// A checkbox which says whether it is on, under the controls.
    fn toggle(&mut self, title: &str, change: impl Fn(bool) -> Change + 'static) -> HWND {
        let window = self.control("BUTTON", title, BS_AUTOCHECKBOX as u32 | WS_TABSTOP, (MARGIN + LABELS, self.y, CONTROLS, HEIGHT));
        let on_change = self.on_change.clone();
        self.on(window, 0, move || on_change(change(is_on(window))));
        self.next(LINE);
        window
    }

    /// The two checkboxes for what happens when a session replies, a label before the first.
    fn replies(&mut self, label: &str, notify: &str, sound: &str, change: fn(ReplySettings) -> Change, t: &Strings) -> [HWND; 2] {
        self.label(label, t);
        let boxes = [notify, sound].map(|title| {
            let window = self.control("BUTTON", title, BS_AUTOCHECKBOX as u32 | WS_TABSTOP, (MARGIN + LABELS, self.y, CONTROLS, HEIGHT));
            self.next(LINE - 4.0);
            window
        });
        for window in boxes {
            let on_change = self.on_change.clone();
            self.on(window, 0, move || on_change(change(ReplySettings { notify: is_on(boxes[0]), sound: is_on(boxes[1]) })));
        }
        self.next(GROUP);
        boxes
    }

    fn button(&mut self, title: &str, change: Change) {
        let window = self.control("BUTTON", title, WS_TABSTOP, (MARGIN + LABELS, self.y, CONTROL, BUTTON));
        let on_change = self.on_change.clone();
        self.on(window, 0, move || on_change(change.clone()));
        self.next(LINE);
    }

    fn note(&mut self, text: &str, high: f64) {
        self.control("STATIC", text, PLAIN, (MARGIN + LABELS, self.y, CONTROLS, high));
        self.next(high + 6.0);
    }
}

/// The fonts to choose from for a script: those offered that are installed,
/// `used` if it is another, and one to ask for others.
fn font_items(t: &Strings, script: Script, used: &str) -> Vec<(Option<String>, String)> {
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
fn panel_items(t: &Strings, panels: &[(String, String)]) -> Vec<(String, String)> {
    if panels.is_empty() { vec![(String::new(), t.panel_none.to_string())] } else { panels.to_vec() }
}

/// How often desktops take turns: the choices, and `now` if the settings file has another.
fn rotation_items(t: &Strings, now: u32) -> Vec<(u32, String)> {
    let mut minutes = RotationSettings::CHOICES.to_vec();
    if !minutes.contains(&now) {
        minutes.push(now);
        minutes.sort_unstable();
    }
    minutes.into_iter().map(|m| (m, (t.rotation_every)(m))).collect()
}

/// All there is to say about the panel, a line each.
fn panel_text(s: &Status) -> String {
    engine::panel_info(s.lang.strings(), &s.panel, s.panel_identity.as_ref()).join("\r\n")
}

/// The list of desktops: whether each takes turns, and its name, which can be typed over.
struct Desktops {
    list: HWND,
    up: HWND,
    down: HWND,
    rename: HWND,
    delete: HWND,
    /// The names shown, and which are FleetStrip's own.
    names: RefCell<Vec<String>>,
    own: RefCell<Vec<bool>>,
}

impl Desktops {
    fn chosen(&self) -> Option<usize> {
        usize::try_from(send(self.list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize)).ok()
    }

    fn choose(&self, i: usize) {
        let state = LVIS_SELECTED | LVIS_FOCUSED;
        let item = LVITEMW { stateMask: state, state, ..Default::default() };
        send(self.list, LVM_SETITEMSTATE, i, &raw const item as isize);
        send(self.list, LVM_ENSUREVISIBLE, i, 0);
    }

    fn takes_turns(&self, i: usize) -> bool {
        send(self.list, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK as isize) as u32 >> 12 == 2
    }

    fn set_turns(&self, i: usize, on: bool) {
        if self.takes_turns(i) != on {
            let item = LVITEMW { stateMask: LVIS_STATEIMAGEMASK, state: if on { 2 << 12 } else { 1 << 12 }, ..Default::default() };
            send(self.list, LVM_SETITEMSTATE, i, &raw const item as isize);
        }
    }

    /// Greys out what cannot be done with the desktop chosen.
    fn offer(&self) {
        let (chosen, own) = (self.chosen(), self.own.borrow());
        let theirs = chosen.is_some_and(|i| own.get(i) == Some(&false));
        enable(self.up, chosen.is_some_and(|i| i > 0));
        enable(self.down, chosen.is_some_and(|i| i + 1 < own.len()));
        enable(self.rename, theirs);
        enable(self.delete, theirs && own.len() > 1);
    }

    fn show(&self, s: &Status) {
        // A name being typed is left alone: its own change comes back with the next status.
        let typing = send(self.list, LVM_GETEDITCONTROL, 0, 0) != 0;
        let chosen = self.chosen();
        let count = self.names.borrow().len();
        if count != s.desktops.len() {
            send(self.list, LVM_DELETEALLITEMS, 0, 0);
            for (i, name) in s.desktops.iter().enumerate() {
                let mut name = wide(name);
                let item = LVITEMW { mask: LVIF_TEXT | LVIF_STATE, iItem: i as i32, pszText: name.as_mut_ptr(), ..Default::default() };
                send(self.list, LVM_INSERTITEMW, 0, &raw const item as isize);
            }
            // As wide as the list, less the bar that scrolls it once there is one.
            send(self.list, LVM_SETCOLUMNWIDTH, 0, LVSCW_AUTOSIZE_USEHEADER as isize);
            if let Some(i) = chosen {
                self.choose(i.min(s.desktops.len().saturating_sub(1)));
            }
        } else if !typing {
            for (i, name) in s.desktops.iter().enumerate().filter(|(i, name)| self.names.borrow().get(*i) != Some(*name)) {
                let mut name = wide(name);
                let item = LVITEMW { pszText: name.as_mut_ptr(), ..Default::default() };
                send(self.list, LVM_SETITEMTEXTW, i, &raw const item as isize);
            }
        }
        if !typing {
            self.names.borrow_mut().clone_from(&s.desktops);
        }
        self.own.borrow_mut().clone_from(&s.builtin);
        for i in 0..s.desktops.len() {
            self.set_turns(i, s.rotating.get(i).copied().unwrap_or(true));
        }
        self.offer();
    }
}

/// The tabs and their controls, in one language and at one scale.
struct Contents {
    lang: Lang,
    scale: f64,
    fonts: [HFONT; 2],
    tabs: HWND,
    pages: Vec<HWND>,
    /// The size in pixels the window has room for inside.
    size: (i32, i32),
    acts: Vec<Act>,
    /// What the panel says about itself, a line each, on the first tab.
    about: HWND,
    language: Choice<Language>,
    appearance: Choice<Appearance>,
    chinese: Choice<Option<String>>,
    latin: Choice<Option<String>>,
    login: HWND,
    panels: Choice<String>,
    /// The panels `panels` offers, by ID and name.
    panels_made: RefCell<Vec<(String, String)>>,
    slider: HWND,
    percent: HWND,
    orientation: Choice<Orientation>,
    rotate: HWND,
    window: Choice<WindowKind>,
    window_size: Choice<u32>,
    window_opacity: Choice<u32>,
    rotation: Choice<u32>,
    desktops: Rc<Desktops>,
    /// Whether to notify, and to play a sound, when a session replies.
    claude: [HWND; 2],
    codex: [HWND; 2],
}

impl Drop for Contents {
    fn drop(&mut self) {
        // SAFETY: windows and fonts of our own, not used after this.
        unsafe {
            for window in self.pages.iter().chain([&self.tabs]) {
                DestroyWindow(*window);
            }
            for font in self.fonts {
                DeleteObject(font);
            }
        }
    }
}

/// A dialog without anything in it yet: the window, or a tab's page in it.
fn empty_dialog(style: u32, ex: u32, parent: HWND, state: *const State) -> HWND {
    #[repr(C, align(4))]
    struct Empty {
        template: DLGTEMPLATE,
        /// No menu, the usual class, no title.
        rest: [u16; 3],
    }
    let empty = Empty { template: DLGTEMPLATE { style, dwExtendedStyle: ex, cdit: 0, x: 0, y: 0, cx: 10, cy: 10 }, rest: [0; 3] };
    // SAFETY: the template outlives the call; the state is the window's own, which outlives it.
    unsafe {
        let window = CreateDialogIndirectParamW(GetModuleHandleW(null()), (&raw const empty).cast(), parent, Some(on_message), 0);
        SetWindowLongPtrW(window, GWLP_USERDATA, state as isize);
        window
    }
}

/// Has the controls with a look of their own ready, in the version the themes are for.
fn load_controls() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        // SAFETY: the function is declared as commctrl.h has it.
        unsafe {
            let Some(lib) = super::library("comctl32.dll") else { return };
            const INIT: &CStr = c"InitCommonControlsEx";
            let init = super::address(lib, INIT);
            if !init.is_null() {
                let init: unsafe extern "system" fn(*const INITCOMMONCONTROLSEX) -> i32 = std::mem::transmute(init);
                init(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES | ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES });
            }
        }
    });
}

impl Contents {
    fn new(window: HWND, state: *const State, s: &Status, scale: f64, on_change: &OnChange) -> Self {
        let t = s.lang.strings();
        let fonts = fonts((scale * 96.0).round() as u32);
        let font = fonts[0];
        let (mut acts, number) = (Vec::new(), Cell::new(1000));
        let px = |points: f64| (points * scale).round() as i32;
        // SAFETY: a window of our own.
        let tabs = unsafe {
            let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP;
            let tabs = CreateWindowExW(0, wide("SysTabControl32").as_ptr(), null(), style, px(EDGE), px(EDGE), 100, 100, window, null_mut(), GetModuleHandleW(null()), null());
            SendMessageW(tabs, WM_SETFONT, font as WPARAM, 1);
            tabs
        };
        let mut pages = Vec::new();
        let mut form = |title: &str| {
            let mut title = wide(title);
            let item = TCITEMW { mask: TCIF_TEXT, pszText: title.as_mut_ptr(), ..Default::default() };
            send(tabs, TCM_INSERTITEMW, pages.len(), &raw const item as isize);
            let page = empty_dialog(WS_CHILD | DS_CONTROL as u32, WS_EX_CONTROLPARENT, window, state);
            // SAFETY: a window of our own.
            unsafe { EnableThemeDialogTexture(page, ETDT_ENABLE | ETDT_USETABTEXTURE) };
            pages.push(page);
            page
        };
        let item = |title: &str| title.to_string();
        let mut tallest = 0.0f64;

        let mut f = Form { page: form(t.settings_general), k: scale, font, y: MARGIN, on_change, acts: &mut acts, number: &number };
        f.label(t.settings_panel, t);
        // Can be selected, to copy the serial number.
        let about = f.control("EDIT", "", (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, (MARGIN + LABELS, f.y + 4.0, CONTROLS, 52.0));
        f.next(52.0 + 14.0);
        f.label(t.language, t);
        let mut languages = vec![(Language::Auto, item(t.match_system))];
        languages.extend(Lang::ALL.map(|l| (Language::of(l), item(l.native_name()))));
        let language = f.choice(languages, Change::Language);
        f.label(t.appearance, t);
        let appearances = [(Appearance::Auto, t.match_system), (Appearance::Light, t.light), (Appearance::Dark, t.dark)];
        let appearance = f.choice(appearances.map(|(a, title)| (a, item(title))).to_vec(), Change::Appearance);
        f.label(t.font_latin_title, t);
        let latin = f.choice(font_items(t, Script::Latin, &latin_in_use(&s.font)), |family| Change::Font(Script::Latin, family));
        f.label(t.font_chinese_title, t);
        let chinese = f.choice(font_items(t, Script::Chinese, &chinese_in_use(&s.font)), |family| Change::Font(Script::Chinese, family));
        f.next(GROUP);
        let login = f.toggle(t.start_at_login, Change::StartAtLogin);
        f.button(t.edit_settings, Change::OpenFile);
        f.note(t.edit_settings_note, 34.0);
        tallest = tallest.max(f.y);

        let mut f = Form { page: form(t.settings_panel), k: scale, font, y: MARGIN, on_change, acts: &mut acts, number: &number };
        f.label(t.panel_used, t);
        let panels = f.choice(panel_items(t, &s.panels), Change::Panel);
        f.label(t.brightness_title, t);
        let slider = f.control("msctls_trackbar32", "", TBS_NOTICKS | WS_TABSTOP, (MARGIN + LABELS - 6.0, f.y, CONTROL + 6.0, BUTTON));
        send(slider, TBM_SETRANGE, 0, ((100 << 16) | BRIGHTNESS_MIN) as isize);
        send(slider, TBM_SETLINESIZE, 0, BRIGHTNESS_STEP as isize);
        send(slider, TBM_SETPAGESIZE, 0, 2 * BRIGHTNESS_STEP as isize);
        let percent = f.control("STATIC", "", PLAIN, (MARGIN + LABELS + CONTROL + 10.0, f.y + 4.0, 60.0, HEIGHT));
        f.next(LINE);
        f.label(t.orientation, t);
        let orientations = [(Orientation::Horizontal, t.horizontal), (Orientation::Vertical, t.vertical)];
        let orientation = f.choice(orientations.map(|(o, title)| (o, item(title))).to_vec(), Change::Orientation);
        let rotate = f.toggle(t.rotate, Change::Rotate);
        f.next(GROUP);
        f.button(t.show_calibration, Change::Calibrate);
        tallest = tallest.max(f.y);

        let mut f = Form { page: form(t.floating_window), k: scale, font, y: MARGIN, on_change, acts: &mut acts, number: &number };
        f.label(t.window_show, t);
        let kinds = [(WindowKind::Off, t.window_off), (WindowKind::Strip, t.window_strip), (WindowKind::Square, t.window_square)];
        let shown = f.choice(kinds.map(|(k, title)| (k, item(title))).to_vec(), Change::Window);
        f.label(t.size, t);
        let window_size = f.choice(WindowSettings::SIZES.map(|n| (n, format!("{n}%"))).to_vec(), Change::WindowSize);
        f.label(t.window_opacity, t);
        let window_opacity = f.choice(WindowSettings::OPACITIES.map(|n| (n, format!("{n}%"))).to_vec(), Change::WindowOpacity);
        tallest = tallest.max(f.y);

        let mut f = Form { page: form(t.settings_desktops), k: scale, font, y: MARGIN, on_change, acts: &mut acts, number: &number };
        f.label(t.rotation, t);
        let rotation = f.choice(rotation_items(t, s.rotation), Change::Rotation);
        f.next(GROUP);
        f.label(t.settings_desktops, t);
        let style = LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_EDITLABELS | WS_BORDER | WS_TABSTOP;
        let list = f.control("SysListView32", t.settings_desktops, style, (MARGIN + LABELS, f.y, CONTROLS, LIST));
        let extended = LVS_EX_CHECKBOXES | LVS_EX_DOUBLEBUFFER;
        send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, extended as usize, extended as isize);
        // SAFETY: a control of our own.
        unsafe { SetWindowTheme(list, wide("Explorer").as_ptr(), null()) };
        let column = LVCOLUMNW { mask: LVCF_WIDTH, cx: f.px(CONTROL), ..Default::default() };
        send(list, LVM_INSERTCOLUMNW, 0, &raw const column as isize);
        f.next(LIST + 8.0);
        let mut buttons = [null_mut(); 4];
        for (i, title) in [t.move_up, t.move_down, t.rename, t.delete].into_iter().enumerate() {
            buttons[i] = f.control("BUTTON", title, WS_TABSTOP, (MARGIN + LABELS + i as f64 * (SMALL_BUTTON + 6.0), f.y, SMALL_BUTTON, BUTTON));
        }
        let [up, down, rename, delete] = buttons;
        let desktops = Rc::new(Desktops { list, up, down, rename, delete, names: RefCell::default(), own: RefCell::default() });
        for (button, by) in [(up, -1), (down, 1)] {
            let (d, on_change) = (desktops.clone(), on_change.clone());
            f.on(button, 0, move || {
                let Some(i) = d.chosen() else { return };
                on_change(Change::MoveDesktop(i, by));
                // It stays the one chosen, where it goes.
                d.choose((i as i64 + by as i64).max(0) as usize);
            });
        }
        let d = desktops.clone();
        f.on(rename, 0, move || {
            if let Some(i) = d.chosen() {
                // SAFETY: a control of our own, which has to have the keyboard for this.
                unsafe { SetFocus(d.list) };
                send(d.list, LVM_EDITLABELW, i, 0);
            }
        });
        let (d, change) = (desktops.clone(), on_change.clone());
        f.on(delete, 0, move || {
            if let Some(i) = d.chosen() {
                change(Change::DeleteDesktop(i));
            }
        });
        f.next(LINE);
        f.note(t.desktops_note, 34.0);
        tallest = tallest.max(f.y);

        let mut f = Form { page: form(t.settings_notifications), k: scale, font, y: MARGIN, on_change, acts: &mut acts, number: &number };
        let claude = f.replies(t.claude_code, t.claude_notify, t.claude_sound, Change::Claude, t);
        let codex = f.replies(t.codex, t.codex_notify, t.codex_sound, Change::Codex, t);

        // The tabs go round the pages, and the window round the tabs.
        let mut r = RECT { left: 0, top: 0, right: px(2.0 * MARGIN + LABELS + CONTROLS), bottom: px(tallest + MARGIN - 6.0) };
        let (w, h) = (r.right, r.bottom);
        send(tabs, TCM_ADJUSTRECT, 1, &raw mut r as isize);
        // SAFETY: windows of our own.
        unsafe {
            SetWindowPos(tabs, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            for &page in &pages {
                SetWindowPos(page, HWND_TOP, px(EDGE) - r.left, px(EDGE) - r.top, w, h, SWP_NOACTIVATE);
            }
        }
        let size = (r.right - r.left + 2 * px(EDGE), r.bottom - r.top + 2 * px(EDGE));
        Self {
            lang: s.lang,
            scale,
            fonts,
            tabs,
            pages,
            size,
            acts,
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
            orientation,
            rotate,
            window: shown,
            window_size,
            window_opacity,
            rotation,
            desktops,
            claude,
            codex,
        }
    }

    fn turn_to(&self, tab: usize) {
        send(self.tabs, TCM_SETCURSEL, tab, 0);
        for (i, &page) in self.pages.iter().enumerate() {
            show(page, i == tab);
        }
    }

    fn show(&self, s: &Status) {
        let t = self.lang.strings();
        say(self.about, &panel_text(s));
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
        enable(self.panels.window, !s.panels.is_empty());
        self.panels.select(&s.panel_id.clone().filter(|_| !s.panels.is_empty()).unwrap_or_default());
        // A knob being dragged is not pulled back.
        // SAFETY: only asks.
        if unsafe { GetCapture() } != self.slider {
            self.show_brightness(s.brightness);
        }
        self.orientation.select(&s.orientation);
        check(self.rotate, s.rotate_180);
        self.window.select(&s.window.show);
        self.window_size.select(&((s.window.fraction() * 100.0).round() as u32));
        self.window_opacity.select(&s.window.opacity());
        if !self.rotation.select(&s.rotation) {
            self.rotation.fill(rotation_items(t, s.rotation));
            self.rotation.select(&s.rotation);
        }
        self.desktops.show(s);
        for (boxes, replies) in [(self.claude, s.claude), (self.codex, s.codex)] {
            check(boxes[0], replies.notify);
            check(boxes[1], replies.sound);
        }
    }

    fn show_brightness(&self, percent: u32) {
        send(self.slider, TBM_SETPOS, 1, percent as isize);
        say(self.percent, &format!("{percent}%"));
    }

    /// Shows whether the app starts at login; greyed out where it cannot.
    fn show_login(&self) {
        let state = platform::login_item();
        enable(self.login, state != LoginItem::Unavailable);
        check(self.login, state == LoginItem::On);
    }
}

/// What the window's messages and the app work on, both on the main thread.
struct State {
    on_change: OnChange,
    window: Cell<HWND>,
    contents: RefCell<Option<Rc<Contents>>>,
    /// What is shown now.
    status: RefCell<Option<Status>>,
    /// The controls are being brought up to date: what they tell of that is not the user's doing.
    quiet: Cell<bool>,
}

impl State {
    fn contents(&self) -> Option<Rc<Contents>> {
        self.contents.borrow().clone()
    }

    /// Brings the window up to date with `s`, at the scale of its screen.
    fn follow(&self, s: &Status, scale: f64) {
        self.quiet.set(true);
        let now = self.contents();
        let tab = now.as_ref().map(|c| send(c.tabs, TCM_GETCURSEL, 0, 0).max(0) as usize);
        if now.as_ref().is_none_or(|c| c.lang != s.lang || c.scale != scale) {
            drop(now);
            self.contents.replace(None);
            let mut made = None;
            with_themes(|| {
                load_controls();
                made = Some(Contents::new(self.window.get(), self, s, scale, &self.on_change));
            });
            let contents = Rc::new(made.expect("made just now"));
            self.contents.replace(Some(contents.clone()));
            contents.turn_to(tab.unwrap_or(0));
            contents.show_login();
            self.fit(&contents);
        }
        if let Some(c) = self.contents() {
            c.show(s);
        }
        self.status.replace(Some(s.clone()));
        self.quiet.set(false);
    }

    /// Sizes the window to what is in it, and calls it what the menu does.
    fn fit(&self, c: &Contents) {
        let mut r = RECT { left: 0, top: 0, right: c.size.0, bottom: c.size.1 };
        let title = c.lang.strings().settings.trim_end_matches('…');
        // SAFETY: a window of our own.
        unsafe {
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, (c.scale * 96.0).round() as u32);
            SetWindowPos(self.window.get(), null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            SetWindowTextW(self.window.get(), wide(format!("FleetStrip · {title}")).as_ptr());
        }
    }

    fn close(&self) {
        show(self.window.get(), false);
        (self.on_change)(Change::Front(false));
    }

    /// A message to the window or a page in it. What to answer; None for what dialogs do by themselves.
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        let own = window == self.window.get();
        let low = (w & 0xFFFF) as i32;
        match message {
            // Escape, too.
            WM_COMMAND if own && low == IDCANCEL => self.close(),
            WM_CLOSE if own => self.close(),
            // Comes to the front, also back from Task Manager, where starting at login may have been turned off.
            WM_ACTIVATE if own && low != 0 => {
                if let Some(c) = self.contents() {
                    c.show_login();
                }
                (self.on_change)(Change::Front(true));
                return None;
            }
            // Another app takes over; a dialog of our own does not count.
            WM_ACTIVATEAPP if own && w == 0 => {
                (self.on_change)(Change::Front(false));
                return None;
            }
            WM_DPICHANGED if own => {
                // SAFETY: what Windows passes with this message, and a window of our own.
                unsafe {
                    let r = *(l as *const RECT);
                    SetWindowPos(window, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                let status = self.status.borrow().clone();
                if let Some(s) = status {
                    self.follow(&s, low as f64 / 96.0);
                }
            }
            WM_COMMAND if !own && !self.quiet.get() => {
                let c = self.contents()?;
                let what = (w >> 16) as u32 & 0xFFFF;
                let (_, _, act) = c.acts.iter().find(|(number, of, _)| (*number, *of) == (low, what))?;
                act();
            }
            WM_HSCROLL if !own => {
                let c = self.contents().filter(|c| c.slider as isize == l)?;
                let percent = snap(send(c.slider, SLIDER_AT, 0, 0) as f64, (BRIGHTNESS_MIN, 100), BRIGHTNESS_STEP);
                if words(c.percent) != format!("{percent}%") {
                    (self.on_change)(Change::Brightness(percent));
                }
                c.show_brightness(percent);
            }
            WM_NOTIFY => return self.told(window, l),
            _ => return None,
        }
        Some(1)
    }

    /// What the tabs and the list of desktops tell.
    fn told(&self, page: HWND, l: LPARAM) -> Option<isize> {
        let c = self.contents()?;
        // SAFETY: Windows passes a structure that starts with this, and goes on as each code has it.
        unsafe {
            let from = &*(l as *const NMHDR);
            if from.hwndFrom == c.tabs && from.code == TCN_SELCHANGE {
                c.turn_to(send(c.tabs, TCM_GETCURSEL, 0, 0).max(0) as usize);
                return Some(1);
            }
            if from.hwndFrom != c.desktops.list {
                return None;
            }
            let answer = |with: isize| {
                // DWLP_MSGRESULT.
                SetWindowLongPtrW(page, 0, with);
                Some(1)
            };
            match from.code {
                LVN_ITEMCHANGED => {
                    let item = &*(l as *const NMLISTVIEW);
                    let turned = (item.uNewState ^ item.uOldState) & LVIS_STATEIMAGEMASK != 0 && item.uOldState & LVIS_STATEIMAGEMASK != 0;
                    if !self.quiet.get() && item.iItem >= 0 {
                        if turned {
                            (self.on_change)(Change::Rotating(item.iItem as usize, c.desktops.takes_turns(item.iItem as usize)));
                        }
                        c.desktops.offer();
                    }
                    None
                }
                // FleetStrip's own keep their names: true stops the typing before it starts.
                LVN_BEGINLABELEDITW => {
                    let i = (*(l as *const NMLVDISPINFOW)).item.iItem;
                    let own = c.desktops.own.borrow().get(i as usize) != Some(&false);
                    answer(own as isize)
                }
                LVN_ENDLABELEDITW => {
                    let item = (*(l as *const NMLVDISPINFOW)).item;
                    if !item.pszText.is_null() {
                        let typed = windows_text(item.pszText);
                        let (i, typed) = (item.iItem as usize, typed.trim());
                        if !typed.is_empty() && c.desktops.names.borrow().get(i).is_some_and(|name| name != typed) {
                            (self.on_change)(Change::RenameDesktop(i, typed.to_string()));
                        }
                    }
                    // The name it gets comes with the next status: it may be a little other, as with a number after it.
                    answer(0)
                }
                _ => None,
            }
        }
    }
}

/// Text of Windows' own, up to its 0.
unsafe fn windows_text(s: *const u16) -> String {
    let mut n = 0;
    // SAFETY: the caller's text ends with a 0.
    unsafe {
        while *s.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    // SAFETY: what the window keeps is null, or the state its `SettingsWindow` holds until it takes the window away.
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        if state.is_null() { 0 } else { (*state).message(window, message, w, l).unwrap_or(0) }
    }
}

/// Gives the window the app's icon, for its title and the taskbar.
fn set_icon(window: HWND) {
    /// The version of icons `CreateIconFromResourceEx` takes, which may be PNG files.
    const VERSION: u32 = 0x0003_0000;
    for (which, side) in [(0, 32), (1, 128)] {
        let Some(png) = crate::icon::app(side).and_then(|p| p.encode_png().ok()) else { continue };
        // SAFETY: a PNG file of the length said. The icon stays as long as the program.
        let icon = unsafe { CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, VERSION, 0, 0, 0) };
        send(window, WM_SETICON, which, icon as isize);
    }
}

pub struct SettingsWindow {
    state: Rc<State>,
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        let window = self.state.window.get();
        if !window.is_null() {
            WINDOW.store(0, Ordering::Relaxed);
            // SAFETY: a window of our own, which forgets the state first; its pages go with the contents.
            unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, 0) };
            self.state.contents.replace(None);
            // SAFETY: as above.
            unsafe { DestroyWindow(window) };
        }
    }
}

impl SettingsWindow {
    /// The window, not open yet. `on_change` hears what is changed in it.
    pub fn new(on_change: impl Fn(Change) + 'static) -> Self {
        let state = State { on_change: Rc::new(on_change), window: Cell::new(null_mut()), contents: RefCell::new(None), status: RefCell::new(None), quiet: Cell::new(false) };
        Self { state: Rc::new(state) }
    }

    /// Opens the window, or brings it to the front.
    pub fn open(&mut self, s: &Status) {
        let st = &self.state;
        if st.window.get().is_null() {
            let window = empty_dialog(STYLE, WS_EX_CONTROLPARENT, null_mut(), Rc::as_ptr(st));
            if window.is_null() {
                return;
            }
            // SAFETY: a window of our own, whose contents are made for each scale.
            unsafe { SetDialogDpiChangeBehavior(window, DDC_DISABLE_ALL, DDC_DISABLE_ALL) };
            st.window.set(window);
            WINDOW.store(window as isize, Ordering::Relaxed);
            set_icon(window);
        }
        let window = st.window.get();
        if is_visible(window) {
            self.show(s);
        } else {
            let mut mouse = POINT::default();
            // SAFETY: a place for a point.
            unsafe { GetCursorPos(&mut mouse) };
            let screen = Screen::at((mouse.x as f64, mouse.y as f64)).or_else(Screen::main);
            st.follow(s, screen.map_or(1.0, |s| s.scale));
            // In the middle of the screen the mouse is on.
            if let (Some(screen), Some(c)) = (screen, st.contents()) {
                let (x, y) = screen.area().center();
                let at = |middle: f64, long: i32| (middle * screen.scale) as i32 - long / 2;
                // SAFETY: a window of our own.
                unsafe { SetWindowPos(window, HWND_TOP, at(x, c.size.0), at(y, c.size.1), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
            }
            show(window, true);
        }
        // SAFETY: a window of our own.
        unsafe { SetForegroundWindow(window) };
    }

    /// Brings the window up to date with `s` while it is open.
    pub fn show(&mut self, s: &Status) {
        let st = &self.state;
        if !st.window.get().is_null() && is_visible(st.window.get()) {
            let scale = st.contents().map_or(1.0, |c| c.scale);
            st.follow(s, scale);
        }
    }

    /// The window's number, for others to be put under it.
    pub fn number(&self) -> Option<isize> {
        Some(self.state.window.get() as isize).filter(|w| *w != 0)
    }

    /// Shows whether the app starts at login, after that was changed.
    pub fn show_login(&self) {
        if let Some(c) = self.state.contents() {
            c.show_login();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::PanelState;
    use crate::layout::Board;
    use crate::panel::models::{Identity, Wire};

    fn status() -> Status {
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

    #[test]
    fn what_is_set_in_it_is_told() {
        let changes: Rc<RefCell<Vec<Change>>> = Rc::default();
        let heard = changes.clone();
        let mut w = SettingsWindow::new(move |c| {
            if !matches!(c, Change::Front(_)) {
                heard.borrow_mut().push(c);
            }
        });
        let took = || std::mem::take(&mut *changes.borrow_mut());
        let mut s = status();
        w.open(&s);
        let c = w.state.contents().unwrap();
        assert!(is_visible(w.state.window.get()) && is_visible(c.pages[0]) && !is_visible(c.pages[1]));
        // Bringing it up to date tells of nothing.
        assert_eq!(took(), []);
        assert!(words(c.about).contains("4250315A"));
        assert_eq!(send(c.appearance.window, CB_GETCURSEL, 0, 0), 2);
        // The Mac's fonts give way to those in use here.
        let latin = send(c.latin.window, CB_GETCURSEL, 0, 0) as usize;
        assert_eq!(c.latin.values.borrow()[latin], Some(latin_in_use(&s.font)));

        // As a control tells its page of the user's doing.
        let tells = |page: usize, control: HWND, what: u32| {
            // SAFETY: a control of our own.
            let number = unsafe { GetDlgCtrlID(control) } as usize;
            send(c.pages[page], WM_COMMAND, (what as usize) << 16 | number, control as isize);
        };
        let choose = |page: usize, control: HWND, i: usize| {
            send(control, CB_SETCURSEL, i, 0);
            tells(page, control, CBN_SELCHANGE);
        };
        choose(0, c.language.window, 1);
        choose(0, c.appearance.window, 1);
        assert_eq!(took(), [Change::Language(Language::of(Lang::ALL[0])), Change::Appearance(Appearance::Light)]);
        let last = c.latin.values.borrow().len() - 1;
        choose(0, c.latin.window, last);
        assert_eq!(took(), [Change::Font(Script::Latin, None)]);
        choose(1, c.panels.window, 1);
        assert_eq!(took(), [Change::Panel("0416:5408".into())]);
        // The slider goes by its steps, and tells each once.
        for at in [62, 61, 48] {
            send(c.slider, TBM_SETPOS, 1, at);
            send(c.pages[1], WM_HSCROLL, 0, c.slider as isize);
        }
        assert_eq!((took(), words(c.percent)), (vec![Change::Brightness(60), Change::Brightness(50)], "50%".to_string()));
        check(c.rotate, true);
        tells(1, c.rotate, 0);
        assert_eq!(took(), [Change::Rotate(true)]);
        choose(2, c.window.window, 2);
        choose(2, c.window_opacity.window, 1);
        assert_eq!(took(), [Change::Window(WindowKind::Square), Change::WindowOpacity(75)]);

        check(c.codex[1], true);
        tells(4, c.codex[1], 0);
        assert_eq!(took(), [Change::Codex(ReplySettings { notify: false, sound: true })]);

        // The desktops: which take turns, their order, and names but for FleetStrip's own.
        let d = &c.desktops;
        assert_eq!([0, 1, 2].map(|i| d.takes_turns(i)), [true, false, true]);
        d.set_turns(1, true);
        assert_eq!(took(), [Change::Rotating(1, true)]);
        d.choose(2);
        tells(3, d.up, 0);
        tells(3, d.delete, 0);
        assert_eq!((took(), d.chosen()), (vec![Change::MoveDesktop(2, -1), Change::DeleteDesktop(1)], Some(1)));
        let typed = |i: i32, name: &str| {
            let mut name = wide(name);
            // SAFETY: plain values, and a text that outlives the call.
            unsafe {
                let mut told: NMLVDISPINFOW = std::mem::zeroed();
                told.hdr = NMHDR { hwndFrom: d.list, idFrom: 0, code: LVN_ENDLABELEDITW };
                told.item = LVITEMW { iItem: i, pszText: name.as_mut_ptr(), ..Default::default() };
                send(c.pages[3], WM_NOTIFY, 0, &raw const told as isize);
            }
        };
        typed(2, " 天气 ");
        typed(2, "桌面 3");
        typed(2, " ");
        assert_eq!(took(), [Change::RenameDesktop(2, "天气".into())]);

        // It follows what is changed elsewhere, on the tab it is on.
        c.turn_to(3);
        s.desktops.push("New".into());
        (s.builtin, s.rotating) = (vec![true, true, false, false], vec![true; 4]);
        s.brightness = 40;
        w.show(&s);
        assert_eq!((took(), words(c.percent)), (vec![], "40%".to_string()));
        assert_eq!((d.names.borrow().len(), d.takes_turns(3)), (4, true));
        // In another language it is made anew.
        s.lang = Lang::En;
        w.show(&s);
        let c = w.state.contents().unwrap();
        assert!(c.lang == Lang::En && is_visible(c.pages[3]) && !is_visible(c.pages[0]));
        send(w.state.window.get(), WM_COMMAND, IDCANCEL as usize, 0);
        assert!(!is_visible(w.state.window.get()));
        assert_eq!(took(), []);
    }
}
