//! The gallery on Linux: a window beside the layout being edited, above other
//! windows as that is and without taking the keyboard. All in it is drawn by
//! `previews`; only its frame and the menu of sizes are the desktop's. A
//! preview dragged carries a picture of the widget under the mouse, nearly as
//! large as it will be; the app is told where that is all along.
//!
//! Points on the screen are as for the floating window.

use super::floating::Screen;
use super::gtk::{self, Mouse, Object, Pixels, Rectangle};
use super::shell;
use crate::floating::Frame;
use crate::gallery::{self, Event, Shown};
use crate::layout::Kind;
use crate::platform::previews::{CLICK, Followed, NOTCH, OPAQUE, Part, Previews, flipped};
use std::cell::{Cell, RefCell};
use std::ffi::c_int;
use std::rc::Rc;

/// How often it is looked whether the desktop has put its frame round the window, in milliseconds.
const FRAMED: u32 = 80;

/// The mouse held down on a part.
#[derive(Clone, Copy)]
struct Press {
    part: Part,
    /// Where it went down, on the screen and in the window, and how far the previews were scrolled.
    mouse: Mouse,
    scrolled: f64,
}

/// The widget being dragged: a window with its picture.
#[derive(Clone, Copy)]
struct Load {
    window: Object,
    kind: Kind,
    size: [u8; 2],
    /// The picture's size, and where in it the mouse holds it, in points.
    points: (f64, f64),
    held: (f64, f64),
}

/// What the window's signals and the app work on, both on the main thread.
struct Wall {
    on_event: Rc<dyn Fn(Event)>,
    window: Object,
    /// The part of the window that is drawn: all but the desktop's frame.
    inside: Object,
    previews: Previews,
    press: Cell<Option<Press>>,
    load: Cell<Option<Load>>,
}

impl Wall {
    /// The window, hidden, to have this place.
    fn new(on_event: Rc<dyn Fn(Event)>, shown: &Shown, at: Frame, scale: f64) -> Rc<Self> {
        // SAFETY: GTK is started, on this thread; the window stays until `close`.
        let (window, inside) = unsafe {
            let window = gtk::gtk_window_new(gtk::TOPLEVEL);
            gtk::gtk_window_set_type_hint(window, gtk::HINT_UTILITY);
            gtk::gtk_window_set_skip_taskbar_hint(window, 1);
            gtk::gtk_window_set_accept_focus(window, 0);
            gtk::gtk_window_set_focus_on_map(window, 0);
            gtk::gtk_window_set_keep_above(window, 1);
            gtk::gtk_window_set_default_size(window, at.w as c_int, at.h as c_int);
            gtk::gtk_window_move(window, at.x as c_int, at.y as c_int);
            let inside = gtk::gtk_drawing_area_new();
            gtk::gtk_widget_set_size_request(inside, gallery::LEAST.0 as c_int, gallery::LEAST.1 as c_int);
            gtk::gtk_widget_add_events(inside, gtk::MOUSE);
            gtk::gtk_container_add(window, inside);
            gtk::part(window);
            (window, inside)
        };
        // SAFETY: a widget of our own; the previews go before it does.
        let previews = Previews::new(shown, scale, move || unsafe { gtk::gtk_widget_queue_draw(inside) });
        let wall = Rc::new(Self { on_event, window, inside, previews, press: Cell::new(None), load: Cell::new(None) });
        wall.previews.resize(((at.w * scale) as u32, (at.h * scale) as u32));
        wall.hear();
        wall
    }

    /// Has the window's signals come here.
    fn hear(self: &Rc<Self>) {
        let hear = |signal: &std::ffi::CStr, f: fn(&Self, Object)| {
            let weak = Rc::downgrade(self);
            gtk::on_event(self.inside, signal, move |with| {
                if let Some(wall) = weak.upgrade() {
                    f(&wall, with);
                }
                true
            });
        };
        // SAFETY, for each: what the signal comes with, while it is given.
        hear(c"draw", |wall, cr| {
            if let Some(p) = wall.previews.draw() {
                unsafe { Pixels::ready(p, wall.previews.scale.get()).paint(cr, (0.0, 0.0), 1.0) };
            }
        });
        hear(c"size-allocate", |wall, _| wall.fill());
        hear(c"motion-notify-event", |wall, event| wall.moved(unsafe { Mouse::of(event) }));
        hear(c"leave-notify-event", |wall, _| wall.previews.light(None));
        hear(c"button-press-event", |wall, event| {
            unsafe { gtk::note_press(event) };
            wall.down(unsafe { Mouse::of(event) });
        });
        hear(c"button-release-event", |wall, event| wall.up(unsafe { Mouse::of(event) }));
        hear(c"scroll-event", |wall, event| {
            let p = &wall.previews;
            p.scroll_to(p.scrolled.get() + unsafe { gtk::turned(event) }.1 * NOTCH);
            p.light(p.part_at(unsafe { Mouse::of(event) }.at));
        });
        hear(c"grab-broken-event", |wall, _| wall.let_go());
        let weak = Rc::downgrade(self);
        // Closed by its frame, it only hides: the app lets go of it.
        gtk::on_event(self.window, c"delete-event", move |_| {
            if let Some(wall) = weak.upgrade() {
                wall.let_go();
                unsafe { gtk::gtk_widget_hide(wall.window) };
            }
            true
        });
    }

