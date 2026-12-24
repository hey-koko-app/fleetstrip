//! The floating window on Windows: borderless, above other windows, not in the
//! taskbar, and never taking the focus from the window in front. Its round
//! corners are part of the picture it shows, whose pixels each have an opacity
//! of their own (a layered window). It moves itself when dragged, snapping to
//! the edges of the screen. With the mouse over it, a close button shows on its
//! top-right corner and one that resizes it on its bottom-right one. A turn of
//! the wheel on it goes to another desktop. While a layout is edited, the mouse
//! works on that, the window moves only when dragged where there is no widget,
//! and a button on its top-left corner opens the gallery of widgets.
//!
//! Frames are in points, as in `floating`: pixels by the scale of the screen
//! the window is on, from the top left of the main screen, y growing downward.

use super::wide;
use crate::config::{WindowKind, WindowSettings};
use crate::floating::{self, Badge, Event, Frame, Pointer};
use crate::i18n::Strings;
use crate::render::{Rect, rounded};
use crate::theme::{DARK, Theme};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Once;
use std::time::{Duration, Instant};
use tiny_skia::{FillRule, FilterQuality, IntSize, Paint, Pattern, Pixmap, SpreadMode, Stroke, Transform};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW,
    HDC, HMONITOR, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CAPTURECHANGED, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

/// The mouse left the window; asked for with `TrackMouseEvent`.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// The screens changed: posted to the window by itself, to see to it once Windows is done telling.
const SCREENS_CHANGED: u32 = WM_APP + 1;
/// One notch of a mouse's wheel. Finer wheels and touchpads send parts of it.
const NOTCH: i32 = 120;
/// The least time between two switches by the wheel.
const WHEEL_PAUSE: Duration = Duration::from_millis(350);
/// How far the mouse goes with a button held, in points, before it drags instead of clicking.
const CLICK: f64 = 4.0;
/// Width of the window's border, in points at every size.
const OUTLINE: f64 = 1.0;

/// A screen: all of it and the part windows may use, in pixels, and how many pixels a point has.
#[derive(Clone, Copy)]
pub(super) struct Screen {
    all: Frame,
    work: Frame,
    pub scale: f64,
}

impl Screen {
    fn of(monitor: HMONITOR) -> Option<Self> {
        if monitor.is_null() {
            return None;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: a monitor Windows gave, and places of the right size to write to.
        unsafe {
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) != 0 {
                dpi = 96;
            }
        }
        let frame = |r: RECT| Frame::new(r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64);
        Some(Self { all: frame(info.rcMonitor), work: frame(info.rcWork), scale: (dpi as f64 / 96.0).max(0.5) })
    }

    /// The one with this pixel.
    pub fn at((x, y): (f64, f64)) -> Option<Self> {
        // SAFETY: a plain point.
        Self::of(unsafe { MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONULL) })
    }

    pub fn main() -> Option<Self> {
        // SAFETY: a plain point.
        Self::of(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
    }

    fn list() -> Vec<Self> {
        extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
            // SAFETY: the list `list` passed, which waits for this.
            unsafe { &mut *(list as *mut Vec<HMONITOR>) }.push(monitor);
            1
        }
        let mut found: Vec<HMONITOR> = Vec::new();
        // SAFETY: the callback only adds to the list, which outlives the call.
        unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut found as LPARAM) };
        found.into_iter().filter_map(Self::of).collect()
    }

    /// The part windows may use, in points.
    pub fn area(&self) -> Frame {
        scaled(self.work, 1.0 / self.scale)
    }
}

pub(super) fn scaled(f: Frame, k: f64) -> Frame {
    Frame::new(f.x * k, f.y * k, f.w * k, f.h * k)
}

/// Where the window is: in points, and how many pixels one has there.
#[derive(Clone, Copy)]
struct Place {
    frame: Frame,
    scale: f64,
}

impl Place {
    fn pixels(&self) -> Frame {
        let f = scaled(self.frame, self.scale);
        Frame::new(f.x.round(), f.y.round(), f.w.round().max(1.0), f.h.round().max(1.0))
    }

    fn center(&self) -> (f64, f64) {
        self.pixels().center()
    }

    /// The top-left corner as the settings keep it.
    fn saved(&self) -> (i32, i32) {
        (self.frame.x.round() as i32, self.frame.y.round() as i32)
    }

    /// Where a window of `w` x `h` points goes: where it was left if that is
    /// still on a screen, otherwise the top right corner of the main screen.
    fn first(saved: Option<(i32, i32)>, w: f64, h: f64) -> Self {
        if let Some((x, y)) = saved {
            let frame = Frame::new(x as f64, y as f64, w, h);
            for s in Screen::list() {
                let (cx, cy) = scaled(frame, s.scale).center();
                if s.all.contains(cx, cy) {
                    return Self { frame: floating::snap(frame, s.area()), scale: s.scale };
                }
            }
        }
        match Screen::main() {
            Some(s) => {
                let area = s.area();
                Self { frame: floating::snap(Frame::new(area.x + area.w - w, area.y, w, h), area), scale: s.scale }
            }
            None => Self { frame: Frame::new(0.0, 0.0, w, h), scale: 1.0 },
        }
    }
}

/// The window held with the mouse.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the mouse went down, in pixels, and where in the window, in points.
    mouse: (f64, f64),
    grab: (f64, f64),
    moved: bool,
}

/// A button on a corner held down; the one that resizes takes the corner along.
#[derive(Clone, Copy)]
struct Hold {
    badge: Badge,
    /// Where the mouse went down, in pixels, and how far from it the window's bottom-right corner was, in points.
    mouse: (f64, f64),
    grab: (f64, f64),
    /// The size last asked for, in percent.
    asked: u32,
    moved: bool,
}

/// A round button in a small window of its own, on a corner of the floating window and half outside it.
struct Corner {
    badge: Badge,
    window: Cell<HWND>,
    shown: Cell<bool>,
    /// Under the mouse, or held: drawn in colour.
    lit: Cell<bool>,
}

impl Corner {
    fn new(badge: Badge) -> Self {
        Self { badge, window: Cell::new(null_mut()), shown: Cell::new(false), lit: Cell::new(false) }
    }

    /// Where it is on a window at `place`, in pixels.
    fn pixels(&self, place: &Place) -> Frame {
        let f = place.pixels();
        let size = (floating::BADGE * place.scale).round();
        let (x, y) = match self.badge {
            Badge::Close => (f.x + f.w, f.y),
            Badge::Resize => (f.x + f.w, f.y + f.h),
            Badge::Add => (f.x, f.y),
        };
        Frame::new((x - size / 2.0).round(), (y - size / 2.0).round(), size, size)
    }
}

/// A layout being edited in the window.
#[derive(Clone, Copy)]
struct Edited {
    /// Where the window was before, to go back to, if it was shown.
    before: Option<Place>,
    /// The picture's size in layout units, and the percent of it asked for.
    picture: (u32, u32),
    percent: u32,
}

