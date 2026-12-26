//! What tao and tray-icon are on the other systems, for a desktop on Linux: the
//! event loop, menus, and the icon in the bar with its menu. They go by the
//! same names, so that `app` is the same everywhere. Those two take GTK to
//! build and to run at all; here it is loaded where there is a desktop.

use super::floating::Screen;
use super::gtk::{self, Object};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_int;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

pub enum StartCause {
    Init,
    ResumeTimeReached,
}

pub enum Event<T> {
    NewEvents(StartCause),
    UserEvent(T),
    LoopDestroyed,
}

/// What the loop does until the next event.
#[derive(Clone, Copy, PartialEq)]
pub enum ControlFlow {
    Wait,
    WaitUntil(Instant),
    Exit,
}

/// Events of which only the newest counts, such as pictures.
pub trait Newest {
    /// Whether this one makes the `older` one needless.
    fn replaces(&self, older: &Self) -> bool;
}

/// Events on their way to the main thread.
struct Queue<T> {
    waiting: Mutex<VecDeque<T>>,
    /// The main thread is asked to see to them already.
    asked: AtomicBool,
}

impl<T> Queue<T> {
    fn next(&self) -> Option<T> {
        self.waiting.lock().ok()?.pop_front()
    }

    fn len(&self) -> usize {
        self.waiting.lock().map_or(0, |q| q.len())
    }
}

/// Sees to the events waiting. Set once the loop runs.
type Pump = Rc<dyn Fn()>;

thread_local! {
    static PUMP: RefCell<Option<Pump>> = const { RefCell::new(None) };
}

fn ask(asked: &AtomicBool) {
    if !asked.swap(true, Ordering::AcqRel) {
        gtk::later(|| {
            let pump = PUMP.with_borrow(Clone::clone);
            if let Some(pump) = pump {
                pump();
            }
        });
    }
}

pub struct Proxy<T>(Arc<Queue<T>>);

impl<T: Newest> Proxy<T> {
    pub fn send_event(&self, event: T) -> Result<(), T> {
        let Ok(mut waiting) = self.0.waiting.lock() else { return Err(event) };
        // While a dialog is open nothing is seen to: pictures would pile up.
        waiting.retain(|older| !event.replaces(older));
        waiting.push_back(event);
        drop(waiting);
        ask(&self.0.asked);
        Ok(())
    }
}

pub struct EventLoopBuilder<T>(std::marker::PhantomData<T>);

impl<T> EventLoopBuilder<T> {
    pub fn with_user_event() -> Self {
        Self(std::marker::PhantomData)
    }

    pub fn build(&mut self) -> EventLoop<T> {
        EventLoop(Arc::new(Queue { waiting: Mutex::default(), asked: AtomicBool::new(false) }))
    }
}

pub struct EventLoop<T>(Arc<Queue<T>>);

type Handler<T> = Box<dyn FnMut(Event<T>, &(), &mut ControlFlow)>;

struct Running<T> {
    queue: Arc<Queue<T>>,
    /// Borrowed while it is at work, also in the loop of a dialog it opened.
    handler: RefCell<Handler<T>>,
    /// The timer for `WaitUntil`, 0 for none.
    timer: Cell<u32>,
}

impl<T: 'static> Running<T> {
    fn tell(self: &Rc<Self>, event: Event<T>) {
        let mut flow = ControlFlow::Wait;
        if let Ok(mut handler) = self.handler.try_borrow_mut() {
            handler(event, &(), &mut flow);
        }
        let timer = match flow {
            ControlFlow::WaitUntil(due) => {
                let own = self.clone();
                let ms = due.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000);
                gtk::after(ms as u32, move || {
                    own.timer.set(0);
                    // After a dialog it is asked for anew.
                    if own.handler.try_borrow_mut().is_ok() {
                        own.tell(Event::NewEvents(StartCause::ResumeTimeReached));
                    }
                })
            }
            _ => 0,
        };
        let old = self.timer.replace(timer);
        // SAFETY: on the main thread; a timer that has not run yet.
        unsafe {
            if old != 0 {
                gtk::g_source_remove(old);
            }
            if flow == ControlFlow::Exit {
                gtk::gtk_main_quit();
            }
        }
    }

    fn pump(self: &Rc<Self>) {
        self.queue.asked.store(false, Ordering::Release);
        // Those that came by now: the windows have to get their turn, too.
        for _ in 0..self.queue.len() {
            // In a dialog's loop: seen to once that is closed.
            if self.handler.try_borrow_mut().is_err() {
                return;
            }
            let Some(event) = self.queue.next() else { break };
            self.tell(Event::UserEvent(event));
        }
        if self.queue.len() > 0 {
            ask(&self.queue.asked);
        }
    }
}