    /// Makes room for the desktop's frame, once the window has one: with that,
    /// it is to be as large as `at`, or it would lie over the layout.
    fn fit(self: &Rc<Self>, at: Frame, tries: u32) {
        let weak = Rc::downgrade(self);
        gtk::after(FRAMED, move || {
            let Some(wall) = weak.upgrade().filter(|w| w.is_visible()) else { return };
            let (mut whole, mut w, mut h) = (Rectangle::default(), 0, 0);
            // SAFETY: a window of our own, which `close` lets go of only together with the wall; places of the right size.
            unsafe {
                gtk::gdk_window_get_frame_extents(gtk::gtk_widget_get_window(wall.window), &mut whole);
                gtk::gtk_window_get_size(wall.window, &mut w, &mut h);
                let (wide, high) = ((whole.w - w).max(0), (whole.h - h).max(0));
                if (wide, high) != (0, 0) {
                    gtk::gtk_window_resize(wall.window, (at.w as c_int - wide).max(1), (at.h as c_int - high).max(1));
                } else if tries > 1 {
                    wall.fit(at, tries - 1);
                }
            }
        });
    }

    /// Has the previews fill the window as it is now.
    fn fill(&self) {
        // SAFETY: a widget of our own.
        let (w, h, k) = unsafe { (gtk::gtk_widget_get_allocated_width(self.inside), gtk::gtk_widget_get_allocated_height(self.inside), gtk::gtk_widget_get_scale_factor(self.inside)) };
        if k as f64 != self.previews.scale.get() {
            self.previews.rescale(k as f64);
        }
        self.previews.resize(((w * k).max(1) as u32, (h * k).max(1) as u32));
    }

    fn down(&self, m: Mouse) {
        if m.button != 1 || m.kind != gtk::BUTTON_PRESS {
            return;
        }
        match self.previews.part_at(m.at) {
            Some(Part::Sizes(i)) => self.choose_size(i),
            Some(part) => {
                self.press.set(Some(Press { part, mouse: m, scrolled: self.previews.scrolled.get() }));
                self.previews.hold(Some(part));
            }
            None => {}
        }
    }

    fn moved(&self, m: Mouse) {
        let Some(press) = self.press.get() else {
            return self.previews.light(self.previews.part_at(m.at));
        };
        match press.part {
            Part::Bar => self.previews.drag_bar(press.scrolled, m.root.1 - press.mouse.root.1),
            Part::Preview(i) => {
                let far = (m.root.0 - press.mouse.root.0).hypot(m.root.1 - press.mouse.root.1) >= CLICK;
                if self.load.get().is_none() && far {
                    self.pick_up(i, press.mouse);
                }
                if let Some(load) = self.load.get() {
                    self.carry(load, m);
                }
            }
            Part::Sizes(_) => {}
        }
    }

    fn up(&self, m: Mouse) {
        if m.button != 1 {
            return;
        }
        let press = self.press.take();
        let load = self.put_down();
        match press.map(|p| p.part) {
            _ if load.is_some() => (self.on_event)(Event::Drop),
            Some(Part::Preview(i)) if self.previews.part_at(m.at) == Some(Part::Preview(i)) => {
                if let Some((kind, size)) = self.previews.widget(i) {
                    (self.on_event)(Event::Add(kind, size));
                }
            }
            _ => {}
        }
        self.previews.hold(None);
        self.previews.light(self.previews.part_at(m.at));
    }