type Words = (fn(&[u32]) -> String, &'static str);

/// What the windows' messages and the app work on, both on the main thread.
/// Nothing in a RefCell stays borrowed while Windows is asked for something
/// that may send a message back.
struct State {
    on_event: Box<dyn Fn(Event)>,
    /// Null until the window first shows.
    window: Cell<HWND>,
    corners: [Corner; 3],
    /// Shows what the buttons do, once the mouse rests on them.
    tips: Cell<HWND>,
    /// What the resize button does, for the sizes there are, and the one for the gallery.
    words: Cell<Option<Words>>,
    settings: RefCell<Option<WindowSettings>>,
    /// The size in layout units of the panel's picture lying down, which the strip has.
    strip: Cell<(u32, u32)>,
    /// Kind and size it shows; `WindowKind::Off` while hidden.
    shown: Cell<(WindowKind, u32)>,
    /// The fraction of the picture's size it is shown at.
    fraction: Cell<f64>,
    editing: Cell<Option<Edited>>,
    /// Where it is, once it was anywhere.
    place: Cell<Place>,
    placed: Cell<bool>,
    /// The last picture, to draw the window at another size until the next comes.
    picture: RefCell<Option<Pixmap>>,
    theme: Cell<&'static Theme>,
    drag: Cell<Option<Drag>>,
    /// While a layout is edited: where the mouse went down, to move the window
    /// from there if that was on no widget.
    pressed: Cell<Option<Drag>>,
    hold: Cell<Option<Hold>>,
    /// The mouse is over the window: the buttons show.
    hover: Cell<bool>,
    /// The window it stays under for now, instead of being above all.
    under: Cell<Option<HWND>>,
    /// How far the wheel turned since it last switched, and when it last turned and switched.
    wheel: Cell<(i32, Option<Instant>, Option<Instant>)>,
    #[cfg(test)]
    mouse: Cell<Option<(f64, f64)>>,
}

impl State {
    /// Where the mouse is, in pixels.
    fn mouse(&self) -> (f64, f64) {
        #[cfg(test)]
        if let Some(p) = self.mouse.get() {
            return p;
        }
        let mut p = POINT::default();
        // SAFETY: a place for a point.
        unsafe { GetCursorPos(&mut p) };
        (p.x as f64, p.y as f64)
    }

    fn is_shown(&self) -> bool {
        self.shown.get().0 != WindowKind::Off
    }

    /// Whether the mouse is over the window or a button on it now.
    fn over(&self) -> bool {
        let (place, (x, y)) = (self.place.get(), self.mouse());
        self.is_shown() && (place.pixels().contains(x, y) || self.corners.iter().any(|c| c.shown.get() && c.pixels(&place).contains(x, y)))
    }

    /// Where the mouse is, as a fraction of the picture from its top left.
    fn point(&self) -> (f64, f64) {
        let (f, (x, y)) = (self.place.get().pixels(), self.mouse());
        (((x - f.x) / f.w).clamp(0.0, 1.0), ((y - f.y) / f.h).clamp(0.0, 1.0))
    }

    /// The picture's size in layout units.
    fn layout(&self) -> (u32, u32) {
        self.editing.get().map_or_else(|| floating::layout(self.shown.get().0, self.strip.get()), |e| e.picture)
    }

    /// The size shown, in percent of the picture's.
    fn percent(&self) -> u32 {
        self.editing.get().map_or(self.shown.get().1, |e| e.percent)
    }

    /// Where a window may be whose layout is edited, on the screen its top-left corner is on.
    fn edited_area(&self) -> Option<Frame> {
        let f = self.place.get().pixels();
        Screen::at((f.x + 1.0, f.y + 1.0)).map(|s| floating::edit_area(s.area()))
    }

    /// The sizes the window can have now, in percent of the picture's.
    fn offered(&self) -> Vec<u32> {
        match self.editing.get() {
            Some(e) => self.edited_area().map(|area| floating::edit_sizes(e.picture, area)).unwrap_or_default(),
            None => WindowSettings::SIZES.to_vec(),
        }
    }

    fn create(self: &Rc<Self>) {
        if !self.window.get().is_null() {
            return;
        }
        let main = make_window(null_mut(), Rc::as_ptr(self));
        self.window.set(main);
        for c in &self.corners {
            // Owned by the window, they stay above it.
            c.window.set(make_window(main, Rc::as_ptr(self)));
        }
        self.bring_up();
        // SAFETY: windows of our own, and a text that is copied.
        unsafe {
            let (style, ex) = (WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, WS_EX_TOPMOST | WS_EX_NOACTIVATE);
            let tips = CreateWindowExW(ex, TOOLTIPS_CLASSW, null(), style, 0, 0, 0, 0, main, null_mut(), GetModuleHandleW(null()), null());
            for c in self.corners.iter().filter(|c| c.badge != Badge::Close) {
                let tip = tip_of(c, main, &mut [0]);
                SendMessageW(tips, TTM_ADDTOOLW, 0, &raw const tip as LPARAM);
            }
            self.tips.set(tips);
        }
        self.tip();
    }

    /// Says in the buttons' tips what they do, for the sizes there are now.
    fn tip(&self) {
        let (tips, Some((resize, add))) = (self.tips.get(), self.words.get()) else { return };
        if tips.is_null() {
            return;
        }
        for c in self.corners.iter().filter(|c| c.badge != Badge::Close) {
            let mut words = wide(if c.badge == Badge::Add { add.to_string() } else { resize(&self.offered()) });
            let tip = tip_of(c, self.window.get(), &mut words);
            // SAFETY: windows of our own, and a text that is copied.
            unsafe { SendMessageW(tips, TTM_UPDATETIPTEXTW, 0, &raw const tip as LPARAM) };
        }
    }

    /// Puts the window above all others, or right under the one it stays under. The buttons go with it.
    fn bring_up(&self) {
        bring_up(self.window.get(), self.under.get());
        if self.under.get().is_none() {
            for c in self.corners.iter().filter(|c| !is_above_all(c.window.get())) {
                bring_up(c.window.get(), None);
            }
        }
    }

    /// Draws the last picture at the window's size and place, and shows it if it was not.
    fn draw(&self) {
        let (window, place) = (self.window.get(), self.place.get());
        if window.is_null() || !self.is_shown() {
            return;
        }
        let f = place.pixels();
        let radius = floating::corner_at(self.fraction.get()) * place.scale;
        // Opaque while its layout is edited, to see what one is doing.
        let settings = self.settings.borrow().as_ref().map_or(100, WindowSettings::opacity);
        let opacity = if self.editing.get().is_some() { 100 } else { settings };
        let pixels = self.picture.borrow().as_ref().and_then(|p| compose(p, (f.w as u32, f.h as u32), radius as f32, (OUTLINE * place.scale) as f32, self.theme.get()));
        let Some(pixels) = pixels else { return };
        put(window, &pixels, (f.x, f.y), opacity);
        show(window, true);
    }

    fn hide(&self) {
        if self.is_shown() {
            self.shown.set((WindowKind::Off, 0));
            self.hover.set(false);
            self.show_corners(false);
            show(self.window.get(), false);
            // Shown again, it starts with a new picture.
            self.picture.replace(None);
        }
    }

    fn draw_corner(&self, c: &Corner) {
        let place = self.place.get();
        let Some(p) = crate::screens::badge(c.badge, self.theme.get(), c.lit.get(), place.scale as f32) else { return };
        let f = c.pixels(&place);
        put(c.window.get(), &p, (f.x, f.y), 100);
    }

    /// Shows or hides the buttons: the one for the gallery only while a layout is edited.
    fn show_corners(&self, on: bool) {
        for c in &self.corners {
            let on = on && (c.badge != Badge::Add || self.editing.get().is_some());
            if on {
                let (x, y) = self.mouse();
                c.lit.set(self.hold.get().is_some_and(|h| h.badge == c.badge) || c.pixels(&self.place.get()).contains(x, y));
                self.draw_corner(c);
            } else {
                c.lit.set(false);
            }
            if c.shown.replace(on) != on {
                show(c.window.get(), on);
            }
        }
    }

    fn light(&self, c: &Corner, on: bool) {
        if c.lit.replace(on) != on && c.shown.get() {
            self.draw_corner(c);
        }
    }

    /// Puts the window at `place`. On a screen of another scale it has as many points as before, and other pixels.
    fn go(&self, place: Place) {
        let was = self.place.replace(place);
        if was.scale != place.scale || (was.frame.w, was.frame.h) != (place.frame.w, place.frame.h) {
            self.draw();
            for c in self.corners.iter().filter(|c| c.shown.get()) {
                self.draw_corner(c);
            }
        } else if was.frame != place.frame {
            let windows = self.corners.iter().filter(|c| c.shown.get()).map(|c| (c.window.get(), c.pixels(&place)));
            for (window, f) in std::iter::once((self.window.get(), place.pixels())).chain(windows) {
                // SAFETY: windows of our own.
                unsafe { SetWindowPos(window, null_mut(), f.x as i32, f.y as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
            }
        }
        if was.scale != place.scale {
            (self.on_event)(Event::Backing(place.scale));
        }
    }

    /// Notes what the window shows, as `s` has it. Its size for that, in points.
    fn set_shown(&self, s: &WindowSettings) -> (f64, f64) {
        self.shown.set((s.show, (s.fraction() * 100.0).round() as u32));
        self.fraction.set(s.fraction());
        floating::size(s, self.strip.get())
    }

    /// The window goes with the mouse, which holds it.
    fn drag_window(&self, mut drag: Drag) {
        let ((x, y), was) = (self.mouse(), self.place.get());
        if !drag.moved && (x - drag.mouse.0).hypot(y - drag.mouse.1) < CLICK * was.scale {
            return;
        }
        drag.moved = true;
        self.drag.set(Some(drag));
        let screen = Screen::at((x, y));
        let scale = screen.map_or(was.scale, |s| s.scale);
        let wanted = Frame { x: x / scale - drag.grab.0, y: y / scale - drag.grab.1, ..was.frame };
        self.go(Place { frame: screen.map_or(wanted, |s| floating::snap(wanted, self.room(s))), scale });
    }

    /// The part of a screen the window may take: with a layout edited, less the room for the buttons on its corners.
    fn room(&self, s: Screen) -> Frame {
        if self.editing.get().is_some() { floating::edit_area(s.area()) } else { s.area() }
    }

    /// The bottom-right corner goes with the mouse, which holds it: asks for the size nearest to it.
    fn stretch(&self, mut hold: Hold) {
        let ((x, y), place) = (self.mouse(), self.place.get());
        if !hold.moved && (x - hold.mouse.0).hypot(y - hold.mouse.1) < CLICK * place.scale {
            return;
        }
        hold.moved = true;
        let (w, h) = (x / place.scale + hold.grab.0 - place.frame.x, y / place.scale + hold.grab.1 - place.frame.y);
        let size = floating::size_for(self.layout(), w, h, &self.offered());
        let asked = std::mem::replace(&mut hold.asked, size);
        self.hold.set(Some(hold));
        if size != asked {
            (self.on_event)(Event::Resize(size));
        }
    }

    /// Which way a turn of the wheel goes: down or to the right to the next desktop.
    fn turned(&self, by: i32) -> Option<i32> {
        let now = Instant::now();
        let (gone, turned, switched) = self.wheel.get();
        let ago = |t: Option<Instant>| t.map_or(Duration::MAX, |t| now - t);
        if ago(switched) < WHEEL_PAUSE {
            self.wheel.set((0, Some(now), switched));
            return None;
        }
        // What was left of a turn long ago does not count.
        let gone = by + if ago(turned) < Duration::from_secs(1) { gone } else { 0 };
        if gone.abs() < NOTCH {
            self.wheel.set((gone, Some(now), switched));
            return None;
        }
        self.wheel.set((0, Some(now), Some(now)));
        Some(gone.signum())
    }

    /// The screens, their scale or the taskbar changed: the window stays on one, near where it was.
    fn screens_changed(&self) {
        if !self.is_shown() {
            return;
        }
        let was = self.place.get();
        let Some(s) = Screen::at(was.center()).or_else(Screen::main) else { return };
        let k = was.scale / s.scale;
        let frame = Frame { x: was.frame.x * k, y: was.frame.y * k, ..was.frame };
        self.go(Place { frame: floating::snap(frame, self.room(s)), scale: s.scale });
    }

    /// A message to the window or a button on it; None for what Windows does by itself.
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let turn = |w: WPARAM| (w >> 16) as u16 as i16 as i32;
        match message {
            // A click leaves the focus where it is.
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED if window == self.window.get() => {
                // SAFETY: a message without anything to point to.
                unsafe { PostMessageW(window, SCREENS_CHANGED, 0, 0) };
                // `go` sees to the size: Windows is not to.
                return (message == WM_DPICHANGED).then_some(0);
            }
            SCREENS_CHANGED => self.screens_changed(),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if self.editing.get().is_some() => {}
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let by = if message == WM_MOUSEWHEEL { -turn(w) } else { turn(w) };
                if let Some(way) = self.turned(by) {
                    (self.on_event)(Event::Swipe(way));
                }
            }
            // The mouse was taken away, as by another window coming to the front.
            WM_CAPTURECHANGED if l != window as LPARAM => {
                self.drag.set(None);
                self.hold.set(None);
                // A widget held is let go where it is.
                if self.pressed.take().is_some() {
                    (self.on_event)(Event::Pointer(Pointer::Up, self.point()));
                }
            }
            _ => match self.corners.iter().find(|c| c.window.get() == window) {
                Some(c) => return self.corner_message(c, message),
                None => return self.window_message(message),
            },
        }
        Some(0)
    }

    fn window_message(&self, message: u32) -> Option<LRESULT> {
        let window = self.window.get();
        match message {
            WM_LBUTTONDOWN => {
                let ((x, y), place) = (self.mouse(), self.place.get());
                let grab = (x / place.scale - place.frame.x, y / place.scale - place.frame.y);
                let drag = Some(Drag { mouse: (x, y), grab, moved: false });
                if self.editing.get().is_some() {
                    self.pressed.set(drag);
                    (self.on_event)(Event::Pointer(Pointer::Down, self.point()));
                } else {
                    self.drag.set(drag);
                }
                // SAFETY: a window of our own.
                unsafe { SetCapture(window) };
            }
            WM_MOUSEMOVE => match self.drag.get() {
                Some(drag) => self.drag_window(drag),
                None if self.pressed.get().is_some() => (self.on_event)(Event::Pointer(Pointer::Drag, self.point())),
                None if self.editing.get().is_some() => {
                    tell_leaving(window);
                    (self.on_event)(Event::Pointer(Pointer::Move, self.point()));
                }
                None => {
                    tell_leaving(window);
                    if !self.hover.get() {
                        (self.on_event)(Event::Hover(true));
                    }
                }
            },
            WM_LBUTTONUP => {
                // Letting go of the mouse forgets the drag.
                let (drag, pressed) = (self.drag.take(), self.pressed.take());
                // SAFETY: only lets go of the mouse.
                unsafe { ReleaseCapture() };
                if self.editing.get().is_some() {
                    // A window moved while editing stays only until editing ends: nothing to keep.
                    if drag.is_some() || pressed.is_some() {
                        (self.on_event)(Event::Pointer(Pointer::Up, self.point()));
                    }
                    return Some(0);
                }
                match drag {
                    Some(d) if d.moved => (self.on_event)(Event::Moved(self.place.get().saved())),
                    Some(_) => (self.on_event)(Event::Click(self.point())),
                    None => {}
                }
            }
            WM_RBUTTONUP => (self.on_event)(Event::Menu(self.point())),
            WM_MOUSELEAVE => {
                if self.editing.get().is_some() {
                    (self.on_event)(Event::Pointer(Pointer::Leave, (0.0, 0.0)));
                }
                (self.on_event)(Event::Hover(self.over()));
            }
            _ => return None,
        }
        Some(0)
    }

    fn corner_message(&self, c: &Corner, message: u32) -> Option<LRESULT> {
        let on_it = || {
            let ((x, y), f) = (self.mouse(), c.pixels(&self.place.get()));
            let (cx, cy) = f.center();
            (x - cx).hypot(y - cy) <= f.w / 2.0
        };
        match message {
            WM_LBUTTONDOWN => {
                let ((x, y), place) = (self.mouse(), self.place.get());
                let f = place.frame;
                let grab = (f.x + f.w - x / place.scale, f.y + f.h - y / place.scale);
                self.hold.set(Some(Hold { badge: c.badge, mouse: (x, y), grab, asked: self.percent(), moved: false }));
                self.light(c, true);
                // SAFETY: a window of our own.
                unsafe { SetCapture(c.window.get()) };
            }
            WM_MOUSEMOVE => match self.hold.get() {
                Some(hold) if hold.badge == Badge::Resize => self.stretch(hold),
                Some(_) => self.light(c, on_it()),
                None => {
                    tell_leaving(c.window.get());
                    self.light(c, true);
                    if !self.hover.get() {
                        (self.on_event)(Event::Hover(true));
                    }
                }
            },
            WM_LBUTTONUP => {
                let (hold, on) = (self.hold.take(), on_it());
                // SAFETY: only lets go of the mouse.
                unsafe { ReleaseCapture() };
                self.light(c, on);
                match hold {
                    // The mouse may have ended up outside the window it made smaller.
                    Some(h) if h.moved => (self.on_event)(Event::Hover(self.over())),
                    Some(h) if on && h.badge == Badge::Resize => (self.on_event)(Event::Sizes),
                    // Let go on the button, not after sliding off it: clicked.
                    Some(h) if on => (self.on_event)(if h.badge == Badge::Add { Event::Add } else { Event::Close }),
                    _ => {}
                }
            }
            WM_MOUSELEAVE => {
                // Held, it stays lit: the corner catches up with the mouse from one size to the next.
                self.light(c, self.hold.get().is_some());
                (self.on_event)(Event::Hover(self.over()));
            }
            _ => return None,
        }
        Some(0)
    }
}

/// Puts a window of ours above all others, or right under the one given.
pub(super) fn bring_up(window: HWND, under: Option<HWND>) {
    if window.is_null() {
        return;
    }
    // SAFETY: a window of our own. After an ordinary window, it is no longer one above all.
    let put = |after: HWND| unsafe { SetWindowPos(window, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    put(under.unwrap_or(HWND_TOPMOST));
    // Seen once not to be heeded on a busy machine; asked anew from the start, or
    // the window would stay behind the others from then on.
    if under.is_none() && !is_above_all(window) {
        put(HWND_NOTOPMOST);
        put(HWND_TOPMOST);
    }
}

/// Whether a window is one of those above all others.
fn is_above_all(window: HWND) -> bool {
    // SAFETY: only asks; of no window, it is not.
    unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}

/// Whether a window shows, wherever that is: over SSH there is no desktop to be seen on.
pub(super) fn is_visible(window: HWND) -> bool {
    // SAFETY: a window of our own.
    unsafe { GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_VISIBLE != 0 }
}

/// Shows or hides a window of ours, if it is not already, leaving the focus and
/// the order of the windows alone. `ShowWindow` does as the program's starter asks
/// the first time, which may be to hide it.
pub(super) fn show(window: HWND, on: bool) {
    if is_visible(window) != on {
        let how = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        // SAFETY: a window of our own.
        unsafe { SetWindowPos(window, null_mut(), 0, 0, 0, 0, how | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
    }
}

/// Shows a menu on `window` with `menu`. That takes the focus, as a menu has
/// to; once it is closed, the window that had it gets it back.
pub fn with_menu(window: *const c_void, menu: impl FnOnce(isize)) {
    // SAFETY: only asks for windows, which may be gone by the time they are used: then nothing happens.
    unsafe {
        let before = GetForegroundWindow();
        menu(window as isize);
        if !before.is_null() && GetForegroundWindow() as *const c_void == window {
            SetForegroundWindow(before);
        }
    }
}

/// A button's tip, as the window that shows them takes it.
fn tip_of(c: &Corner, main: HWND, words: &mut [u16]) -> TTTOOLINFOW {
    TTTOOLINFOW {
        // Less the last field, which versions of the controls before the themes do not know.
        cbSize: (size_of::<TTTOOLINFOW>() - size_of::<*mut c_void>()) as u32,
        // It hears of the mouse by itself.
        uFlags: TTF_IDISHWND | TTF_SUBCLASS,
        hwnd: main,
        uId: c.window.get() as usize,
        lpszText: words.as_mut_ptr(),
        ..Default::default()
    }
}

/// Has Windows tell once the mouse leaves the window.
pub(super) fn tell_leaving(window: HWND) {
    let mut ask = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
    // SAFETY: a window of our own.
    unsafe { TrackMouseEvent(&mut ask) };
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: what the window keeps is null, or the state its `FloatingWindow` holds until it takes the window away.
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        let done = if state.is_null() { None } else { (*state).message(window, message, w, l) };
        done.unwrap_or_else(|| DefWindowProcW(window, message, w, l))
    }
}

/// A window that goes with the mouse, which it is no target for: to show what the mouse carries. Hidden.
pub(super) fn make_carried() -> HWND {
    let window = make_window(null_mut(), null());
    // SAFETY: a window of our own.
    unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, GetWindowLongPtrW(window, GWL_EXSTYLE) | WS_EX_TRANSPARENT as isize) };
    window
}

/// A window without a frame, hidden, above all others and in no taskbar, that never takes the focus.
fn make_window(owner: HWND, state: *const State) -> HWND {
    static CLASS: Once = Once::new();
    let class = wide("FleetStrip floating window");
    // SAFETY: the class lives as long as the program; its name is copied.
    unsafe {
        let instance = GetModuleHandleW(null());
        CLASS.call_once(|| {
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, hCursor: arrow, lpszClassName: class.as_ptr(), ..Default::default() });
        });
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, class.as_ptr(), wide("FleetStrip").as_ptr(), WS_POPUP, 0, 0, 0, 0, owner, null_mut(), instance, null());
        if !window.is_null() {
            SetWindowLongPtrW(window, GWLP_USERDATA, state as isize);
        }
        window
    }
}