impl<T: 'static> EventLoop<T> {
    pub fn create_proxy(&self) -> Proxy<T> {
        Proxy(self.0.clone())
    }

    pub fn run(self, handler: impl FnMut(Event<T>, &(), &mut ControlFlow) + 'static) -> ! {
        let running = Rc::new(Running { queue: self.0, handler: RefCell::new(Box::new(handler)), timer: Cell::new(0) });
        running.tell(Event::NewEvents(StartCause::Init));
        let own = running.clone();
        PUMP.set(Some(Rc::new(move || own.pump())));
        // Those sent before it was set.
        running.pump();
        // SAFETY: GTK is started, on this thread.
        unsafe { gtk::gtk_main() };
        running.tell(Event::LoopDestroyed);
        std::process::exit(0)
    }
}

/// Stops the engine from any thread, once: the panel gets the rest of the picture on its way.
type Stopper = Box<dyn FnOnce() + Send>;
static STOPPER: Mutex<Option<Stopper>> = Mutex::new(None);

/// Has `stop` called where the program ends without its event loop: when the
/// desktop goes, as on logging out, which GTK does not live through.
pub fn when_ended(stop: impl FnOnce() + Send + 'static) {
    extern "C" fn gone(_: Object) -> c_int {
        eprintln!("FleetStrip: the desktop is gone");
        // The service starts again after this, without one.
        end(1)
    }
    if let Ok(mut s) = STOPPER.lock() {
        *s = Some(Box::new(stop));
    }
    // SAFETY: GTK is started, and has set its own handler, which only ends the program.
    unsafe { gtk::XSetIOErrorHandler(gone) };
}

