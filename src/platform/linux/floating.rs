//! The floating window on Linux: borderless, above other windows on every
//! workspace, in no taskbar, and never taking the keyboard from the window in
//! front. It is a little larger than its picture on every side, and clear
//! there: that is where the round buttons on its corners show, with the mouse
//! over it, half outside the picture. Clear parts leave the mouse to what is
//! under them. It moves itself when dragged, snapping to the edges of the
//! screen; a turn of the wheel on it goes to another desktop. While a layout is
//! edited, the mouse works on that, and the window moves only when dragged
//! where there is no widget.
//!
//! Frames are in points, as in `floating`: what GTK counts in, from the top
//! left of all screens, y growing downward.

use super::gtk::{self, Mouse, Object, Pixels, Rectangle};
use crate::config::{WindowKind, WindowSettings};
use crate::floating::{self, BADGE, Badge, Event, Frame, Pointer};
use crate::i18n::Strings;
use crate::theme::{DARK, Theme};
use std::cell::{Cell, RefCell};
use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tiny_skia::{IntSize, Pixmap};

/// The clear part round the picture, which the buttons reach into.
const ROUND: f64 = BADGE / 2.0;
/// The least time between two switches by the wheel.
const WHEEL_PAUSE: Duration = Duration::from_millis(350);
/// How far the mouse goes with a button held before it drags instead of clicking.
const CLICK: f64 = 4.0;
/// Width of the window's border, in points at every size.
const OUTLINE: f64 = 1.0;
const BADGES: [Badge; 3] = [Badge::Close, Badge::Resize, Badge::Add];

/// A screen: all of it and the part windows may use, and how many pixels a point has.
#[derive(Clone, Copy)]
pub struct Screen {
    all: Frame,
    pub area: Frame,
    pub scale: f64,
}

impl Screen {
    fn of(monitor: Object) -> Option<Self> {
        if monitor.is_null() {
            return None;
        }
        let (mut all, mut work) = (Rectangle::default(), Rectangle::default());
        // SAFETY: a monitor GDK gave, and places of the right size.
        let scale = unsafe {
            gtk::gdk_monitor_get_geometry(monitor, &mut all);
            gtk::gdk_monitor_get_workarea(monitor, &mut work);
            gtk::gdk_monitor_get_scale_factor(monitor)
        };
        let frame = |r: Rectangle| Frame::new(r.x as f64, r.y as f64, r.w as f64, r.h as f64);
        Some(Self { all: frame(all), area: frame(work), scale: scale.max(1) as f64 })
    }

    fn list() -> Vec<Self> {
        // SAFETY: the display that is open.
        unsafe {
            let display = gtk::gdk_display_get_default();
            (0..gtk::gdk_display_get_n_monitors(display)).filter_map(|i| Self::of(gtk::gdk_display_get_monitor(display, i))).collect()
        }
    }

    /// The one with this point.
    pub fn at((x, y): (f64, f64)) -> Option<Self> {
        Self::list().into_iter().find(|s| s.all.contains(x, y))
    }

    pub fn main() -> Option<Self> {
        // SAFETY: the display that is open. Not every desktop says which screen is the main one.
        Self::of(unsafe { gtk::gdk_display_get_primary_monitor(gtk::gdk_display_get_default()) }).or_else(|| Self::list().into_iter().next())
    }
}

/// Where the window's picture is, and how many pixels a point has there.
#[derive(Clone, Copy)]
struct Place {
    frame: Frame,
    scale: f64,
}

impl Place {
    /// GTK puts windows at whole points.
    fn new(f: Frame, scale: f64) -> Self {
        Self { frame: Frame { x: f.x.round(), y: f.y.round(), ..f }, scale }
    }

    fn pixels(&self) -> (u32, u32) {
        let px = |n: f64| (n * self.scale).round().max(1.0) as u32;
        (px(self.frame.w), px(self.frame.h))
    }

    /// The window round the picture: its corner and its size.
    fn window(&self) -> Rectangle {
        let f = self.frame;
        Rectangle { x: (f.x - ROUND) as c_int, y: (f.y - ROUND) as c_int, w: (f.w + 2.0 * ROUND).ceil() as c_int, h: (f.h + 2.0 * ROUND).ceil() as c_int }
    }

    /// Where a button is on the screen.
    fn badge(&self, badge: Badge) -> Frame {
        let f = self.frame;
        let (x, y) = match badge {
            Badge::Close => (f.x + f.w, f.y),
            Badge::Resize => (f.x + f.w, f.y + f.h),
            Badge::Add => (f.x, f.y),
        };
        Frame::new(x - ROUND, y - ROUND, BADGE, BADGE)
    }

