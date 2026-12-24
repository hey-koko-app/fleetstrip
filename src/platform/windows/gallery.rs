//! The gallery on Windows: a window beside the layout being edited, above other
//! windows as that is and without taking the focus. All in it is drawn here,
//! as on the panel; only its frame and the menu of sizes are the system's. A
//! preview dragged carries a picture of the widget under the mouse, nearly as
//! large as it will be; the app is told where that is all along.
//!
//! Places in the window are in points from the top left of all the previews,
//! which scroll; points on the screen are in pixels, y growing downward.

use super::floating::{Screen, bring_up, is_visible, make_carried, put, scaled, show, tell_leaving, with_menu};
use super::wide;
use crate::floating::Frame;
use crate::gallery::{self, Event, Flow, Shown};
use crate::layout::Kind;
use crate::render::text::Weight;
use crate::render::{Canvas, Rect, Style};
use crate::snapshot::Sample;
use crate::theme::{Mode, Theme};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::Once;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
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
/// How far the mouse goes with a preview held, in points, before it carries the widget instead of clicking it.
const CLICK: f64 = 4.0;
/// How large the widget carried is, of its size on the layout, and how opaque, in percent:
/// where it would land shows round it, and what is under it through it.
const CARRIED: f64 = 0.9;
const OPAQUE: u32 = 80;
/// How high the line at the window's foot is, in points.
const FOOT: f64 = 32.0;
/// How wide the choice of sizes is, at the right end of a preview's name.
const CHOICE: f64 = 58.0;
/// The bar that scrolls, at the right edge: its width with the room beside it, and the least it is high.
const BAR: f64 = 12.0;
const BAR_LEAST: f64 = 30.0;
/// How far one notch of the wheel scrolls, in points.
const NOTCH: f64 = 90.0;
/// The corner radius of a card with the unit of nothing round it, in units of the layout.
const CORNER: f64 = 23.0;

/// A preview with its name under it and its sizes to choose from.
struct Tile {
    kind: Kind,
    name: &'static str,
    sizes: Vec<[u8; 2]>,
    size: [u8; 2],
    picture: Option<Pixmap>,
}

/// What of the window is under the mouse, or held by it: tiles by their number.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Preview(usize),
    Sizes(usize),
    Bar,
}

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
/// Nothing in a RefCell stays borrowed while Windows is asked for something
/// that may send a message back.
struct Wall {
    on_event: Rc<dyn Fn(Event)>,
    window: Cell<HWND>,
    shown: RefCell<Shown>,
    sample: RefCell<Sample>,
    /// The tiles of each group, one after another, and how many each has.
    tiles: RefCell<Vec<Tile>>,
    groups: Cell<[usize; 3]>,
    flow: RefCell<Flow>,
    /// Pixels per point.
    scale: Cell<f64>,
    scrolled: Cell<f64>,
    canvas: RefCell<Option<Canvas>>,
    /// What is wrong, said at the window's foot; None for what to do there.
    problem: RefCell<Option<String>>,
    hot: Cell<Option<Part>>,
    press: Cell<Option<Press>>,
    load: Cell<Option<Load>>,
    #[cfg(test)]
    mouse: Cell<Option<(f64, f64)>>,
}