/// The picture at `size` pixels, cut to round corners, with a border over its edge.
fn compose(picture: &Pixmap, (w, h): (u32, u32), radius: f32, line: f32, theme: &Theme) -> Option<Pixmap> {
    let near = |a: u32, b: u32| a.abs_diff(b) <= 1;
    // A pixel more or less is how either was rounded: then the picture's own size, to be sharp.
    let exact = near(w, picture.width()) && near(h, picture.height());
    let (w, h) = if exact { (picture.width(), picture.height()) } else { (w, h) };
    let mut out = Pixmap::new(w, h)?;
    let fit = Transform::from_scale(w as f32 / picture.width() as f32, h as f32 / picture.height() as f32);
    let quality = if exact { FilterQuality::Nearest } else { FilterQuality::Bilinear };
    let mut paint = Paint { shader: Pattern::new(picture.as_ref(), SpreadMode::Pad, quality, 1.0, fit), anti_alias: true, ..Default::default() };
    let all = Rect::new(0.0, 0.0, w as f32, h as f32);
    out.fill_path(&rounded(all, radius)?, &paint, FillRule::Winding, Transform::identity(), None);
    let half = line / 2.0;
    let edge = Rect::new(half, half, all.w - line, all.h - line);
    paint.set_color(theme.outline.color());
    out.stroke_path(&rounded(edge, radius - half)?, &paint, &Stroke { width: line, ..Default::default() }, Transform::identity(), None);
    Some(out)
}