    /// The top-left corner as the settings keep it.
    fn saved(&self) -> (i32, i32) {
        (self.frame.x as i32, self.frame.y as i32)
    }

    /// Where a window of `w` x `h` points goes: where it was left if that is
    /// still on a screen, otherwise the top right corner of the main screen.
    fn first(saved: Option<(i32, i32)>, w: f64, h: f64) -> Self {
        if let Some((x, y)) = saved {
            let frame = Frame::new(x as f64, y as f64, w, h);
            if let Some(s) = Screen::at(frame.center()) {
                return Self::new(floating::snap(frame, s.area), s.scale);
            }
        }
        match Screen::main() {
            Some(s) => Self::new(floating::snap(Frame::new(s.area.x + s.area.w - w, s.area.y, w, h), s.area), s.scale),
            None => Self::new(Frame::new(0.0, 0.0, w, h), 1.0),
        }
    }
}

/// The window held with the mouse.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the mouse went down, on the screen and in the picture.
    mouse: (f64, f64),
    grab: (f64, f64),
    moved: bool,
}

/// A button on a corner held down; the one that resizes takes the corner along.
#[derive(Clone, Copy)]
struct Hold {
    badge: Badge,
    /// Where the mouse went down, and how far from it the picture's bottom-right corner was.
    mouse: (f64, f64),
    grab: (f64, f64),
    /// The size last asked for, in percent.
    asked: u32,
    moved: bool,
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

/// What of the window is under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Picture,
    Badge(Badge),
}