impl Wall {
    fn new(on_event: Rc<dyn Fn(Event)>, shown: &Shown, scale: f64) -> Self {
        Self {
            on_event,
            window: Cell::new(null_mut()),
            shown: RefCell::new(shown.clone()),
            sample: RefCell::new(Sample::new(shown.lang)),
            tiles: RefCell::default(),
            groups: Cell::new([0; 3]),
            flow: RefCell::default(),
            scale: Cell::new(scale),
            scrolled: Cell::new(0.0),
            canvas: RefCell::new(None),
            problem: RefCell::new(None),
            hot: Cell::new(None),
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

    /// The part of the window the previews show in, in points.
    fn view(&self) -> (f64, f64) {
        let ((w, h), k) = (self.inside(), self.scale.get());
        (w as f64 / k, (h as f64 / k - FOOT).max(1.0))
    }

    /// Makes the tiles anew, for the picture edited and the language.
    fn make(&self) {
        let (board, t) = {
            let shown = self.shown.borrow();
            (shown.board, shown.lang.strings())
        };
        let (mut tiles, mut counts) = (Vec::new(), [0; 3]);
        for (count, (_, kinds)) in counts.iter_mut().zip(gallery::groups(t)) {
            for &kind in kinds {
                let Some(size) = gallery::first_size(kind, board) else { continue };
                tiles.push(Tile { kind, name: (t.widget_name)(kind), sizes: gallery::sizes(kind, board), size, picture: None });
                *count += 1;
            }
        }
        self.tiles.replace(tiles);
        self.groups.set(counts);
        self.scrolled.set(0.0);
        self.hot.set(None);
        self.lay_out();
    }

    /// Puts everything where it goes in the width there is.
    fn lay_out(&self) {
        let board = self.shown.borrow().board;
        let sizes: Vec<(f64, f64)> = self.tiles.borrow().iter().map(|t| gallery::preview_size(t.size, board, gallery::SCALE)).collect();
        let mut rest = &sizes[..];
        let mut groups = Vec::new();
        for n in self.groups.get() {
            let (group, later) = rest.split_at(n);
            groups.push(group.to_vec());
            rest = later;
        }
        self.flow.replace(gallery::flow(self.view().0, &groups));
        self.scroll_to(self.scrolled.get());
        self.redraw();
    }

    fn redraw(&self) {
        // SAFETY: a window of our own.
        unsafe { InvalidateRect(self.window.get(), null(), 0) };
    }

    /// How far the previews can be scrolled.
    fn most(&self) -> f64 {
        (self.flow.borrow().height - self.view().1).max(0.0)
    }

    fn scroll_to(&self, y: f64) {
        let y = y.clamp(0.0, self.most());
        if self.scrolled.replace(y) != y {
            self.redraw();
        }
    }

    /// Where the bar is that scrolls, in points from the window's top left; None where all is in view.
    fn bar(&self) -> Option<Rect> {
        let (w, h) = self.view();
        let all = self.flow.borrow().height;
        if all <= h {
            return None;
        }
        let long = (h * h / all).max(BAR_LEAST);
        let y = (h - long) * self.scrolled.get() / self.most().max(1.0);
        Some(Rect::new((w - BAR + 3.0) as f32, y as f32 + 3.0, BAR as f32 - 6.0, long as f32 - 6.0))
    }

    /// Where a point on the screen is in the window, in points from its top left.
    fn within(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let mut p = POINT { x: x as i32, y: y as i32 };
        // SAFETY: a window of our own.
        unsafe { ScreenToClient(self.window.get(), &mut p) };
        let k = self.scale.get();
        (p.x as f64 / k, p.y as f64 / k)
    }

    /// What of the window is at this point of the screen.
    fn part_at(&self, mouse: (f64, f64)) -> Option<Part> {
        let ((x, y), (w, h)) = (self.within(mouse), self.view());
        if x < 0.0 || y < 0.0 || x >= w || y >= h {
            return None;
        }
        if x >= w - BAR && self.bar().is_some() {
            return Some(Part::Bar);
        }
        let y = y + self.scrolled.get();
        let (flow, tiles) = (self.flow.borrow(), self.tiles.borrow());
        flow.previews.iter().zip(tiles.iter()).enumerate().find_map(|(i, ((preview, name), tile))| {
            if preview.contains(x, y) {
                Some(Part::Preview(i))
            } else if tile.sizes.len() > 1 && choice(name).contains(x, y) {
                Some(Part::Sizes(i))
            } else {
                None
            }
        })
    }

    fn light(&self, part: Option<Part>) {
        if self.hot.replace(part) != part {
            self.redraw();
        }
    }

    /// Draws all that is in view.
    fn paint(&self) {
        let (window, (w, h), k) = (self.window.get(), self.inside(), self.scale.get());
        let mut told = PAINTSTRUCT::default();
        // SAFETY: a window of our own, in answer to its WM_PAINT.
        let dc = unsafe { BeginPaint(window, &mut told) };
        if let Some(p) = self.draw((w.max(1) as u32, h.max(1) as u32), k) {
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

    /// The window's inside as it looks now: its size in pixels, and those as Windows takes them.
    fn draw(&self, pixels: (u32, u32), k: f64) -> Option<(u32, u32, Vec<[u8; 4]>)> {
        let shown = self.shown.borrow().clone();
        let (t, th) = (shown.lang.strings(), Theme::get(shown.look.mode));
        let mut canvas = self.canvas.borrow_mut();
        if canvas.as_ref().is_none_or(|c| (c.pixmap.width(), c.pixmap.height()) != pixels) {
            let units = ((pixels.0 as f64 / k).ceil() as u32, (pixels.1 as f64 / k).ceil() as u32);
            *canvas = Canvas::sized(units, pixels).map_err(|e| eprintln!("FleetStrip: cannot draw the gallery: {e}")).ok();
        }
        let c = canvas.as_mut()?;
        c.set_theme(th);
        c.set_fonts(&shown.look.font);
        let (w, h) = self.view();
        let all = Rect::new(0.0, 0.0, pixels.0 as f32, pixels.1 as f32);
        c.fill_rect(all, th.background_bottom);
        let up = self.scrolled.get();
        let in_view = |f: &Frame| f.y + f.h > up && f.y < up + h;
        let flow = self.flow.borrow();
        for (at, (title, _)) in flow.titles.iter().zip(gallery::groups(t)).filter(|(at, _)| in_view(at)) {
            c.text_max(title, at.x as f32, (at.y - up) as f32 + 15.0, Style::new(15.0).bold(), at.w as f32);
        }
        let hot = self.press.get().map(|p| p.part).or(self.hot.get());
        let mut tiles = self.tiles.borrow_mut();
        for (i, ((preview, name), tile)) in flow.previews.iter().zip(tiles.iter_mut()).enumerate() {
            if !in_view(&Frame { h: preview.h + name.h + 8.0, ..*preview }) {
                continue;
            }
            if tile.picture.is_none() {
                match self.sample.borrow().widget(tile.kind, tile.size, shown.board, (gallery::SCALE * k) as f32, &shown.look) {
                    Ok(p) => tile.picture = Some(p),
                    Err(e) => eprintln!("FleetStrip: cannot draw {:?} for the gallery: {e}", tile.kind),
                }
            }
            if let Some(p) = &tile.picture {
                let (x, y) = ((preview.x * k).round(), ((preview.y - up) * k).round());
                // The preview may be shown smaller than it is, to fit the window.
                let fit = preview.w * k / p.width() as f64;
                let (fit, quality) = if fit > 0.99 { (1.0, FilterQuality::Nearest) } else { (fit, FilterQuality::Bilinear) };
                let paint = PixmapPaint { quality, ..Default::default() };
                c.pixmap.draw_pixmap(0, 0, p.as_ref(), &paint, Transform::from_row(fit as f32, 0.0, 0.0, fit as f32, x as f32, y as f32), None);
            }
            if hot == Some(Part::Preview(i)) {
                let whole = gallery::preview_size(tile.size, shown.board, 1.0).0;
                let r = Rect::new(preview.x as f32, (preview.y - up) as f32, preview.w as f32, preview.h as f32);
                c.outline(r.inset(1.0, 1.0), (CORNER * preview.w / whole) as f32, th.cpu, 2.0);
            }
            let line = (name.y - up) as f32 + 14.0;
            let several = tile.sizes.len() > 1;
            let room = name.w - if several { CHOICE } else { 0.0 };
            c.text_max(tile.name, name.x as f32, line, Style::new(12.5).color(th.ink2), room as f32);
            if several {
                let at = choice(name);
                let ink = if hot == Some(Part::Sizes(i)) { th.cpu } else { th.ink3 };
                let right = (at.x + at.w) as f32;
                c.text(&format!("{} × {}", tile.size[0], tile.size[1]), right - 12.0, line, Style::new(12.0).color(ink).right());
                let (x, y) = (right - 7.0, line - 5.5);
                c.polygon(&[(x, y), (x + 7.0, y), (x + 3.5, y + 4.5)], ink);
            }
        }
        if let Some(bar) = self.bar() {
            let held = hot == Some(Part::Bar);
            c.pill(bar, if held { th.ink2 } else { th.ink3.alpha(0.6) }, None);
        }
        // The foot, over what scrolls by.
        c.fill_rect(Rect::new(0.0, h as f32, all.w, FOOT as f32 + 2.0), th.background_bottom);
        c.fill_rect(Rect::new(0.0, h as f32, all.w, 1.0), th.grid);
        let problem = self.problem.borrow();
        let (words, ink) = problem.as_deref().map_or((t.gallery_hint, th.ink3), |p| (p, th.warning_text));
        let room = w as f32 - 40.0;
        let wide = c.text_width(words, 12.5, Weight::Medium).min(room);
        c.text_max(words, (w as f32 - wide) / 2.0, h as f32 + 20.5, Style::new(12.5).color(ink), room);
        Some((pixels.0, pixels.1, c.pixmap.pixels().iter().map(|p| [p.blue(), p.green(), p.red(), 255]).collect()))
    }

    /// Lets the pictures go, to be drawn anew.
    fn forget_pictures(&self) {
        for tile in self.tiles.borrow_mut().iter_mut() {
            tile.picture = None;
        }
        self.redraw();
    }

    /// Asks which of its sizes a preview is to have, in a menu under the choice.
    fn choose_size(&self, i: usize) {
        let (sizes, now) = match self.tiles.borrow().get(i) {
            Some(t) => (t.sizes.clone(), t.size),
            None => return,
        };
        let at = choice(&self.flow.borrow().previews[i].1);
        let (window, k) = (self.window.get(), self.scale.get());
        let mut corner = POINT { x: ((at.x + at.w) * k) as i32, y: ((at.y + at.h - self.scrolled.get()) * k) as i32 };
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
            self.set_size(i, size);
        }
    }

    fn set_size(&self, i: usize, size: [u8; 2]) {
        if let Some(t) = self.tiles.borrow_mut().get_mut(i) {
            (t.size, t.picture) = (size, None);
        }
        self.lay_out();
        // The name goes last, as the choice of sizes beside it is where the mouse is.
        let (preview, name) = self.flow.borrow().previews[i];
        let h = self.view().1;
        let y = self.scrolled.get().min(preview.y - 8.0).max(name.y + name.h + 8.0 - h);
        self.scroll_to(y);
    }

    /// The mouse, which went down on preview `i` at `from`, takes the widget
    /// along: a picture nearly as large as it is on the layout, held where the
    /// preview was.
    fn pick_up(&self, i: usize, from: (f64, f64)) {
        let (kind, size) = match self.tiles.borrow().get(i) {
            Some(t) => (t.kind, t.size),
            None => return,
        };
        let preview = self.flow.borrow().previews[i].0;
        let (x, y) = self.within(from);
        let y = y + self.scrolled.get();
        let picture = {
            let shown = self.shown.borrow();
            let k = shown.fraction * CARRIED * self.scale.get();
            self.sample.borrow().widget(kind, size, shown.board, k as f32, &shown.look)
        };
        let picture = match picture {
            Ok(p) => p,
            Err(e) => return eprintln!("FleetStrip: cannot draw {kind:?} to be carried: {e}"),
        };
        let pixels = (picture.width() as f64, picture.height() as f64);
        let held = ((x - preview.x) / preview.w * pixels.0, (y - preview.y) / preview.h * pixels.1);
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
            WM_SIZE => self.lay_out(),
            WM_GETMINMAXINFO => {
                let k = self.scale.get();
                // SAFETY: what Windows passes with this message.
                unsafe { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (gallery::LEAST.0 * k) as i32, y: (gallery::LEAST.1 * k) as i32 } };
            }
            // Dragged onto a screen of another scale, for which Windows suggests a size.
            WM_DPICHANGED => {
                self.scale.set((w & 0xFFFF) as f64 / 96.0);
                self.canvas.replace(None);
                self.forget_pictures();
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
                self.scroll_to(self.scrolled.get() - turned * NOTCH);
                self.light(self.part_at(self.mouse()));
            }
            WM_LBUTTONDOWN => {
                let mouse = self.mouse();
                match self.part_at(mouse) {
                    Some(Part::Sizes(i)) => self.choose_size(i),
                    Some(part) => {
                        self.press.set(Some(Press { part, mouse, scrolled: self.scrolled.get() }));
                        // SAFETY: a window of our own.
                        unsafe { SetCapture(window) };
                        self.redraw();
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
                        let wanted = self.tiles.borrow().get(i).map(|t| Event::Add(t.kind, t.size));
                        if let Some(e) = wanted {
                            (self.on_event)(e);
                        }
                    }
                    _ => {}
                }
                self.hot.set(self.part_at(mouse));
                self.redraw();
            }
            // The mouse was taken away, as by another window coming to the front.
            WM_CAPTURECHANGED if l != window as LPARAM => self.let_go(),
            WM_MOUSELEAVE => self.light(None),
            _ => return None,
        }
        Some(0)
    }

    fn moved(&self) {
        let mouse = self.mouse();
        let Some(press) = self.press.get() else {
            tell_leaving(self.window.get());
            return self.light(self.part_at(mouse));
        };
        match press.part {
            Part::Bar => {
                let (h, all) = (self.view().1, self.flow.borrow().height);
                let long = (h * h / all).max(BAR_LEAST);
                let gone = (mouse.1 - press.mouse.1) / self.scale.get();
                self.scroll_to(press.scrolled + gone * self.most() / (h - long).max(1.0));
            }
            Part::Preview(i) => {
                let far = (mouse.0 - press.mouse.0).hypot(mouse.1 - press.mouse.1) >= CLICK * self.scale.get();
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
            let shown = self.shown.borrow();
            (i32::from(shown.look.mode == Mode::Dark), wide(shown.lang.strings().add_widget))
        };
        // SAFETY: a window of our own, and a number of the size said.
        unsafe {
            DwmSetWindowAttribute(self.window.get(), DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
            SetWindowTextW(self.window.get(), title.as_ptr());
        }
    }
}

/// Where the choice of sizes is on the line with a preview's name.
fn choice(name: &Frame) -> Frame {
    Frame { x: name.x + name.w - CHOICE, w: CHOICE, ..*name }
}

/// A frame with y growing the other way.
fn flipped(f: Frame) -> Frame {
    Frame { y: -(f.y + f.h), ..f }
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
            wall.make();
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
        let was = wall.shown.replace(shown.clone());
        if was.lang != shown.lang {
            wall.sample.replace(Sample::new(shown.lang));
        }
        if was.lang != shown.lang || was.board != shown.board {
            wall.let_go();
            wall.problem.replace(None);
            wall.make();
            wall.dress();
        } else if was.look != shown.look {
            wall.dress();
            wall.forget_pictures();
        }
    }

    /// Says what is wrong at the window's foot, or what to do there (None).
    pub fn say(&self, problem: Option<&str>) {
        if let Some(wall) = &self.open {
            wall.problem.replace(problem.map(str::to_string));
            wall.redraw();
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
        let (window, k) = (wall.window.get(), wall.scale.get());
        let send = |message, w: usize| {
            // SAFETY: a window of our own.
            unsafe { SendMessageW(window, message, w, 0) };
        };
        // The point of the screen this far from the top left of the window's inside.
        let mouse = |x: f64, y: f64| {
            let (x0, y0) = wall.within((0.0, 0.0));
            wall.mouse.set(Some(((x - x0) * k, (y - y0) * k)));
        };
        let (preview, name) = wall.flow.borrow().previews[0];
        let (kind, size) = (wall.tiles.borrow()[0].kind, wall.tiles.borrow()[0].size);
        // Clicked, a widget is wanted wherever there is room.
        mouse(preview.x + 20.0, preview.y + 20.0);
        assert_eq!(wall.part_at(wall.mouse()), Some(Part::Preview(0)));
        send(WM_MOUSEMOVE, 0);
        assert_eq!(wall.hot.get(), Some(Part::Preview(0)));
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
        let other = *wall.tiles.borrow()[0].sizes.iter().find(|s| **s != size).unwrap();
        wall.set_size(0, other);
        assert_eq!(wall.tiles.borrow()[0].size, other);
        // The wheel scrolls, as far as there is something.
        send(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        assert_eq!(wall.scrolled.get(), NOTCH);
        for _ in 0..200 {
            send(WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16);
        }
        assert_eq!(wall.scrolled.get(), wall.most());
        g.say(Some("!"));
        // A picture of all of it, if one is asked for.
        if let Some(path) = std::env::var_os("FLEETSTRIP_TEST_PICTURE") {
            wall.scroll_to(0.0);
            g.say(None);
            let (w, h) = wall.inside();
            wall.draw((w as u32, h as u32), k).unwrap();
            wall.canvas.borrow().as_ref().unwrap().pixmap.save_png(path).unwrap();
        }
        // Another picture has other sizes to choose from.
        g.follow(&Shown { board: Board::Square, ..shown() });
        assert!(wall.tiles.borrow().iter().all(|t| t.sizes.iter().all(|s| s[0] <= 4)));
        send(WM_CLOSE, 0);
        assert!(!g.is_open());
    }
}