/// Ends the program at once, but for the picture on its way to the panel.
pub fn end(code: i32) -> ! {
    let stop = STOPPER.lock().ok().and_then(|mut s| s.take());
    if let Some(stop) = stop {
        stop();
    }
    // SAFETY: nothing is left to be done: what `exit` would run may use the desktop that is gone.
    unsafe { libc::_exit(code) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuId(u32);

/// As tray-icon's compares.
impl PartialEq<&MenuId> for MenuId {
    fn eq(&self, other: &&MenuId) -> bool {
        self == *other
    }
}

pub struct MenuEvent {
    pub id: MenuId,
}

type OnChoice = Arc<dyn Fn(MenuEvent) + Send + Sync>;
static ON_CHOICE: OnceLock<OnChoice> = OnceLock::new();

impl MenuEvent {
    /// `f` hears what is chosen, in whichever menu.
    pub fn set_event_handler(f: Option<OnChoice>) {
        if let Some(f) = f {
            let _ = ON_CHOICE.set(f);
        }
    }
}

/// Keys for a menu's items, which menus here take none of.
pub mod accelerator {
    #[derive(Clone, Copy)]
    pub struct Modifiers;

    impl Modifiers {
        pub const CONTROL: Self = Self;
        pub const ALT: Self = Self;
        pub const META: Self = Self;
    }

    impl std::ops::BitOr for Modifiers {
        type Output = Self;
        fn bitor(self, _: Self) -> Self {
            self
        }
    }

    pub enum Code {
        ArrowLeft,
        ArrowRight,
        Comma,
        KeyQ,
    }

    pub struct Accelerator;

    impl Accelerator {
        pub fn new(_: Modifiers, _: Code) -> Self {
            Self
        }
    }
}

use accelerator::Accelerator;

#[derive(Clone, Copy, PartialEq)]
enum What {
    Item,
    Check,
    Separator,
    /// A menu, or an item that opens one.
    Menu,
}

/// An item or a menu as `app` has it. The bar's menu is made of it once and
/// follows its changes; one opened in a window is made anew each time.
struct Node {
    id: MenuId,
    what: What,
    text: RefCell<String>,
    enabled: Cell<bool>,
    checked: Cell<bool>,
    children: RefCell<Vec<Rc<Node>>>,
    /// In the bar's menu: the item, and the menu it opens. Null elsewhere.
    live: Cell<(Object, Object)>,
}

thread_local! {
    /// An item is being checked by the program, not chosen by the user.
    static QUIET: Cell<bool> = const { Cell::new(false) };
    /// The menu opened last in a window.
    static OPEN: Cell<Object> = const { Cell::new(null_mut()) };
}

impl Node {
    fn new(what: What, text: &str, enabled: bool, checked: bool) -> Rc<Self> {
        static LAST: AtomicU32 = AtomicU32::new(0);
        Rc::new(Self {
            id: MenuId(LAST.fetch_add(1, Ordering::Relaxed) + 1),
            what,
            text: RefCell::new(text.into()),
            enabled: Cell::new(enabled),
            checked: Cell::new(checked),
            children: RefCell::default(),
            live: Cell::new((null_mut(), null_mut())),
        })
    }

    /// The menu with this node's children in it; `live` if it is to follow their changes.
    fn menu(&self, live: bool) -> Object {
        // SAFETY: GTK is started, on this thread, as for all menus.
        let menu = unsafe { gtk::gtk_menu_new() };
        for (i, child) in self.children.borrow().iter().enumerate() {
            child.put(menu, i, live);
        }
        menu
    }

    /// Makes the item and puts it into `menu` at this place.
    fn put(self: &Rc<Self>, menu: Object, at: usize, live: bool) {
        let label = gtk::text(&self.text.borrow());
        let mut opens = null_mut();
        // SAFETY: as above, with a menu that is there.
        unsafe {
            let item = match self.what {
                What::Item => gtk::gtk_menu_item_new_with_label(label.as_ptr()),
                What::Check => {
                    let item = gtk::gtk_check_menu_item_new_with_label(label.as_ptr());
                    gtk::gtk_check_menu_item_set_active(item, self.checked.get() as c_int);
                    item
                }
                What::Separator => gtk::gtk_separator_menu_item_new(),
                What::Menu => {
                    let item = gtk::gtk_menu_item_new_with_label(label.as_ptr());
                    opens = self.menu(live);
                    gtk::gtk_menu_item_set_submenu(item, opens);
                    item
                }
            };
            gtk::gtk_widget_set_sensitive(item, (self.enabled.get() && self.what != What::Separator) as c_int);
            if matches!(self.what, What::Item | What::Check) {
                let own = Rc::downgrade(self);
                gtk::on(item, c"activate", move || {
                    let Some(node) = own.upgrade().filter(|_| !QUIET.get()) else { return };
                    if node.what == What::Check {
                        node.checked.set(!node.checked.get());
                    }
                    if let Some(tell) = ON_CHOICE.get() {
                        tell(MenuEvent { id: node.id });
                    }
                });
            }
            gtk::gtk_menu_shell_insert(menu, item, at as c_int);
            gtk::gtk_widget_show_all(item);
            if live {
                self.live.set((item, opens));
            }
        }
    }

    fn set_text(&self, text: &str) {
        if self.text.replace(text.into()) != text && !self.live.get().0.is_null() {
            // SAFETY: an item of the bar's menu, which stays until it is taken out.
            unsafe { gtk::gtk_menu_item_set_label(self.live.get().0, gtk::text(text).as_ptr()) };
        }
    }

    fn set_enabled(&self, on: bool) {
        if self.enabled.replace(on) != on && !self.live.get().0.is_null() {
            // SAFETY: as above.
            unsafe { gtk::gtk_widget_set_sensitive(self.live.get().0, on as c_int) };
        }
    }

    fn set_checked(&self, on: bool) {
        self.checked.set(on);
        let item = self.live.get().0;
        if !item.is_null() {
            QUIET.set(true);
            // SAFETY: as above.
            unsafe {
                if gtk::gtk_check_menu_item_get_active(item) != on as c_int {
                    gtk::gtk_check_menu_item_set_active(item, on as c_int);
                }
            }
            QUIET.set(false);
        }
    }

    fn insert(&self, child: &Rc<Self>, at: usize) {
        let mut children = self.children.borrow_mut();
        let at = at.min(children.len());
        children.insert(at, child.clone());
        if !self.live.get().1.is_null() {
            child.put(self.live.get().1, at, true);
        }
    }

    fn take(&self, at: usize) -> Option<Rc<Self>> {
        let mut children = self.children.borrow_mut();
        let child = (at < children.len()).then(|| children.remove(at))?;
        let (item, _) = child.live.get();
        if !item.is_null() {
            child.forget();
            // SAFETY: as above, not used after this; what it opens goes with it.
            unsafe { gtk::gtk_widget_destroy(item) };
        }
        Some(child)
    }

    fn forget(&self) {
        self.live.set((null_mut(), null_mut()));
        self.children.borrow().iter().for_each(|c| c.forget());
    }
}

/// Anything that goes into a menu.
#[allow(private_interfaces)]
pub trait IsMenuItem {
    fn node(&self) -> &Rc<Node>;
}

macro_rules! items {
    ($($name:ident),*) => {$(
        #[derive(Clone)]
        pub struct $name(Rc<Node>);

        #[allow(private_interfaces)]
        impl IsMenuItem for $name {
            fn node(&self) -> &Rc<Node> {
                &self.0
            }
        }
    )*};
}
items!(MenuItem, CheckMenuItem, PredefinedMenuItem, Submenu);

impl MenuItem {
    pub fn new(text: impl AsRef<str>, enabled: bool, _: Option<Accelerator>) -> Self {
        Self(Node::new(What::Item, text.as_ref(), enabled, false))
    }

    pub fn id(&self) -> &MenuId {
        &self.0.id
    }

    pub fn set_text(&self, text: impl AsRef<str>) {
        self.0.set_text(text.as_ref());
    }

    pub fn set_enabled(&self, on: bool) {
        self.0.set_enabled(on);
    }
}

impl CheckMenuItem {
    pub fn new(text: impl AsRef<str>, enabled: bool, checked: bool, _: Option<Accelerator>) -> Self {
        Self(Node::new(What::Check, text.as_ref(), enabled, checked))
    }

    pub fn id(&self) -> &MenuId {
        &self.0.id
    }

    pub fn set_text(&self, text: impl AsRef<str>) {
        self.0.set_text(text.as_ref());
    }

    pub fn set_checked(&self, on: bool) {
        self.0.set_checked(on);
    }
}

impl PredefinedMenuItem {
    pub fn separator() -> Self {
        Self(Node::new(What::Separator, "", false, false))
    }
}

impl Submenu {
    pub fn new(text: impl AsRef<str>, enabled: bool) -> Self {
        Self(Node::new(What::Menu, text.as_ref(), enabled, false))
    }

    pub fn set_text(&self, text: impl AsRef<str>) {
        self.0.set_text(text.as_ref());
    }
}

#[derive(Clone)]
pub struct Menu(Rc<Node>);

macro_rules! holds {
    ($($name:ident),*) => {$(
        impl $name {
            pub fn append(&self, item: &dyn IsMenuItem) -> Result<(), ()> {
                self.0.insert(item.node(), usize::MAX);
                Ok(())
            }

            pub fn append_items(&self, items: &[&dyn IsMenuItem]) -> Result<(), ()> {
                items.iter().try_for_each(|i| self.append(*i))
            }
        }
    )*};
}
holds!(Menu, Submenu);

impl Submenu {
    pub fn remove_at(&self, at: usize) -> Option<()> {
        self.0.take(at).map(|_| ())
    }
}

impl Menu {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Node::new(What::Menu, "", true, false))
    }

    pub fn insert(&self, item: &dyn IsMenuItem, at: usize) -> Result<(), ()> {
        self.0.insert(item.node(), at);
        Ok(())
    }

    pub fn remove(&self, item: &dyn IsMenuItem) -> Result<(), ()> {
        let at = self.0.children.borrow().iter().position(|c| Rc::ptr_eq(c, item.node())).ok_or(())?;
        self.0.take(at).map(|_| ()).ok_or(())
    }

    /// Opens the menu under the mouse.
    pub fn pop_up(&self) {
        open(self.0.menu(false));
    }
}

