//! The gallery on Windows: a window beside the layout being edited, above other
//! windows as that is and without taking the focus. All in it is drawn by
//! `previews`; only its frame and the menu of sizes are the system's. A
//! preview dragged carries a picture of the widget under the mouse, nearly as
//! large as it will be; the app is told where that is all along.
//!
//! Points on the screen are in pixels, y growing downward.

use super::floating::{Screen, bring_up, is_visible, make_carried, put, scaled, show, tell_leaving, with_menu};
use super::wide;
use crate::floating::Frame;
use crate::gallery::{self, Event, Shown};
use crate::layout::Kind;
use crate::platform::previews::{CLICK, Followed, NOTCH, OPAQUE, Part, Previews, flipped};
use crate::theme::Mode;
use std::cell::Cell;
#[cfg(test)]
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Once;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient, SetDIBitsToDevice};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GWLP_USERDATA, GetClientRect, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IDC_ARROW,
    LoadCursorW, MA_NOACTIVATE, MF_CHECKED, MF_STRING, MINMAXINFO, RegisterClassW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, TPM_RETURNCMD, TPM_RIGHTALIGN, TrackPopupMenu, WM_CAPTURECHANGED, WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WNDCLASSW, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

/// The mouse held down on a part.
#[derive(Clone, Copy)]
struct Press {
    part: Part,
    /// Where it went down, on the screen, and how far the previews were scrolled.
    mouse: (f64, f64),
    scrolled: f64,
}

/// The widget being dragged: a window with its picture.
#[derive(Clone, Copy)]
struct Load {
    window: HWND,
    kind: Kind,
    size: [u8; 2],
    /// The picture's size, and where in it the mouse holds it, in pixels.
    pixels: (f64, f64),
    held: (f64, f64),
}

/// What the window's messages and the app work on, both on the main thread.
struct Wall {
    on_event: Rc<dyn Fn(Event)>,
    window: Rc<Cell<HWND>>,
    previews: Previews,
    press: Cell<Option<Press>>,
    load: Cell<Option<Load>>,
    #[cfg(test)]
    mouse: Cell<Option<(f64, f64)>>,
}

impl Wall {
    fn new(on_event: Rc<dyn Fn(Event)>, shown: &Shown, scale: f64) -> Self {
        let window = Rc::new(Cell::new(null_mut()));
        let own = window.clone();
        // SAFETY: a window of our own.
        let previews = Previews::new(shown, scale, move || unsafe {
            InvalidateRect(own.get(), null(), 0);
        });
        Self {
            on_event,
            window,
            previews,
            press: Cell::new(None),
            load: Cell::new(None),
            #[cfg(test)]
            mouse: Cell::new(None),
        }
    }

    /// Where the mouse is on the screen.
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

    /// The window's inside, in pixels.
    fn inside(&self) -> (i32, i32) {
        let mut r = RECT::default();
        // SAFETY: a window of our own.
        unsafe { GetClientRect(self.window.get(), &mut r) };
        (r.right, r.bottom)
    }

    /// Has the previews fill the window as it is now.
    fn fill(&self) {
        let (w, h) = self.inside();
        self.previews.resize((w.max(1) as u32, h.max(1) as u32));
    }

    /// Where a point on the screen is in the window, in points from its top left.
    fn within(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let mut p = POINT { x: x as i32, y: y as i32 };
        // SAFETY: a window of our own.
        unsafe { ScreenToClient(self.window.get(), &mut p) };
        let k = self.previews.scale.get();
        (p.x as f64 / k, p.y as f64 / k)
    }

    /// What of the window is at this point of the screen.
    fn part_at(&self, mouse: (f64, f64)) -> Option<Part> {
        self.previews.part_at(self.within(mouse))
    }