    /// Asks which of its sizes a preview is to have, in a menu under the mouse.
    fn choose_size(&self, i: usize) {
        let Some((sizes, now, _)) = self.previews.sizes(i) else { return };
        let items: Vec<(String, bool)> = sizes.iter().map(|s| (format!("{} × {}", s[0], s[1]), *s == now)).collect();
        // The window is there for as long as a menu of its own is open.
        let window = self.window;
        shell::choose(&items, move |n| {
            OPEN.with_borrow(|open| {
                if let Some(wall) = open.as_ref().filter(|w| w.window == window) {
                    wall.previews.set_size(i, sizes[n]);
                }
            });
        });
    }

    /// The mouse, which went down on preview `i` at `from`, takes the widget
    /// along: a picture nearly as large as it is on the layout, held where the
    /// preview was.
    fn pick_up(&self, i: usize, from: Mouse) {
        let Some((kind, size)) = self.previews.widget(i) else { return };
        let Some((picture, held)) = self.previews.carried(i, from.at) else { return };
        let k = self.previews.scale.get();
        let points = (picture.width() as f64 / k, picture.height() as f64 / k);
        let pixels = Pixels::new(&picture, k);
        // SAFETY: GTK is started, on this thread; the window goes in `put_down`.
        let window = unsafe {
            let window = gtk::gtk_window_new(gtk::POPUP);
            gtk::make_clear(window);
            gtk::gtk_window_set_default_size(window, points.0.ceil() as c_int, points.1.ceil() as c_int);
            gtk::gtk_widget_realize(window);
            // The mouse goes through it.
            gtk::shape(gtk::gtk_widget_input_shape_combine_region, window, &[]);
            window
        };
        gtk::on_event(window, c"draw", move |cr| {
            // SAFETY: what the signal comes with, while it is given.
            unsafe {
                gtk::clear(cr);
                pixels.paint(cr, (0.0, 0.0), OPAQUE as f64 / 100.0);
            }
            true
        });
        self.load.set(Some(Load { window, kind, size, points, held: (held.0 / k, held.1 / k) }));
    }

    /// Takes the widget where the mouse is, and tells the app.
    fn carry(&self, load: Load, m: Mouse) {
        let (x, y) = (m.root.0 - load.held.0, m.root.1 - load.held.1);
        // SAFETY: windows of our own.
        let over = unsafe {
            gtk::gtk_window_move(load.window, x.round() as c_int, y.round() as c_int);
            gtk::gtk_widget_show(load.window);
            let (w, h) = (gtk::gtk_widget_get_allocated_width(self.inside), gtk::gtk_widget_get_allocated_height(self.inside));
            Frame::new(0.0, 0.0, w as f64, h as f64).contains(m.at.0, m.at.1)
        };
        let middle = (x + load.points.0 / 2.0, y + load.points.1 / 2.0);
        // Over the gallery it goes nowhere, even where that lies over the layout.
        (self.on_event)(Event::Carry(load.kind, load.size, (!over).then_some((m.root, middle))));
    }