/// Opens a menu just made under the mouse.
fn open(menu: Object) {
    // SAFETY: menus of our own. The one before is closed by now, and what was chosen in it is told.
    unsafe {
        gtk::g_object_ref_sink(menu);
        let old = OPEN.replace(menu);
        if !old.is_null() {
            gtk::gtk_widget_destroy(old);
            gtk::g_object_unref(old);
        }
        if gtk::on_wayland() {
            hold_keyboard(menu);
        }
        gtk::pop_up(menu);
    }
}

/// Has the keyboard for as long as `menu` is open, and closes that once
/// something else has it: on Wayland, X hears nothing of a click on another
/// program's window or on the desktop, nor of keys that go there. It is a
/// window nobody sees, over all the menu could open on, to be clicked instead;
/// as it goes, the desktop gives the keyboard back to the window that had it.
unsafe fn hold_keyboard(menu: Object) {
    // SAFETY: GTK is started, on this thread, and a menu just made. The window goes when that closes.
    unsafe {
        let holder = gtk::gtk_window_new(gtk::TOPLEVEL);
        gtk::gtk_window_set_type_hint(holder, gtk::HINT_UTILITY);
        gtk::gtk_window_set_decorated(holder, 0);
        gtk::gtk_window_set_skip_taskbar_hint(holder, 1);
        gtk::gtk_window_set_keep_above(holder, 1);
        gtk::make_clear(holder);
        // Nothing is drawn: the window is clear.
        gtk::on_event(holder, c"draw", |cr| {
            gtk::clear(cr);
            true
        });
        if let Some(s) = Screen::at(gtk::mouse()).or_else(Screen::main) {
            // Not the bar as well: a window as large as the screen counts as one shown full screen, which hides that.
            gtk::gtk_window_move(holder, s.area.x as c_int, s.area.y as c_int);
            gtk::gtk_window_set_default_size(holder, s.area.w as c_int, s.area.h as c_int);
        }
        let had = Rc::new(Cell::new(false));
        gtk::on_event(holder, c"notify::is-active", move |_| {
            let has = gtk::gtk_window_is_active(holder) != 0;
            if had.replace(has) && !has {
                gtk::gtk_menu_popdown(menu);
            }
            false
        });
        let gone = Cell::new(false);
        gtk::on(menu, c"deactivate", move || {
            if !gone.replace(true) {
                // Not before what is chosen is told.
                gtk::after(50, move || gtk::gtk_widget_destroy(holder));
            }
        });
        gtk::bring_forward(holder);
    }
}