    /// Draws all that is in view.
    fn paint(&self) {
        let window = self.window.get();
        let mut told = PAINTSTRUCT::default();
        // SAFETY: a window of our own, in answer to its WM_PAINT.
        let dc = unsafe { BeginPaint(window, &mut told) };
        if let Some(p) = self.previews.draw() {
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: p.0 as i32,
                // From the top down.
                biHeight: -(p.1 as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            };
            let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            // SAFETY: four bytes for each pixel of the size said.
            unsafe { SetDIBitsToDevice(dc, 0, 0, p.0, p.1, 0, 0, 0, p.1, p.2.as_ptr().cast(), &info, DIB_RGB_COLORS) };
        }
        // SAFETY: as above.
        unsafe { EndPaint(window, &told) };
    }

    /// Asks which of its sizes a preview is to have, in a menu under the choice.
    fn choose_size(&self, i: usize) {
        let Some((sizes, now, (x, y))) = self.previews.sizes(i) else { return };
        let (window, k) = (self.window.get(), self.previews.scale.get());
        let mut corner = POINT { x: (x * k) as i32, y: (y * k) as i32 };
        let mut chosen = 0;
        with_menu(window, |_| {
            // SAFETY: a menu of our own, gone once something was chosen, on a window of our own.
            unsafe {
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(window, &mut corner);
                let menu = CreatePopupMenu();
                for (n, s) in sizes.iter().enumerate() {
                    AppendMenuW(menu, MF_STRING | if *s == now { MF_CHECKED } else { 0 }, n + 1, wide(format!("{} × {}", s[0], s[1])).as_ptr());
                }
                SetForegroundWindow(window);
                chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTALIGN, corner.x, corner.y, 0, window, null());
                DestroyMenu(menu);
            }
        });
        if let Some(&size) = (chosen as usize).checked_sub(1).and_then(|n| sizes.get(n)) {
            self.previews.set_size(i, size);
        }
    }

    /// The mouse, which went down on preview `i` at `from`, takes the widget
    /// along: a picture nearly as large as it is on the layout, held where the
    /// preview was.
    fn pick_up(&self, i: usize, from: (f64, f64)) {
        let Some((kind, size)) = self.previews.widget(i) else { return };
        let Some((picture, held)) = self.previews.carried(i, self.within(from)) else { return };
        let pixels = (picture.width() as f64, picture.height() as f64);
        let window = make_carried();
        put(window, &picture, (from.0 - held.0, from.1 - held.1), OPAQUE);
        show(window, true);
        self.load.set(Some(Load { window, kind, size, pixels, held }));
    }

    /// Takes the widget where the mouse is, and tells the app.
    fn carry(&self, load: Load, mouse: (f64, f64)) {
        let (x, y) = (mouse.0 - load.held.0, mouse.1 - load.held.1);
        let mut home = RECT::default();
        // SAFETY: windows of our own.
        unsafe {
            SetWindowPos(load.window, HWND_TOPMOST, x.round() as i32, y.round() as i32, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            GetWindowRect(self.window.get(), &mut home);
        }
        let home = Frame::new(home.left as f64, home.top as f64, (home.right - home.left) as f64, (home.bottom - home.top) as f64);
        let middle = (x + load.pixels.0 / 2.0, y + load.pixels.1 / 2.0);
        // Over the gallery it goes nowhere, even where that lies over the layout.
        let at = (!home.contains(mouse.0, mouse.1)).then_some((mouse, middle));
        (self.on_event)(Event::Carry(load.kind, load.size, at));
    }

    /// Takes the widget carried off the mouse. True if there was one.
    fn put_down(&self) -> Option<Load> {
        let load = self.load.take()?;
        // SAFETY: a window of our own, not used after this.
        unsafe { DestroyWindow(load.window) };
        Some(load)
    }

    /// Forgets the drag, if there is one: the widget is not added.
    fn let_go(&self) {
        self.press.set(None);
        self.previews.hold(None);
        if let Some(load) = self.put_down() {
            (self.on_event)(Event::Carry(load.kind, load.size, None));
            (self.on_event)(Event::Drop);
        }
    }

    /// A message to the window; None for what Windows does by itself.
    fn message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let window = self.window.get();
        match message {
            // A click leaves the focus where it is.
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            // All of it is drawn in one go.
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => self.paint(),
            WM_SIZE => self.fill(),
            WM_GETMINMAXINFO => {
                let k = self.previews.scale.get();
                // SAFETY: what Windows passes with this message.
                unsafe { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (gallery::LEAST.0 * k) as i32, y: (gallery::LEAST.1 * k) as i32 } };
            }
            // Dragged onto a screen of another scale, for which Windows suggests a size.
            WM_DPICHANGED => {
                self.previews.rescale((w & 0xFFFF) as f64 / 96.0);
                // SAFETY: what Windows passes with this message, and a window of our own.
                unsafe {
                    let r = *(l as *const RECT);
                    SetWindowPos(window, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            WM_CLOSE => {
                self.let_go();
                show(window, false);
            }
            WM_MOUSEWHEEL => {
                let turned = (w >> 16) as u16 as i16 as f64 / 120.0;
                self.previews.scroll_to(self.previews.scrolled.get() - turned * NOTCH);
                self.previews.light(self.part_at(self.mouse()));
            }
            WM_LBUTTONDOWN => {
                let mouse = self.mouse();
                match self.part_at(mouse) {
                    Some(Part::Sizes(i)) => self.choose_size(i),
                    Some(part) => {
                        self.press.set(Some(Press { part, mouse, scrolled: self.previews.scrolled.get() }));
                        // SAFETY: a window of our own.
                        unsafe { SetCapture(window) };
                        self.previews.hold(Some(part));
                    }
                    None => {}
                }
            }
            WM_MOUSEMOVE => self.moved(),
            WM_LBUTTONUP => {
                let (press, mouse) = (self.press.take(), self.mouse());
                let load = self.put_down();
                // SAFETY: only lets go of the mouse.
                unsafe { ReleaseCapture() };
                match press.map(|p| p.part) {
                    _ if load.is_some() => (self.on_event)(Event::Drop),
                    Some(Part::Preview(i)) if self.part_at(mouse) == Some(Part::Preview(i)) => {
                        if let Some((kind, size)) = self.previews.widget(i) {
                            (self.on_event)(Event::Add(kind, size));
                        }
                    }
                    _ => {}
                }
                self.previews.hold(None);
                self.previews.light(self.part_at(mouse));
            }
            // The mouse was taken away, as by another window coming to the front.
            WM_CAPTURECHANGED if l != window as LPARAM => self.let_go(),
            WM_MOUSELEAVE => self.previews.light(None),
            _ => return None,
        }
        Some(0)
    }

    fn moved(&self) {
        let mouse = self.mouse();
        let Some(press) = self.press.get() else {
            tell_leaving(self.window.get());
            return self.previews.light(self.part_at(mouse));
        };
        match press.part {
            Part::Bar => self.previews.drag_bar(press.scrolled, (mouse.1 - press.mouse.1) / self.previews.scale.get()),
            Part::Preview(i) => {
                let far = (mouse.0 - press.mouse.0).hypot(mouse.1 - press.mouse.1) >= CLICK * self.previews.scale.get();
                if self.load.get().is_none() && far {
                    self.pick_up(i, press.mouse);
                }
                if let Some(load) = self.load.get() {
                    self.carry(load, mouse);
                }
            }
            Part::Sizes(_) => {}
        }
    }

    /// The window's frame goes with its previews, light or dark, whatever the system is, and its title with the language.
    fn dress(&self) {
        let (dark, title) = {
            let shown = self.previews.shown.borrow();
            (i32::from(shown.look.mode == Mode::Dark), wide(shown.lang.strings().add_widget))
        };
        // SAFETY: a window of our own, and a number of the size said.
        unsafe {
            DwmSetWindowAttribute(self.window.get(), DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
            SetWindowTextW(self.window.get(), title.as_ptr());
        }
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: what the window keeps is null, or the wall its `GalleryWindow` holds until it takes the window away.
    unsafe {
        let wall = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Wall;
        let done = if wall.is_null() { None } else { (*wall).message(message, w, l) };
        done.unwrap_or_else(|| DefWindowProcW(window, message, w, l))
    }
}

/// The window, hidden, `at` this place in pixels.
fn make_window(wall: &Rc<Wall>, at: Frame) {
    static CLASS: Once = Once::new();
    let class = wide("FleetStrip gallery");
    // SAFETY: the class lives as long as the program; its name is copied.
    unsafe {
        let instance = GetModuleHandleW(null());
        CLASS.call_once(|| {
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, hCursor: arrow, lpszClassName: class.as_ptr(), ..Default::default() });
        });
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME;
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            null(),
            style,
            at.x.round() as i32,
            at.y.round() as i32,
            at.w.round() as i32,
            at.h.round() as i32,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        wall.window.set(window);
        if !window.is_null() {
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(wall) as isize);
        }
    }
}