    /// Takes the widget carried off the mouse, if there was one.
    fn put_down(&self) -> Option<Load> {
        let load = self.load.take()?;
        // SAFETY: a window of our own, not used after this.
        unsafe { gtk::gtk_widget_destroy(load.window) };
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

    fn is_visible(&self) -> bool {
        // SAFETY: a window of our own.
        unsafe { gtk::gtk_widget_get_visible(self.window) != 0 }
    }

    /// Calls the window what the menu does, in its language.
    fn name(&self) {
        let title = self.previews.shown.borrow().lang.strings().add_widget;
        // SAFETY: a window of our own; the text is copied.
        unsafe { gtk::gtk_window_set_title(self.window, gtk::text(title).as_ptr()) };
    }
}

thread_local! {
    /// The gallery that is open, for the menu of sizes, which outlives a click.
    static OPEN: RefCell<Option<Rc<Wall>>> = const { RefCell::new(None) };
}

pub struct GalleryWindow {
    on_event: Rc<dyn Fn(Event)>,
    open: Option<Rc<Wall>>,
    /// It stays under another window for now, instead of being above all.
    under: bool,
}

impl Drop for GalleryWindow {
    fn drop(&mut self) {
        self.close();
    }
}

impl GalleryWindow {
    /// The window, not open yet. `on_event` hears what is done in it.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        Self { on_event: Rc::new(on_event), open: None, under: false }
    }

    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|w| w.is_visible())
    }

    /// Opens the window beside the layout edited at `beside`, or brings it to the front.
    pub fn open(&mut self, shown: &Shown, beside: Frame) {
        if self.is_open() {
            self.follow(shown);
        } else {
            self.close();
            let screen = Screen::at(beside.center()).or_else(Screen::main);
            let (scale, area) = screen.map_or((1.0, beside), |s| (s.scale, s.area));
            let at = flipped(gallery::place(flipped(beside), flipped(area)));
            let wall = Wall::new(self.on_event.clone(), shown, at, scale);
            wall.name();
            wall.previews.make();
            // SAFETY: a window of our own.
            unsafe {
                gtk::gtk_window_set_keep_above(wall.window, !self.under as c_int);
                gtk::gtk_widget_show_all(wall.window);
                gtk::gtk_window_move(wall.window, at.x as c_int, at.y as c_int);
            }
            wall.fit(at, 10);
            OPEN.set(Some(wall.clone()));
            self.open = Some(wall);
        }
        self.say(None);
    }

    /// Closes the window, and lets its pictures go.
    pub fn close(&mut self) {
        if let Some(wall) = self.open.take() {
            OPEN.set(None);
            wall.let_go();
            // SAFETY: a window of our own, not used after this: what holds the wall else is done with it.
            unsafe { gtk::gtk_widget_destroy(wall.window) };
        }
    }

    /// Brings the window up to date while it is open.
    pub fn follow(&mut self, shown: &Shown) {
        let Some(wall) = self.open.as_ref().filter(|w| w.is_visible()) else { return };
        if wall.previews.follow(shown) == Followed::Anew {
            wall.let_go();
            wall.name();
        }
    }

    /// Says what is wrong at the window's foot, or what to do there (None).
    pub fn say(&self, problem: Option<&str>) {
        if let Some(wall) = &self.open {
            wall.previews.say(problem);
        }
    }

    /// Keeps the window among the others, or with None above all of them again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        self.under = other.is_some();
        if let Some(w) = &self.open {
            // SAFETY: a window of our own.
            unsafe { gtk::keep_above(w.window, other) };
        }
    }
}

/// Run from the one test that has GTK, on its thread.
#[cfg(test)]
pub fn check() {
    use crate::i18n::Lang;
    use crate::layout::Board;
    use crate::snapshot::Look;
    use crate::theme::Mode;
    let shown = Shown { lang: Lang::ZhHans, board: Board::Strip, fraction: 0.5, look: Look { mode: Mode::Dark, fahrenheit: false, red_rises: true, font: Default::default() } };
    let events: Rc<RefCell<Vec<Event>>> = Rc::default();
    let heard = events.clone();
    let took = || std::mem::take(&mut *events.borrow_mut());
    let mut g = GalleryWindow::new(move |e| heard.borrow_mut().push(e));
    let screen = Screen::main().unwrap().area;
    g.open(&shown, Frame::new(screen.x + 100.0, screen.y + 40.0, 400.0, 100.0));
    gtk::settle();
    assert!(g.is_open());
    let wall = g.open.clone().unwrap();
    let at = |x: f64, y: f64| Mouse { at: (x, y), root: (x + 500.0, y + 400.0), button: 1, kind: gtk::BUTTON_PRESS };
    let (preview, _) = wall.previews.flow.borrow().previews[0];
    let (kind, size) = wall.previews.widget(0).unwrap();
    // Clicked, a widget is wanted wherever there is room.
    let on = at(preview.x + 20.0, preview.y + 20.0);
    wall.moved(on);
    assert_eq!(wall.previews.hot.get(), Some(Part::Preview(0)));
    wall.down(on);
    wall.up(on);
    assert_eq!(took(), [Event::Add(kind, size)]);
    // Dragged within the gallery it goes nowhere, and out of it to where the mouse is.
    wall.down(on);
    wall.moved(at(preview.x + 40.0, preview.y + 40.0));
    assert_eq!(took(), [Event::Carry(kind, size, None)]);
    let out = at(-300.0, -200.0);
    wall.moved(out);
    wall.up(out);
    let e = took();
    assert!(matches!(e[..], [Event::Carry(_, _, Some((m, _))), Event::Drop] if m == out.root), "{e:?}");
    assert!(wall.load.get().is_none());
    // Another picture has other sizes to choose from.
    g.say(Some("!"));
    g.follow(&Shown { board: Board::Square, ..shown });
    assert!(wall.previews.tiles.borrow().iter().all(|t| t.sizes.iter().all(|s| s[0] <= 4)));
    g.close();
    assert!(!g.is_open());
}