type Words = (fn(&[u32]) -> String, &'static str);

/// What the window's signals and the app work on, both on the main thread.
/// Nothing in a RefCell stays borrowed while GTK is asked for something that
/// may give a signal.
struct State {
    on_event: Box<dyn Fn(Event)>,
    /// Null until the window first shows.
    window: Cell<Object>,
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
    /// The last picture, to draw the window at another size until the next comes, and that as it is drawn.
    picture: RefCell<Option<Pixmap>>,
    drawn: RefCell<Option<Pixels>>,
    theme: Cell<&'static Theme>,
    drag: Cell<Option<Drag>>,
    /// While a layout is edited: where the mouse went down, to move the window
    /// from there if that was on no widget.
    pressed: Cell<Option<Drag>>,
    hold: Cell<Option<Hold>>,
    /// The mouse is over the window: the buttons show.
    hover: Cell<bool>,
    /// The buttons show, and the one under the mouse, or held, is drawn in colour.
    badges: Cell<bool>,
    lit: Cell<Option<Badge>>,
    /// While a layout is edited: the mouse is over the picture.
    inside: Cell<bool>,
    /// It stays under another window for now, instead of being above all.
    under: Cell<bool>,
    /// Where the mouse was last, on the screen.
    mouse: Cell<(f64, f64)>,
    /// How far the wheel turned since it last switched, and when it last turned and switched.
    wheel: Cell<(f64, Option<Instant>, Option<Instant>)>,
}

impl State {
    fn is_shown(&self) -> bool {
        self.shown.get().0 != WindowKind::Off
    }

    /// The buttons there are now: the one for the gallery only while a layout is edited.
    fn shown_badges(&self) -> impl Iterator<Item = Badge> {
        let (on, editing) = (self.badges.get(), self.editing.get().is_some());
        BADGES.into_iter().filter(move |b| on && (*b != Badge::Add || editing))
    }

    /// What of the window is at this point of the screen.
    fn part_at(&self, (x, y): (f64, f64)) -> Option<Part> {
        let place = self.place.get();
        let badge = self.shown_badges().find(|b| {
            let (cx, cy) = place.badge(*b).center();
            (x - cx).hypot(y - cy) <= ROUND
        });
        badge.map(Part::Badge).or_else(|| (self.is_shown() && place.frame.contains(x, y)).then_some(Part::Picture))
    }

    /// Whether the mouse is over the window or a button on it now.
    fn over(&self) -> bool {
        self.part_at(self.mouse.get()).is_some()
    }

    /// Where the mouse is, as a fraction of the picture from its top left.
    fn point(&self) -> (f64, f64) {
        let (f, (x, y)) = (self.place.get().frame, self.mouse.get());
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
        let f = self.place.get().frame;
        Screen::at((f.x + 1.0, f.y + 1.0)).map(|s| floating::edit_area(s.area))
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
        // SAFETY: GTK is started, on this thread; the window stays until `FloatingWindow` goes.
        unsafe {
            let w = gtk::gtk_window_new(gtk::TOPLEVEL);
            gtk::gtk_window_set_title(w, c"FleetStrip".as_ptr());
            gtk::gtk_window_set_decorated(w, 0);
            // Desktops show and hide such windows at once, and list them nowhere.
            gtk::gtk_window_set_type_hint(w, gtk::HINT_UTILITY);
            gtk::gtk_window_set_skip_taskbar_hint(w, 1);
            gtk::gtk_window_set_skip_pager_hint(w, 1);
            gtk::gtk_window_set_accept_focus(w, 0);
            gtk::gtk_window_set_focus_on_map(w, 0);
            gtk::gtk_window_set_keep_above(w, !self.under.get() as c_int);
            gtk::gtk_window_stick(w);
            gtk::make_clear(w);
            gtk::gtk_widget_add_events(w, gtk::MOUSE);
            gtk::part(w);
            // To the desktop the clear part is a shadow: it goes over the edge of the screen as one does.
            let round = ROUND as c_int;
            gtk::gdk_window_set_shadow_width(gtk::gtk_widget_get_window(w), round, round, round, round);
            self.window.set(w);
            self.hear(w);
        }
    }

    /// Has the window's signals come here.
    fn hear(self: &Rc<Self>, window: Object) {
        let weak = Rc::downgrade(self);
        // SAFETY: what the signal comes with, while it is given.
        gtk::on_event(window, c"draw", move |cr| {
            if let Some(s) = weak.upgrade() {
                unsafe { s.draw(cr) };
            }
            true
        });
        type Hear = fn(&State, Mouse);
        let mouse: [(&std::ffi::CStr, Hear); 4] = [
            (c"motion-notify-event", State::moved),
            (c"enter-notify-event", State::moved),
            (c"button-press-event", State::down),
            (c"button-release-event", State::up),
        ];
        for (signal, hear) in mouse {
            let weak = Rc::downgrade(self);
            gtk::on_event(window, signal, move |event| {
                // SAFETY: as above.
                let m = unsafe { Mouse::of(event) };
                if m.button != 0 {
                    // SAFETY: as above.
                    unsafe { gtk::note_press(event) };
                }
                if let Some(s) = weak.upgrade() {
                    s.mouse.set(m.root);
                    hear(&s, m);
                }
                true
            });
        }
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"leave-notify-event", move |event| {
            if let Some(s) = weak.upgrade() {
                // SAFETY: as above.
                s.mouse.set(unsafe { Mouse::of(event) }.root);
                s.left();
            }
            true
        });
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"scroll-event", move |event| {
            // SAFETY: as above.
            let (x, y) = unsafe { gtk::turned(event) };
            if let Some(s) = weak.upgrade().filter(|s| s.editing.get().is_none()) {
                // Down or to the right goes to the next desktop.
                if let Some(way) = s.turned(if y.abs() >= x.abs() { y } else { x }) {
                    (s.on_event)(Event::Swipe(way));
                }
            }
            true
        });
        // Desktops cut what is left to the mouse down to the window as it was: it is told again once that has its new size.
        let weak = Rc::downgrade(self);
        let had = Cell::new((0, 0));
        gtk::on_event(window, c"configure-event", move |_| {
            let (mut w, mut h) = (0, 0);
            // SAFETY: a window of our own, and places of the right size.
            unsafe { gtk::gtk_window_get_size(window, &mut w, &mut h) };
            if had.replace((w, h)) != (w, h) {
                if let Some(s) = weak.upgrade() {
                    s.shape();
                }
            }
            false
        });
        // The mouse was taken away, as by a menu.
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"grab-broken-event", move |_| {
            if let Some(s) = weak.upgrade() {
                s.let_go();
            }
            false
        });
        // Alt+F4 finds its way here on some desktops: the window only hides.
        let weak = Rc::downgrade(self);
        gtk::on_event(window, c"delete-event", move |_| {
            if let Some(s) = weak.upgrade() {
                (s.on_event)(Event::Close);
            }
            true
        });
        // SAFETY: the screen that is open, which outlives the window.
        let screen = unsafe { gtk::gdk_screen_get_default() };
        for signal in [c"monitors-changed", c"size-changed"] {
            let weak = Rc::downgrade(self);
            gtk::on(screen, signal, move || {
                if let Some(s) = weak.upgrade() {
                    s.screens_changed();
                }
            });
        }
    }

    /// Draws the window: the picture, and the buttons over its corners.
    ///
    /// # Safety
    ///
    /// `cr` is what the window's signal for drawing gave, during that.
    unsafe fn draw(&self, cr: Object) {
        let scale = self.place.get().scale;
        // Opaque while its layout is edited, to see what one is doing.
        let settings = self.settings.borrow().as_ref().map_or(100, WindowSettings::opacity);
        let opacity = if self.editing.get().is_some() { 100 } else { settings };
        // SAFETY: the caller's.
        unsafe {
            gtk::clear(cr);
            if let Some(p) = self.drawn.borrow().as_ref() {
                p.paint(cr, (ROUND, ROUND), opacity as f64 / 100.0);
            }
            let (f, w) = (self.place.get(), self.place.get().window());
            for b in self.shown_badges() {
                let Some(p) = crate::screens::badge(b, self.theme.get(), self.lit.get() == Some(b), scale as f32) else { continue };
                let at = f.badge(b);
                Pixels::new(&p, scale).paint(cr, (at.x - w.x as f64, at.y - w.y as f64), 1.0);
            }
        }
    }

    /// Makes the last picture fit the window as it is now, and shows the window if it was hidden.
    fn refresh(&self) {
        let (window, place) = (self.window.get(), self.place.get());
        if window.is_null() || !self.is_shown() {
            return;
        }
        let radius = floating::corner_at(self.fraction.get()) * place.scale;
        let made = self.picture.borrow().as_ref().and_then(|p| crate::screens::framed(p, place.pixels(), radius as f32, (OUTLINE * place.scale) as f32, self.theme.get()));
        let Some(made) = made else { return };
        self.drawn.replace(Some(Pixels::new(&made, place.scale)));
        // SAFETY: a window of our own.
        unsafe {
            if gtk::gtk_widget_get_visible(window) == 0 {
                self.put();
                gtk::gtk_widget_show(window);
                // Some desktops forget where a window hidden before is to be.
                self.put();
            }
            gtk::gtk_widget_queue_draw(window);
        }
    }

    /// Moves and sizes the window to its place, and leaves the mouse what is clear.
    fn put(&self) {
        let (window, r) = (self.window.get(), self.place.get().window());
        if window.is_null() {
            return;
        }
        // SAFETY: a window of our own.
        unsafe {
            gtk::gtk_window_move(window, r.x, r.y);
            gtk::gtk_window_resize(window, r.w, r.h);
        }
        self.shape();
    }

    fn shape(&self) {
        let (window, place) = (self.window.get(), self.place.get());
        if window.is_null() {
            return;
        }
        let w = place.window();
        let within = |f: Frame| Rectangle { x: f.x as c_int - w.x, y: f.y as c_int - w.y, w: f.w.ceil() as c_int, h: f.h.ceil() as c_int };
        let parts: Vec<Rectangle> = std::iter::once(place.frame).chain(self.shown_badges().map(|b| place.badge(b))).map(within).collect();
        // SAFETY: a window of our own.
        unsafe {
            gtk::shape(gtk::gtk_widget_input_shape_combine_region, window, &parts);
            // Where nothing can be clear, the part round the picture is not there at all.
            if gtk::gdk_screen_is_composited(gtk::gdk_screen_get_default()) == 0 {
                gtk::shape(gtk::gtk_widget_shape_combine_region, window, &parts);
            }
        }
    }

    fn redraw(&self) {
        if !self.window.get().is_null() {
            // SAFETY: a window of our own.
            unsafe { gtk::gtk_widget_queue_draw(self.window.get()) };
        }
    }

    fn hide(&self) {
        if self.is_shown() {
            self.shown.set((WindowKind::Off, 0));
            self.hover.set(false);
            self.show_badges(false);
            // SAFETY: a window of our own.
            unsafe { gtk::gtk_widget_hide(self.window.get()) };
            // Shown again, it starts with a new picture.
            self.picture.replace(None);
            self.drawn.replace(None);
        }
    }

    fn show_badges(&self, on: bool) {
        self.badges.set(on);
        let under = self.hold.get().map(|h| h.badge).or(match self.part_at(self.mouse.get()) {
            Some(Part::Badge(b)) => Some(b),
            _ => None,
        });
        self.light(under);
        self.shape();
        self.redraw();
    }

    /// Draws the button under the mouse in colour, and says what it does once the mouse rests there.
    fn light(&self, badge: Option<Badge>) {
        if self.lit.replace(badge) == badge {
            return;
        }
        let tip = self.words.get().and_then(|(resize, add)| match badge? {
            Badge::Close => None,
            Badge::Resize => Some(resize(&self.offered())),
            Badge::Add => Some(add.to_string()),
        });
        if !self.window.get().is_null() {
            let tip = tip.map(|t| gtk::text(&t));
            // SAFETY: a window of our own; the text is copied.
            unsafe { gtk::gtk_widget_set_tooltip_text(self.window.get(), tip.as_ref().map_or(null(), |t| t.as_ptr())) };
        }
        self.redraw();
    }

    /// Puts the picture at `place`. On a screen of another scale it has as many points as before, and other pixels.
    fn go(&self, place: Place) {
        let was = self.place.replace(place);
        if was.scale != place.scale || (was.frame.w, was.frame.h) != (place.frame.w, place.frame.h) {
            self.put();
            self.refresh();
        } else if was.frame != place.frame && !self.window.get().is_null() {
            let r = place.window();
            // SAFETY: a window of our own.
            unsafe { gtk::gtk_window_move(self.window.get(), r.x, r.y) };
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
        let ((x, y), was) = (self.mouse.get(), self.place.get());
        if !drag.moved && (x - drag.mouse.0).hypot(y - drag.mouse.1) < CLICK {
            return;
        }
        drag.moved = true;
        self.drag.set(Some(drag));
        let wanted = Frame { x: x - drag.grab.0, y: y - drag.grab.1, ..was.frame };
        self.go(match Screen::at((x, y)) {
            Some(s) => Place::new(floating::snap(wanted, self.room(s)), s.scale),
            None => Place::new(wanted, was.scale),
        });
    }

    /// The part of a screen the window may take: with a layout edited, less the room for the buttons on its corners.
    fn room(&self, s: Screen) -> Frame {
        if self.editing.get().is_some() { floating::edit_area(s.area) } else { s.area }
    }

    /// The bottom-right corner goes with the mouse, which holds it: asks for the size nearest to it.
    fn stretch(&self, mut hold: Hold) {
        let ((x, y), f) = (self.mouse.get(), self.place.get().frame);
        if !hold.moved && (x - hold.mouse.0).hypot(y - hold.mouse.1) < CLICK {
            return;
        }
        hold.moved = true;
        let size = floating::size_for(self.layout(), x + hold.grab.0 - f.x, y + hold.grab.1 - f.y, &self.offered());
        let asked = std::mem::replace(&mut hold.asked, size);
        self.hold.set(Some(hold));
        if size != asked {
            (self.on_event)(Event::Resize(size));
        }
    }

    /// Which way a turn of the wheel goes, in notches, once it has gone far enough.
    fn turned(&self, by: f64) -> Option<i32> {
        let now = Instant::now();
        let (gone, turned, switched) = self.wheel.get();
        let ago = |t: Option<Instant>| t.map_or(Duration::MAX, |t| now - t);
        if ago(switched) < WHEEL_PAUSE {
            self.wheel.set((0.0, Some(now), switched));
            return None;
        }
        // What was left of a turn long ago does not count.
        let gone = by + if ago(turned) < Duration::from_secs(1) { gone } else { 0.0 };
        if gone.abs() < 1.0 {
            self.wheel.set((gone, Some(now), switched));
            return None;
        }
        self.wheel.set((0.0, Some(now), Some(now)));
        Some(gone.signum() as i32)
    }

    /// The screens or their scale changed: the window stays on one, near where it was.
    fn screens_changed(&self) {
        if !self.is_shown() {
            return;
        }
        let was = self.place.get();
        if let Some(s) = Screen::at(was.frame.center()).or_else(Screen::main) {
            self.go(Place::new(floating::snap(was.frame, self.room(s)), s.scale));
        }
    }

    fn down(&self, m: Mouse) {
        let ((x, y), f) = (m.root, self.place.get().frame);
        match (m.button, self.part_at(m.root)) {
            // A second and third press in a row come as such, too.
            _ if m.kind != gtk::BUTTON_PRESS => {}
            (1, Some(Part::Badge(badge))) => {
                let grab = (f.x + f.w - x, f.y + f.h - y);
                self.hold.set(Some(Hold { badge, mouse: m.root, grab, asked: self.percent(), moved: false }));
                self.light(Some(badge));
            }
            (1, Some(Part::Picture)) => {
                let drag = Some(Drag { mouse: m.root, grab: (x - f.x, y - f.y), moved: false });
                if self.editing.get().is_some() {
                    self.pressed.set(drag);
                    (self.on_event)(Event::Pointer(Pointer::Down, self.point()));
                } else {
                    self.drag.set(drag);
                }
            }
            (3, Some(Part::Picture)) => (self.on_event)(Event::Menu(self.point())),
            _ => {}
        }
    }

    fn moved(&self, m: Mouse) {
        let part = self.part_at(m.root);
        if let Some(drag) = self.drag.get() {
            return self.drag_window(drag);
        }
        if let Some(hold) = self.hold.get() {
            return match hold.badge {
                Badge::Resize => self.stretch(hold),
                b => self.light((part == Some(Part::Badge(b))).then_some(b)),
            };
        }
        if self.pressed.get().is_some() {
            return (self.on_event)(Event::Pointer(Pointer::Drag, self.point()));
        }
        self.light(match part {
            Some(Part::Badge(b)) => Some(b),
            _ => None,
        });
        if self.editing.get().is_some() {
            let inside = part == Some(Part::Picture);
            if inside {
                (self.on_event)(Event::Pointer(Pointer::Move, self.point()));
            } else if self.inside.get() {
                (self.on_event)(Event::Pointer(Pointer::Leave, (0.0, 0.0)));
            }
            self.inside.set(inside);
        } else if part.is_some() && !self.hover.get() {
            (self.on_event)(Event::Hover(true));
        }
    }

    fn up(&self, m: Mouse) {
        if m.button != 1 {
            return;
        }
        if let Some(h) = self.hold.take() {
            let on = self.part_at(m.root) == Some(Part::Badge(h.badge));
            self.light(on.then_some(h.badge));
            return match h {
                // The mouse may have ended up outside the window it made smaller.
                h if h.moved => (self.on_event)(Event::Hover(self.over())),
                h if on && h.badge == Badge::Resize => (self.on_event)(Event::Sizes),
                // Let go on the button, not after sliding off it: clicked.
                h if on => (self.on_event)(if h.badge == Badge::Add { Event::Add } else { Event::Close }),
                _ => {}
            };
        }
        // Letting go of the mouse forgets the drag.
        let (drag, pressed) = (self.drag.take(), self.pressed.take());
        if self.editing.get().is_some() {
            // A window moved while editing stays only until editing ends: nothing to keep.
            if drag.is_some() || pressed.is_some() {
                (self.on_event)(Event::Pointer(Pointer::Up, self.point()));
            }
            return;
        }
        match drag {
            Some(d) if d.moved => (self.on_event)(Event::Moved(self.place.get().saved())),
            Some(_) => (self.on_event)(Event::Click(self.point())),
            None => {}
        }
    }

    /// The mouse left the window, or something else has it now, such as a menu.
    fn left(&self) {
        // Held, it only went faster than the window.
        if self.drag.get().is_some() || self.hold.get().is_some() || self.pressed.get().is_some() {
            return;
        }
        self.light(None);
        if self.inside.replace(false) {
            (self.on_event)(Event::Pointer(Pointer::Leave, (0.0, 0.0)));
        }
        (self.on_event)(Event::Hover(false));
    }

    /// Forgets what the mouse held.
    fn let_go(&self) {
        self.drag.set(None);
        self.hold.set(None);
        // A widget held is let go where it is.
        if self.pressed.take().is_some() {
            (self.on_event)(Event::Pointer(Pointer::Up, self.point()));
        }
    }
}