/// Gives a window these pixels at this place, as opaque as said, in percent.
pub(super) fn put(window: HWND, p: &Pixmap, (x, y): (f64, f64), opacity: u32) {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        // From the top down.
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    };
    // SAFETY: the bitmap has four bytes for each pixel of `p`; everything made is freed, the bitmap once it is out of use.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut bits: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(dc, &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bitmap.is_null() && !bits.is_null() {
            let to = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (w * h) as usize);
            for (to, from) in to.iter_mut().zip(p.pixels()) {
                *to = [from.blue(), from.green(), from.red(), from.alpha()];
            }
            let old = SelectObject(dc, bitmap);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (opacity.min(100) * 255 / 100) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
            let (at, size, from) = (POINT { x: x as i32, y: y as i32 }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
            UpdateLayeredWindow(window, null_mut(), &at, &size, dc, &from, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
    }
}

pub struct FloatingWindow {
    state: Rc<State>,
}

impl Drop for FloatingWindow {
    fn drop(&mut self) {
        let s = &self.state;
        for window in s.corners.iter().map(|c| c.window.get()).chain([s.window.get()]).filter(|w| !w.is_null()) {
            // SAFETY: windows of our own, which forget the state first.
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                DestroyWindow(window);
            }
        }
    }
}

impl FloatingWindow {
    /// Must be made on the thread whose event loop hears the windows.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        let state = State {
            on_event: Box::new(on_event),
            window: Cell::new(null_mut()),
            corners: [Corner::new(Badge::Close), Corner::new(Badge::Resize), Corner::new(Badge::Add)],
            tips: Cell::new(null_mut()),
            words: Cell::new(None),
            settings: RefCell::new(None),
            strip: Cell::new((crate::screens::WIDTH, crate::screens::HEIGHT)),
            shown: Cell::new((WindowKind::Off, 0)),
            fraction: Cell::new(1.0),
            editing: Cell::new(None),
            placed: Cell::new(false),
            place: Cell::new(Place { frame: Frame::new(0.0, 0.0, 0.0, 0.0), scale: 1.0 }),
            picture: RefCell::new(None),
            theme: Cell::new(&DARK),
            drag: Cell::new(None),
            pressed: Cell::new(None),
            hold: Cell::new(None),
            hover: Cell::new(false),
            under: Cell::new(None),
            wheel: Cell::new((0, None, None)),
            #[cfg(test)]
            mouse: Cell::new(None),
        };
        Self { state: Rc::new(state) }
    }

    /// Speaks the user's language in the buttons' tips.
    pub fn set_language(&mut self, t: &Strings) {
        self.state.words.set(Some((t.window_resize_tip, t.add_widget)));
        self.state.tip();
    }

    /// Keeps the window right under the one with this number, or with None above all others again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        self.state.under.set(other.map(|w| w as HWND));
        self.state.bring_up();
    }

    /// Shows, hides, resizes or places the window as the settings say. Where it
    /// was left is read only when it first appears; after that the window itself
    /// knows, also while hidden, so it comes back to the edges it was snapped to.
    /// `strip` is the size in layout units of the panel's picture lying down.
    pub fn apply(&mut self, s: &WindowSettings, strip: (u32, u32)) {
        let st = &self.state;
        let before = st.settings.replace(Some(s.clone()));
        let same_strip = st.strip.replace(strip) == strip;
        if st.editing.get().is_some() {
            return;
        }
        if s.show == WindowKind::Off {
            st.hide();
            return;
        }
        let shown = (s.show, (s.fraction() * 100.0).round() as u32);
        if st.shown.get() == shown && (same_strip || s.show == WindowKind::Square) {
            if before.is_some_and(|b| b.opacity() != s.opacity()) {
                st.draw();
            }
            return;
        }
        st.create();
        let (w, h) = st.set_shown(s);
        let place = if !st.placed.replace(true) {
            Place::first(s.position, w, h)
        } else {
            let was = st.place.get();
            let screen = Screen::at(was.center()).or_else(Screen::main);
            let area = screen.map_or(was.frame, |s| s.area());
            Place { frame: floating::resized(was.frame, w, h, area), scale: screen.map_or(was.scale, |s| s.scale) }
        };
        st.place.set(place);
        st.draw();
        if st.hover.get() {
            st.show_corners(true);
        }
        // The next picture is made for this, and comes at once.
        (st.on_event)(Event::Backing(place.scale));
        if s.position != Some(place.saved()) {
            (st.on_event)(Event::Moved(place.saved()));
        }
    }

    /// Shows a picture of `size` (in layout units) whose layout is being
    /// edited, at the size last chosen for that if the screen has room for it,
    /// and the mouse then edits it; None goes back to what the settings say.
    /// Returns the fraction of the picture's size it is shown at.
    pub fn edit(&mut self, size: Option<(u32, u32)>) -> f64 {
        let st = self.state.clone();
        let Some((w, h)) = size else {
            let Some(edited) = st.editing.take() else { return 1.0 };
            st.pressed.set(None);
            st.hide();
            // Not shown before, it goes where it was left, and not where the layout was.
            st.placed.set(edited.before.is_some());
            if let Some(place) = edited.before {
                st.place.set(place);
            }
            st.tip();
            let settings = st.settings.borrow().clone();
            if let Some(s) = settings {
                self.apply(&s, st.strip.get());
            }
            return 1.0;
        };
        st.create();
        let was = st.place.get();
        let before = match st.editing.get() {
            Some(edited) => edited.before,
            None => st.is_shown().then_some(was),
        };
        let screen = if st.is_shown() { Screen::at(was.center()) } else { None }.or_else(Screen::main);
        let (whole, scale) = screen.map_or((Frame::new(0.0, 0.0, w as f64, h as f64), 1.0), |s| (s.area(), s.scale));
        let (cx, cy) = if st.is_shown() { scaled(was.frame, was.scale / scale).center() } else { whole.center() };
        let area = floating::edit_area(whole);
        let wished = st.settings.borrow().as_ref().and_then(|s| s.edit_size);
        let percent = floating::edit_size((w, h), area, wished);
        let fraction = floating::edit_fraction((w, h), area, percent);
        let (fw, fh) = (w as f64 * fraction, h as f64 * fraction);
        st.editing.set(Some(Edited { before, picture: (w, h), percent }));
        st.shown.set((WindowKind::Strip, 0));
        st.fraction.set(fraction);
        // The next picture is of this layout, and comes at once: the last may have another shape.
        st.picture.replace(None);
        st.place.set(Place { frame: floating::snap(Frame::new(cx - fw / 2.0, cy - fh / 2.0, fw, fh), area), scale });
        // The buttons stay while editing, whatever the mouse does.
        st.hover.set(false);
        st.show_corners(true);
        st.tip();
        (st.on_event)(Event::Backing(scale));
        fraction
    }

    /// While a layout is edited: the mouse went down on no widget, so the
    /// window moves with it from where it went down, until it comes up.
    pub fn move_with_mouse(&mut self) {
        if self.state.editing.get().is_some() {
            self.state.drag.set(self.state.pressed.take());
        }
    }

    /// While a layout is edited: shows it at `percent` of the picture's size,
    /// keeping the window's top-left corner where the screen has room. Returns
    /// the fraction it is shown at, or None if it is not being edited.
    pub fn resize_edited(&mut self, percent: u32) -> Option<f64> {
        let st = &self.state;
        let (edited, area) = (st.editing.get()?, st.edited_area()?);
        let (w, h) = edited.picture;
        let percent = floating::edit_size(edited.picture, area, Some(percent));
        let fraction = floating::edit_fraction(edited.picture, area, percent);
        let was = st.place.get();
        let frame = Frame { w: w as f64 * fraction, h: h as f64 * fraction, ..was.frame };
        st.editing.set(Some(Edited { percent, ..edited }));
        st.fraction.set(fraction);
        st.go(Place { frame: floating::snap(frame, area), ..was });
        // Until the settings say so too, for a switch to another picture.
        if let Some(s) = st.settings.borrow_mut().as_mut() {
            s.edit_size = Some(percent);
        }
        Some(fraction)
    }

    /// The sizes the window can have, in percent of the picture's, each with
    /// whether it is offered and whether it is the one shown. While a layout is
    /// edited, those the screen has no room for are not offered.
    pub fn sizes(&self) -> Vec<(u32, bool, bool)> {
        let (shown, offered) = (self.state.percent(), self.state.offered());
        let all = if self.state.editing.get().is_some() { WindowSettings::EDIT_SIZES } else { WindowSettings::SIZES };
        all.map(|s| (s, offered.contains(&s), s == shown)).to_vec()
    }

    pub fn show_picture(&mut self, rgba: Vec<u8>, width: u32, height: u32, theme: &'static Theme) {
        // A picture still on its way when the window was hidden.
        if !self.state.is_shown() {
            return;
        }
        let Some(p) = IntSize::from_wh(width, height).and_then(|size| Pixmap::from_vec(rgba, size)) else { return };
        self.state.picture.replace(Some(p));
        self.state.theme.set(theme);
        self.state.draw();
    }

    /// The mouse came over the window or a button on it, or left them all:
    /// shows or hides the buttons on the corners. They stay while the resize
    /// button is held, for the corner only catches up with the mouse from one
    /// size to the next, and all the while a layout is edited.
    pub fn hover(&mut self, over: bool) {
        let st = &self.state;
        if st.editing.get().is_some() {
            return;
        }
        let over = (over || st.hold.get().is_some()) && st.is_shown();
        if st.hover.replace(over) != over {
            st.show_corners(over);
        }
    }

    /// Shows or hides the buttons for where the mouse is now, when no event
    /// says so: the window changed under it, or a menu had the mouse.
    pub fn find_mouse(&mut self) {
        let over = self.state.over();
        self.hover(over);
    }

    /// Resizes the window, by the button on its corner, to `percent` of the
    /// picture's size at once, keeping its top-left corner; the settings
    /// then follow. Returns whether it did (not while a layout is edited).
    pub fn resize(&mut self, percent: u32) -> bool {
        let st = &self.state;
        let Some(mut s) = st.settings.borrow().clone().filter(|_| st.is_shown() && st.editing.get().is_none()) else { return false };
        s.size = percent;
        let (w, h) = st.set_shown(&s);
        let was = st.place.get();
        let corner = was.pixels();
        let frame = Frame { w, h, ..was.frame };
        let frame = Screen::at((corner.x + 1.0, corner.y + 1.0)).map_or(frame, |sc| floating::snap(frame, sc.area()));
        st.go(Place { frame, ..was });
        let position = st.place.get().saved();
        if s.position != Some(position) {
            s.position = Some(position);
            (st.on_event)(Event::Moved(position));
        }
        st.settings.replace(Some(s));
        self.find_mouse();
        true
    }

    /// The window to anchor a context menu to.
    pub fn view(&self) -> Option<*const c_void> {
        Some(self.state.window.get() as *const c_void).filter(|w| !w.is_null())
    }

    /// Where the window is on the screen, in pixels, y growing downward.
    pub fn frame(&self) -> Option<Frame> {
        self.state.is_shown().then(|| self.state.place.get().pixels())
    }

    /// Where the point `middle` of the screen is, as a fraction of the picture
    /// from its top left, if the mouse at `mouse` is over the window. In pixels.
    pub fn picture_point(&self, mouse: (f64, f64), middle: (f64, f64)) -> Option<(f64, f64)> {
        let f = self.frame().filter(|f| f.contains(mouse.0, mouse.1))?;
        Some(((middle.0 - f.x) / f.w, (middle.1 - f.y) / f.h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Controls::TTM_GETTEXTW;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    const STRIP: (u32, u32) = (1067, 400);

    fn picture(w: u32, h: u32) -> Vec<u8> {
        [10, 200, 30, 255].repeat((w * h) as usize)
    }

    fn rect(window: HWND) -> (i32, i32, i32, i32) {
        let mut r = RECT::default();
        // SAFETY: a window of our own.
        unsafe { GetWindowRect(window, &mut r) };
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    #[test]
    fn the_picture_is_cut_to_round_corners_with_a_border() {
        let p = Pixmap::from_vec(picture(200, 100), IntSize::from_wh(200, 100).unwrap()).unwrap();
        let out = compose(&p, (201, 100), 20.0, 1.0, &DARK).unwrap();
        // A pixel off is the picture's own size.
        assert_eq!((out.width(), out.height()), (200, 100));
        assert_eq!(out.pixel(0, 0).unwrap().alpha(), 0);
        let middle = out.pixel(100, 50).unwrap();
        assert_eq!((middle.red(), middle.green(), middle.blue(), middle.alpha()), (10, 200, 30, 255));
        let edge = out.pixel(100, 0).unwrap();
        assert!(edge.red() > 10 && edge.alpha() == 255);
        let larger = compose(&p, (400, 200), 20.0, 1.0, &DARK).unwrap();
        assert_eq!((larger.width(), larger.pixel(200, 100).unwrap().green()), (400, 200));
    }

    #[test]
    fn the_window_goes_with_the_mouse_and_takes_the_sizes_there_are() {
        let Some(screen) = Screen::main() else { return };
        let events: Rc<RefCell<Vec<Event>>> = Rc::default();
        let heard = events.clone();
        let mut w = FloatingWindow::new(move |e| heard.borrow_mut().push(e));
        let took = || std::mem::take(&mut *events.borrow_mut());
        let s = WindowSettings { show: WindowKind::Square, size: 50, ..Default::default() };
        w.apply(&s, STRIP);
        let st = w.state.clone();
        let (main, area, k) = (st.window.get(), screen.area(), screen.scale);
        // In the top right corner at first, and without a picture not to be seen.
        assert_eq!(st.place.get().frame, Frame::new(area.x + area.w - 208.0, area.y + 8.0, 200.0, 200.0));
        assert!(matches!(took()[..], [Event::Backing(b), Event::Moved(_)] if b == k));
        let visible = is_visible;
        assert!(!visible(main));
        let px = (200.0 * k).round() as u32;
        w.show_picture(picture(px, px), px, px, &DARK);
        let f = st.place.get().pixels();
        assert!(visible(main));
        assert_eq!(rect(main), (f.x as i32, f.y as i32, px as i32, px as i32));

        // SAFETY: windows of our own.
        let send = |window, message, w| unsafe { SendMessageW(window, message, w, 0) };
        let mouse = |x: f64, y: f64| st.mouse.set(Some((x * k, y * k)));
        // Dragged to the middle, where it is free.
        let (x, y) = (st.place.get().frame.x, st.place.get().frame.y);
        mouse(x + 50.0, y + 60.0);
        send(main, WM_LBUTTONDOWN, 0);
        mouse(300.0 + 50.0, 250.0 + 60.0);
        send(main, WM_MOUSEMOVE, 0);
        send(main, WM_LBUTTONUP, 0);
        assert_eq!(took(), [Event::Moved((300, 250))]);
        assert_eq!((rect(main).0, rect(main).1), ((300.0 * k).round() as i32, (250.0 * k).round() as i32));
        // Not moved, it was clicked: here in the middle of the picture.
        mouse(400.0, 350.0);
        send(main, WM_LBUTTONDOWN, 0);
        send(main, WM_LBUTTONUP, 0);
        assert_eq!(took(), [Event::Click((0.5, 0.5))]);
        send(main, WM_RBUTTONUP, 0);
        assert_eq!(took(), [Event::Menu((0.5, 0.5))]);
        // One notch down is the next desktop; another right after it is too soon.
        send(main, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        send(main, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        assert_eq!(took(), [Event::Swipe(1)]);

        // The buttons come with the mouse.
        send(main, WM_MOUSEMOVE, 0);
        assert_eq!(took(), [Event::Hover(true)]);
        w.hover(true);
        let [close, resize, add] = [0, 1, 2].map(|i: usize| st.corners[i].window.get());
        assert!(visible(close) && visible(resize) && !visible(add));
        // The corner dragged to where three quarters is the nearest size.
        mouse(500.0, 450.0);
        send(resize, WM_LBUTTONDOWN, 0);
        mouse(590.0, 540.0);
        send(resize, WM_MOUSEMOVE, 0);
        assert_eq!(took(), [Event::Resize(75)]);
        assert!(w.resize(75));
        assert_eq!(st.place.get().frame, Frame::new(300.0, 250.0, 300.0, 300.0));
        assert_eq!(rect(main).2, (300.0 * k).round() as i32);
        send(resize, WM_LBUTTONUP, 0);
        assert_eq!(took(), [Event::Moved((300, 250)), Event::Hover(true)]);
        assert_eq!(w.sizes(), [(75, true, true), (50, true, false), (25, true, false)]);
        // Clicked, it asks for the menu of sizes; the other closes.
        mouse(600.0, 550.0);
        send(resize, WM_LBUTTONDOWN, 0);
        send(resize, WM_LBUTTONUP, 0);
        mouse(600.0, 250.0);
        send(close, WM_LBUTTONDOWN, 0);
        send(close, WM_LBUTTONUP, 0);
        assert_eq!(took(), [Event::Sizes, Event::Close]);

        // Off, and on again where it was, the strip about the same middle.
        w.apply(&WindowSettings { size: 75, ..Default::default() }, STRIP);
        assert!(!visible(main) && !visible(close));
        took();
        w.apply(&WindowSettings { show: WindowKind::Strip, size: 25, ..Default::default() }, STRIP);
        let f = st.place.get().frame;
        assert_eq!((f.w, f.h, f.center()), (266.75, 100.0, (450.0, 400.0)));
        assert!(!visible(main));
    }

    #[test]
    fn a_place_left_on_no_screen_is_not_gone_back_to() {
        let Some(screen) = Screen::main() else { return };
        let area = screen.area();
        let at = |saved| Place::first(saved, 200.0, 200.0).frame;
        assert_eq!(at(Some((-90_000, 0))), at(None));
        assert_eq!(at(Some((300, 250))), Frame::new(300.0, 250.0, 200.0, 200.0));
        assert_eq!(at(None).y, area.y + floating::GAP);
    }

    #[test]
    fn a_layout_is_edited_large_with_the_mouse_at_work_on_it() {
        if Screen::main().is_none() {
            return;
        }
        let events: Rc<RefCell<Vec<Event>>> = Rc::default();
        let heard = events.clone();
        let mut w = FloatingWindow::new(move |e| heard.borrow_mut().push(e));
        let took = || std::mem::take(&mut *events.borrow_mut());
        let s = WindowSettings { show: WindowKind::Square, size: 25, position: Some((300, 250)), ..Default::default() };
        w.apply(&s, STRIP);
        let st = w.state.clone();
        let before = st.place.get().frame;
        let fraction = w.edit(Some((400, 400)));
        let f = st.place.get().frame;
        assert_eq!((f.w, f.h), (400.0 * fraction, 400.0 * fraction));
        // It keeps its middle, as far as the screen has room, and shows every button.
        assert!(fraction >= 0.5 && f.contains(before.center().0, before.center().1));
        assert!(st.corners.iter().all(|c| is_visible(c.window.get())));
        took();
        let k = st.place.get().scale;
        let main = st.window.get();
        // SAFETY: windows of our own.
        let send = |window, message| unsafe { SendMessageW(window, message, 0, 0) };
        let mouse = |x: f64, y: f64| st.mouse.set(Some(((f.x + x * f.w) * k, (f.y + y * f.h) * k)));
        let near = |e: Event, kind: Pointer, x: f64, y: f64| matches!(e, Event::Pointer(p, at) if p == kind && (at.0 - x).abs() < 0.02 && (at.1 - y).abs() < 0.02);
        // On a widget, the mouse works on it.
        mouse(0.25, 0.25);
        send(main, WM_MOUSEMOVE);
        send(main, WM_LBUTTONDOWN);
        mouse(0.75, 0.5);
        send(main, WM_MOUSEMOVE);
        send(main, WM_LBUTTONUP);
        let e = took();
        assert!(e.len() == 4 && near(e[0], Pointer::Move, 0.25, 0.25) && near(e[1], Pointer::Down, 0.25, 0.25), "{e:?}");
        assert!(near(e[2], Pointer::Drag, 0.75, 0.5) && near(e[3], Pointer::Up, 0.75, 0.5), "{e:?}");
        assert_eq!(st.place.get().frame, f);
        // On none, the window goes with it.
        mouse(0.5, 0.5);
        send(main, WM_LBUTTONDOWN);
        w.move_with_mouse();
        mouse(0.5, 0.4);
        send(main, WM_MOUSEMOVE);
        send(main, WM_LBUTTONUP);
        assert!(st.place.get().frame.y < f.y);
        assert!(matches!(took()[..], [Event::Pointer(Pointer::Down, _), Event::Pointer(Pointer::Up, _)]));
        // What is carried over it lands where its middle is.
        let p = st.place.get().pixels();
        let middle = (p.x + p.w / 4.0, p.y + p.h / 2.0);
        assert_eq!(w.picture_point((p.x + 1.0, p.y + 1.0), middle), Some((0.25, 0.5)));
        assert_eq!(w.picture_point((p.x - 5.0, p.y), middle), None);
        // The button for the gallery, on the top left.
        st.mouse.set(Some((p.x, p.y)));
        send(st.corners[2].window.get(), WM_LBUTTONDOWN);
        send(st.corners[2].window.get(), WM_LBUTTONUP);
        assert_eq!(took(), [Event::Add]);
        // Another size, one of those for editing.
        assert_eq!(w.resize_edited(50), Some(0.5));
        assert_eq!(w.sizes().iter().map(|s| (s.0, s.2)).collect::<Vec<_>>(), [(100, false), (75, false), (50, true)]);
        assert!(!w.resize(25));
        // The buttons say what they do.
        w.set_language(crate::i18n::Lang::En.strings());
        let said = |i: usize| {
            let mut words = [0u16; 200];
            let ask = tip_of(&st.corners[i], main, &mut words);
            // SAFETY: windows of our own, and room for more than any tip.
            unsafe { SendMessageW(st.tips.get(), TTM_GETTEXTW, 200, &raw const ask as LPARAM) };
            super::super::text(&words)
        };
        assert!(said(1).contains("50%") && !said(1).contains("25%"), "{}", said(1));
        assert_eq!(said(2), "Add Widgets");
        // Done, it is back where it was.
        w.edit(None);
        assert_eq!((st.place.get().frame, w.sizes()[2]), (before, (25, true, true)));
        assert!(!is_visible(st.corners[2].window.get()));
    }

    #[test]
    fn it_makes_way_for_the_settings() {
        if Screen::main().is_none() {
            return;
        }
        let above_all = is_above_all;
        let settings = make_window(null_mut(), null());
        // SAFETY: windows of our own, here and below.
        unsafe { SetWindowPos(settings, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        let mut w = FloatingWindow::new(|_| {});
        w.apply(&WindowSettings { show: WindowKind::Square, size: 50, ..Default::default() }, STRIP);
        let st = w.state.clone();
        let all = [st.window.get(), st.corners[0].window.get()];
        assert!(all.iter().all(|w| above_all(*w)) && !above_all(settings));
        w.stay_under(Some(settings as isize));
        assert!(all.iter().all(|w| !above_all(*w)));
        // Moved meanwhile, it stays there.
        let place = st.place.get();
        st.go(Place { frame: Frame { y: place.frame.y + 20.0, ..place.frame }, ..place });
        assert!(!above_all(all[0]));
        w.stay_under(None);
        assert!(all.iter().all(|w| above_all(*w)));
        // SAFETY: as above.
        unsafe { DestroyWindow(settings) };
    }
}