/// Opens a menu to choose one of `items` in, each with whether it is the one
/// now; `on_choice` hears its place, not the menus' handler.
pub fn choose(items: &[(String, bool)], on_choice: impl Fn(usize) + 'static) {
    let on_choice = Rc::new(on_choice);
    // SAFETY: GTK is started, on this thread.
    unsafe {
        let menu = gtk::gtk_menu_new();
        for (i, (label, now)) in items.iter().enumerate() {
            let item = gtk::gtk_check_menu_item_new_with_label(gtk::text(label).as_ptr());
            gtk::gtk_check_menu_item_set_active(item, *now as c_int);
            let on_choice = on_choice.clone();
            gtk::on(item, c"activate", move || on_choice(i));
            gtk::gtk_menu_shell_insert(menu, item, i as c_int);
            gtk::gtk_widget_show_all(item);
        }
        open(menu);
    }
}

pub struct Icon {
    rgba: Vec<u8>,
    size: (u32, u32),
}

impl Icon {
    pub fn from_rgba(rgba: Vec<u8>, w: u32, h: u32) -> Result<Self, String> {
        if rgba.len() == (w * h * 4) as usize { Ok(Self { rgba, size: (w, h) }) } else { Err("not a picture of that size".into()) }
    }

    /// The icon as a file, which is how the bar takes one. Another icon has another name, or the bar would keep the old.
    fn file(&self) -> Option<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.rgba.hash(&mut h);
        let path = super::session::folder()?.join(format!("fleetstrip-{:08x}.png", h.finish() as u32));
        let mut png = png::Encoder::new(std::fs::File::create(&path).ok()?, self.size.0, self.size.1);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header().ok()?.write_image_data(&self.rgba).ok()?;
        Some(path)
    }
}

/// The icon in the bar. Which bars show it, and how it is opened, is the desktop's.
pub struct TrayIcon(Object);