pub struct FloatingWindow {
    state: Rc<State>,
}

impl Drop for FloatingWindow {
    fn drop(&mut self) {
        let window = self.state.window.replace(null_mut());
        if !window.is_null() {
            // SAFETY: a window of our own, not used after this.
            unsafe { gtk::gtk_widget_destroy(window) };
        }
    }
}

impl FloatingWindow {
    /// Must be made on the thread GTK was started on.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        let state = State {
            on_event: Box::new(on_event),
            window: Cell::new(null_mut()),
            words: Cell::new(None),
            settings: RefCell::new(None),
            strip: Cell::new((crate::screens::WIDTH, crate::screens::HEIGHT)),
            shown: Cell::new((WindowKind::Off, 0)),
            fraction: Cell::new(1.0),
            editing: Cell::new(None),
            place: Cell::new(Place { frame: Frame::new(0.0, 0.0, 0.0, 0.0), scale: 1.0 }),
            placed: Cell::new(false),
            picture: RefCell::new(None),
            drawn: RefCell::new(None),
            theme: Cell::new(&DARK),
            drag: Cell::new(None),
            pressed: Cell::new(None),
            hold: Cell::new(None),
            hover: Cell::new(false),
            badges: Cell::new(false),
            lit: Cell::new(None),
            inside: Cell::new(false),
            under: Cell::new(false),
            mouse: Cell::new((f64::MIN, f64::MIN)),
            wheel: Cell::new((0.0, None, None)),
        };
        Self { state: Rc::new(state) }
    }

    /// Speaks the user's language in the buttons' tips.
    pub fn set_language(&mut self, t: &Strings) {
        self.state.words.set(Some((t.window_resize_tip, t.add_widget)));
    }

    /// Keeps the window among the others, under the one in front, or with None above all others again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        let st = &self.state;
        st.under.set(other.is_some());
        if !st.window.get().is_null() {
            // SAFETY: a window of our own.
            unsafe { gtk::keep_above(st.window.get(), other) };
        }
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
                st.redraw();
            }
            return;
        }
        st.create();
        let (w, h) = st.set_shown(s);
        let place = if !st.placed.replace(true) {
            Place::first(s.position, w, h)
        } else {
            let was = st.place.get();
            let screen = Screen::at(was.frame.center()).or_else(Screen::main);
            let area = screen.map_or(was.frame, |s| s.area);
            Place::new(floating::resized(was.frame, w, h, area), screen.map_or(was.scale, |s| s.scale))
        };
        st.place.set(place);
        st.put();
        st.refresh();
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
            st.inside.set(false);
            st.hide();
            // Not shown before, it goes where it was left, and not where the layout was.
            st.placed.set(edited.before.is_some());
            if let Some(place) = edited.before {
                st.place.set(place);
            }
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
        let screen = if st.is_shown() { Screen::at(was.frame.center()) } else { None }.or_else(Screen::main);
        let (whole, scale) = screen.map_or((Frame::new(0.0, 0.0, w as f64, h as f64), 1.0), |s| (s.area, s.scale));
        let (cx, cy) = if st.is_shown() { was.frame.center() } else { whole.center() };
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
        st.drawn.replace(None);
        st.place.set(Place::new(floating::snap(Frame::new(cx - fw / 2.0, cy - fh / 2.0, fw, fh), area), scale));
        st.put();
        // The buttons stay while editing, whatever the mouse does.
        st.hover.set(false);
        st.show_badges(true);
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
        st.go(Place::new(floating::snap(frame, area), was.scale));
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
        self.state.refresh();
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
            st.show_badges(over);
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
        let frame = Frame { w, h, ..was.frame };
        let frame = Screen::at((frame.x + 1.0, frame.y + 1.0)).map_or(frame, |sc| floating::snap(frame, sc.area));
        st.go(Place::new(frame, was.scale));
        let position = st.place.get().saved();
        if s.position != Some(position) {
            s.position = Some(position);
            (st.on_event)(Event::Moved(position));
        }
        st.settings.replace(Some(s));
        self.find_mouse();
        true
    }

    /// The window to anchor a menu to: menus here open under the mouse.
    pub fn view(&self) -> Option<*const c_void> {
        Some(self.state.window.get() as *const c_void).filter(|w| !w.is_null())
    }

    /// Where the window's picture is on the screen, in points, y growing downward.
    pub fn frame(&self) -> Option<Frame> {
        self.state.is_shown().then(|| self.state.place.get().frame)
    }

    /// Where the point `middle` of the screen is, as a fraction of the picture
    /// from its top left, if the mouse at `mouse` is over the window.
    pub fn picture_point(&self, mouse: (f64, f64), middle: (f64, f64)) -> Option<(f64, f64)> {
        let f = self.frame().filter(|f| f.contains(mouse.0, mouse.1))?;
        Some(((middle.0 - f.x) / f.w, (middle.1 - f.y) / f.h))
    }
}