pub struct GalleryWindow {
    on_event: Rc<dyn Fn(Event)>,
    open: Option<Rc<Wall>>,
    /// The window it stays under for now, instead of being above all.
    under: Option<HWND>,
}

impl Drop for GalleryWindow {
    fn drop(&mut self) {
        self.close();
    }
}

impl GalleryWindow {
    /// The window, not open yet. `on_event` hears what is done in it.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        Self { on_event: Rc::new(on_event), open: None, under: None }
    }

    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|w| is_visible(w.window.get()))
    }

    /// Opens the window beside the layout edited at `beside`, in pixels, or brings it to the front.
    pub fn open(&mut self, shown: &Shown, beside: Frame) {
        if !self.is_open() {
            self.close();
            let screen = Screen::at(beside.center()).or_else(Screen::main);
            let (scale, area) = screen.map_or((1.0, scaled(beside, 1.0)), |s| (s.scale, s.area()));
            let at = flipped(gallery::place(flipped(scaled(beside, 1.0 / scale)), flipped(area)));
            let wall = Rc::new(Wall::new(self.on_event.clone(), shown, scale));
            make_window(&wall, scaled(at, scale));
            if wall.window.get().is_null() {
                return;
            }
            wall.dress();
            wall.fill();
            wall.previews.make();
            show(wall.window.get(), true);
            self.open = Some(wall);
        } else {
            self.follow(shown);
        }
        self.say(None);
        if let Some(w) = &self.open {
            bring_up(w.window.get(), self.under);
        }
    }

    /// Closes the window, and lets its pictures go.
    pub fn close(&mut self) {
        if let Some(wall) = self.open.take() {
            wall.let_go();
            // SAFETY: a window of our own, which forgets the wall first.
            unsafe {
                SetWindowLongPtrW(wall.window.get(), GWLP_USERDATA, 0);
                DestroyWindow(wall.window.get());
            }
        }
    }

    /// Brings the window up to date while it is open.
    pub fn follow(&mut self, shown: &Shown) {
        let Some(wall) = self.open.as_ref().filter(|w| is_visible(w.window.get())) else { return };
        match wall.previews.follow(shown) {
            Followed::Anew => {
                wall.let_go();
                wall.dress();
            }
            Followed::Dressed => wall.dress(),
            Followed::Same => {}
        }
    }

    /// Says what is wrong at the window's foot, or what to do there (None).
    pub fn say(&self, problem: Option<&str>) {
        if let Some(wall) = &self.open {
            wall.previews.say(problem);
        }
    }

    /// Keeps the window right under the one with this number, or with None above all others again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        self.under = other.map(|w| w as HWND);
        if let Some(w) = &self.open {
            bring_up(w.window.get(), self.under);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::layout::Board;
    use crate::snapshot::Look;
    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

    fn shown() -> Shown {
        Shown { lang: Lang::ZhHans, board: Board::Strip, fraction: 0.5, look: Look { mode: Mode::Dark, fahrenheit: false, red_rises: true, font: Default::default() } }
    }

    #[test]
    fn widgets_are_dragged_and_clicked_out_of_it() {
        if Screen::main().is_none() {
            return;
        }
        let events: Rc<RefCell<Vec<Event>>> = Rc::default();
        let heard = events.clone();
        let took = || std::mem::take(&mut *events.borrow_mut());
        let mut g = GalleryWindow::new(move |e| heard.borrow_mut().push(e));
        g.open(&shown(), Frame::new(100.0, 60.0, 400.0, 100.0));
        assert!(g.is_open());
        let wall = g.open.clone().unwrap();
        let (window, k) = (wall.window.get(), wall.previews.scale.get());
        let send = |message, w: usize| {
            // SAFETY: a window of our own.
            unsafe { SendMessageW(window, message, w, 0) };
        };
        // The point of the screen this far from the top left of the window's inside.
        let mouse = |x: f64, y: f64| {
            let (x0, y0) = wall.within((0.0, 0.0));
            wall.mouse.set(Some(((x - x0) * k, (y - y0) * k)));
        };
        let (preview, name) = wall.previews.flow.borrow().previews[0];
        let (kind, size) = (wall.previews.tiles.borrow()[0].kind, wall.previews.tiles.borrow()[0].size);
        // Clicked, a widget is wanted wherever there is room.
        mouse(preview.x + 20.0, preview.y + 20.0);
        assert_eq!(wall.part_at(wall.mouse()), Some(Part::Preview(0)));
        send(WM_MOUSEMOVE, 0);
        assert_eq!(wall.previews.hot.get(), Some(Part::Preview(0)));
        send(WM_LBUTTONDOWN, 0);
        send(WM_LBUTTONUP, 0);
        assert_eq!(took(), [Event::Add(kind, size)]);
        // Dragged within the gallery it goes nowhere, and out of it to where the mouse is.
        send(WM_LBUTTONDOWN, 0);
        mouse(preview.x + 40.0, preview.y + 40.0);
        send(WM_MOUSEMOVE, 0);
        assert_eq!(took(), [Event::Carry(kind, size, None)]);
        assert!(is_visible(wall.load.get().unwrap().window));
        mouse(-300.0, -200.0);
        send(WM_MOUSEMOVE, 0);
        send(WM_LBUTTONUP, 0);
        let e = took();
        assert!(matches!(e[..], [Event::Carry(_, _, Some((m, _))), Event::Drop] if m == wall.mouse()), "{e:?}");
        assert!(wall.load.get().is_none());
        // Another size is another preview, and all of it stays in view.
        mouse(name.x + name.w - 10.0, name.y + 8.0);
        assert_eq!(wall.part_at(wall.mouse()), Some(Part::Sizes(0)));
        let other = *wall.previews.tiles.borrow()[0].sizes.iter().find(|s| **s != size).unwrap();
        wall.previews.set_size(0, other);
        assert_eq!(wall.previews.tiles.borrow()[0].size, other);
        // The wheel scrolls, as far as there is something.
        send(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        assert_eq!(wall.previews.scrolled.get(), NOTCH);
        for _ in 0..200 {
            send(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        }
        assert_eq!(wall.previews.scrolled.get(), wall.previews.most());
        g.say(Some("!"));
        // A picture of all of it, if one is asked for.
        if let Some(path) = std::env::var_os("FLEETSTRIP_TEST_PICTURE") {
            wall.previews.scroll_to(0.0);
            g.say(None);
            wall.previews.draw().unwrap();
            wall.previews.save(path.as_ref());
        }
        // Another picture has other sizes to choose from.
        g.follow(&Shown { board: Board::Square, ..shown() });
        assert!(wall.previews.tiles.borrow().iter().all(|t| t.sizes.iter().all(|s| s[0] <= 4)));
        send(WM_CLOSE, 0);
        assert!(!g.is_open());
    }
}