impl TrayIcon {
    pub fn set_icon(&self, icon: Option<Icon>) -> Result<(), String> {
        let path = icon.and_then(|i| i.file()).ok_or("no icon")?;
        // SAFETY: an indicator of our own; the texts are copied.
        unsafe { (gtk::indicator()?.set_icon)(self.0, gtk::text(&path.display().to_string()).as_ptr(), c"FleetStrip".as_ptr()) };
        Ok(())
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if let Ok(calls) = gtk::indicator() {
            // SAFETY: as above, not used after this. PASSIVE takes it off the bar at once.
            unsafe {
                (calls.set_status)(self.0, 0);
                gtk::g_object_unref(self.0);
            }
        }
    }
}

#[derive(Default)]
pub struct TrayIconBuilder {
    menu: Option<Menu>,
    icon: Option<Icon>,
}

impl TrayIconBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(clippy::boxed_local)]
    pub fn with_menu(self, menu: Box<Menu>) -> Self {
        Self { menu: Some(*menu), ..self }
    }

    /// The icon's name is all there is to say.
    pub fn with_tooltip(self, _: &str) -> Self {
        self
    }

    pub fn with_icon(self, icon: Icon) -> Self {
        Self { icon: Some(icon), ..self }
    }

    pub fn build(self) -> Result<TrayIcon, String> {
        let calls = gtk::indicator().inspect_err(|e| eprintln!("FleetStrip: no icon in the bar: {e}"))?;
        // SAFETY: GTK is started; the texts are copied, and the menu stays with the indicator.
        let tray = unsafe {
            // APPLICATION_STATUS.
            let tray = TrayIcon((calls.new)(c"fleetstrip".as_ptr(), c"fleetstrip".as_ptr(), 0));
            (calls.set_title)(tray.0, c"FleetStrip".as_ptr());
            if let Some(menu) = self.menu {
                let live = menu.0.menu(true);
                menu.0.live.set((null_mut(), live));
                (calls.set_menu)(tray.0, live);
            }
            tray
        };
        tray.set_icon(self.icon)?;
        // SAFETY: as above. ACTIVE.
        unsafe { (calls.set_status)(tray.0, 1) };
        Ok(tray)
    }
}

/// Run from the one test that has GTK, on its thread.
#[cfg(test)]
pub fn check() {
    let chosen: Arc<Mutex<Vec<MenuId>>> = Arc::default();
    let hear = chosen.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| hear.lock().unwrap().push(e.id))));
    let (menu, sub) = (Menu::new(), Submenu::new("Desktop", true));
    let (one, two) = (CheckMenuItem::new("One", true, true, None), CheckMenuItem::new("Two", true, false, None));
    let last = MenuItem::new("Quit", true, None);
    sub.append_items(&[&one, &two]).unwrap();
    menu.append_items(&[&sub, &PredefinedMenuItem::separator(), &last]).unwrap();
    let live = menu.0.menu(true);
    menu.0.live.set((null_mut(), live));
    // SAFETY: items of the menu above, which are there.
    let click = |item: &dyn IsMenuItem| unsafe { gtk::gtk_menu_item_activate(item.node().live.get().0) };
    let is_on = |item: &CheckMenuItem| unsafe { gtk::gtk_check_menu_item_get_active(item.0.live.get().0) } != 0;
    click(&two);
    assert_eq!(*chosen.lock().unwrap(), [*two.id()]);
    // Checked by the program, it is not chosen.
    one.set_checked(false);
    assert!(is_on(&two) && !is_on(&one));
    assert_eq!(chosen.lock().unwrap().len(), 1);
    // What comes later is in the menu that is there, and what goes is not.
    let late = MenuItem::new("Late", true, None);
    menu.insert(&late, 1).unwrap();
    last.set_text("Leave");
    click(&late);
    click(&last);
    assert_eq!(chosen.lock().unwrap()[1..], [*late.id(), *last.id()]);
    menu.remove(&late).unwrap();
    assert!(late.0.live.get().0.is_null() && menu.remove(&late).is_err());
    assert!(sub.remove_at(0).is_some() && sub.remove_at(0).is_some() && sub.remove_at(0).is_none());
    // SAFETY: the menu above, not used after this.
    unsafe { gtk::gtk_widget_destroy(live) };
}