/// Run from the one test that has GTK, on its thread.
#[cfg(test)]
pub fn check() {
    use crate::platform::linux::gtk::settle;
    const STRIP: (u32, u32) = (1067, 400);
    let picture = |w: u32, h: u32| [10, 200, 30, 255].repeat((w * h) as usize);
    let events: Rc<RefCell<Vec<Event>>> = Rc::default();
    let heard = events.clone();
    let took = || std::mem::take(&mut *events.borrow_mut());
    let mut w = FloatingWindow::new(move |e| heard.borrow_mut().push(e));
    let mut s = WindowSettings { show: WindowKind::Strip, size: 50, ..Default::default() };
    w.apply(&s, STRIP);
    w.show_picture(picture(533, 200), 533, 200, &DARK);
    settle();
    let area = Screen::main().unwrap().area;
    let f = w.frame().unwrap();
    // First it goes to the top right corner of the screen, and says so.
    assert_eq!((f.x, f.y, f.h), ((area.x + area.w - floating::GAP - 533.5).round(), area.y + floating::GAP, 200.0));
    let st = w.state.clone();
    assert!(took().contains(&Event::Moved((f.x as i32, f.y as i32))));
    s.position = Some((f.x as i32, f.y as i32));
    let at = |x: f64, y: f64| {
        let m = Mouse { at: (0.0, 0.0), root: (x, y), button: 1, kind: gtk::BUTTON_PRESS };
        st.mouse.set(m.root);
        m
    };
    // The mouse comes over it: the buttons show, and are there to be clicked.
    let (cx, cy) = f.center();
    assert_eq!(st.part_at((f.x + f.w + 5.0, f.y - 5.0)), None);
    st.moved(at(cx, cy));
    assert_eq!(took(), [Event::Hover(true)]);
    w.hover(true);
    assert_eq!(st.part_at((f.x + f.w + 5.0, f.y - 5.0)), Some(Part::Badge(Badge::Close)));
    st.down(at(f.x + f.w, f.y));
    st.up(at(f.x + f.w, f.y));
    assert_eq!(took(), [Event::Close]);
    // Slid off, a button does nothing.
    st.down(at(f.x + f.w, f.y));
    st.up(at(cx, cy));
    assert_eq!(took(), []);
    // A click, and a drag, which snaps to the edge of the screen.
    st.down(at(cx, cy));
    st.up(at(cx + 1.0, cy));
    assert!(matches!(took()[..], [Event::Click((x, y))] if (x - 0.5).abs() < 0.01 && (y - 0.5).abs() < 0.01));
    st.down(at(cx, cy));
    st.moved(at(area.x + 300.0, area.y + area.h - 90.0));
    st.up(at(area.x + 300.0, area.y + area.h - 90.0));
    settle();
    let g = w.frame().unwrap();
    assert_eq!((g.x, g.y + g.h), ((area.x + 300.0 - f.w / 2.0).round(), area.y + area.h - floating::GAP));
    assert_eq!(took(), [Event::Moved((g.x as i32, g.y as i32))]);
    // The desktop has it where it says it is.
    let (mut x, mut y) = (0, 0);
    unsafe { gtk::gtk_window_get_position(st.window.get(), &mut x, &mut y) };
    assert_eq!((x, y), (g.x as i32 - ROUND as i32, g.y as i32 - ROUND as i32));
    // The corner dragged asks for the nearest size, once.
    st.down(at(g.x + g.w, g.y + g.h));
    st.moved(at(g.x + 260.0, g.y + 95.0));
    st.moved(at(g.x + 262.0, g.y + 96.0));
    assert_eq!(took(), [Event::Resize(25)]);
    assert!(w.resize(25));
    st.up(at(g.x + 262.0, g.y + 96.0));
    assert_eq!(w.sizes(), [(75, true, false), (50, true, false), (25, true, true)]);
    took();
    // The wheel: a notch is a turn, and parts of one add up.
    assert_eq!((st.turned(0.4), st.turned(0.4), st.turned(0.4)), (None, None, Some(1)));
    assert_eq!(st.turned(-1.0), None);
    // Edited, the mouse works on the layout, and leaves it for a button.
    let fraction = w.edit(Some((1920, 400)));
    w.show_picture(picture(960, 200), 960, 200, &DARK);
    settle();
    let e = w.frame().unwrap();
    assert_eq!(e.w, 1920.0 * fraction);
    took();
    st.moved(at(e.x + e.w / 4.0, e.y + e.h / 2.0));
    st.moved(at(e.x, e.y));
    st.down(at(e.x, e.y));
    st.up(at(e.x, e.y));
    assert_eq!(took(), [Event::Pointer(Pointer::Move, (0.25, 0.5)), Event::Pointer(Pointer::Leave, (0.0, 0.0)), Event::Add]);
    // On no widget, the window goes with the mouse.
    st.down(at(e.x + 100.0, e.y + 50.0));
    w.move_with_mouse();
    st.moved(at(e.x + 100.0, e.y - 50.0));
    st.up(at(e.x + 100.0, e.y - 50.0));
    assert_eq!(took().last(), Some(&Event::Pointer(Pointer::Up, (100.0 / e.w, 50.0 / e.h))));
    assert_eq!(w.frame().unwrap().y, e.y - 100.0);
    // And back to where it was.
    w.edit(None);
    assert_eq!((w.frame().unwrap().x, w.frame().unwrap().y), (g.x, g.y));
    s.show = WindowKind::Off;
    w.apply(&s, STRIP);
    assert!(w.frame().is_none());
}
