//! GTK 3 and what comes with it, for the menu and the windows. Loaded only
//! where there is a desktop to show them on, so that neither building
//! FleetStrip nor running it on a machine without one takes GTK.
//!
//! All of it is for the main thread, but for `later`.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Any object of GTK's, or a structure of which only it knows the inside.
pub type Object = *mut c_void;
type Data = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rectangle {
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
}

/// GList, as far as it is read here.
#[repr(C)]
pub struct List {
    pub data: Object,
    pub next: *mut List,
}

/// Loads the functions named, as the headers of each library declare them, and
/// makes them callable by their own names.
macro_rules! libraries {
    ($($file:literal { $(fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)* })*) => {
        #[allow(non_snake_case)]
        struct Functions { $($($name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*)* }

        impl Functions {
            #[allow(non_snake_case)]
            fn load() -> Result<Self, String> {
                $($(let $name;)*)*
                $({
                    let lib = open($file)?;
                    $($name = find(lib, $file, concat!(stringify!($name), "\0"))?;)*
                })*
                Ok(Self { $($($name,)*)* })
            }
        }

        $($(
            /// # Safety
            ///
            /// As the library's own documentation has it, on the main thread.
            #[allow(clippy::too_many_arguments, non_snake_case)]
            pub unsafe fn $name($($arg: $ty),*) $(-> $ret)? {
                // SAFETY: the caller's.
                unsafe { (functions().$name)($($arg),*) }
            }
        )*)*
    };
}

libraries! {
    "libglib-2.0.so.0" {
        fn g_idle_add_full(priority: c_int, f: extern "C" fn(Data) -> c_int, data: Data, free: Option<extern "C" fn(Data)>) -> c_uint;
        fn g_timeout_add_full(priority: c_int, ms: c_uint, f: extern "C" fn(Data) -> c_int, data: Data, free: Option<extern "C" fn(Data)>) -> c_uint;
        fn g_source_remove(id: c_uint) -> c_int;
        fn g_free(p: Data);
        fn g_list_free(l: *mut List);
        fn g_set_prgname(name: *const c_char);
        fn g_main_context_iteration(context: Object, wait: c_int) -> c_int;
    }
    "libgobject-2.0.so.0" {
        fn g_signal_connect_data(object: Object, signal: *const c_char, f: *const c_void, data: Data, free: Option<extern "C" fn(Data, Object)>, flags: c_int) -> c_ulong;
        fn g_object_ref_sink(object: Object) -> Object;
        fn g_object_unref(object: Object);
    }
    "libcairo.so.2" {
        fn cairo_image_surface_create_for_data(data: *const u8, format: c_int, w: c_int, h: c_int, stride: c_int) -> Object;
        fn cairo_surface_set_device_scale(surface: Object, x: c_double, y: c_double);
        fn cairo_surface_destroy(surface: Object);
        fn cairo_set_source_surface(cr: Object, surface: Object, x: c_double, y: c_double);
        fn cairo_set_source_rgba(cr: Object, r: c_double, g: c_double, b: c_double, a: c_double);
        fn cairo_set_operator(cr: Object, operator: c_int);
        fn cairo_paint_with_alpha(cr: Object, alpha: c_double);
        fn cairo_region_create() -> Object;
        fn cairo_region_union_rectangle(region: Object, r: *const Rectangle) -> c_int;
        fn cairo_region_destroy(region: Object);
    }
    "libgdk_pixbuf-2.0.so.0" {
        fn gdk_pixbuf_new_from_data(data: *const u8, colours: c_int, alpha: c_int, bits: c_int, w: c_int, h: c_int, stride: c_int, free: Option<extern "C" fn(Data, Data)>, with: Data) -> Object;
    }
    "libgdk-3.so.0" {
        fn gdk_set_allowed_backends(names: *const c_char);
        fn gdk_set_program_class(name: *const c_char);
        fn gdk_display_get_default() -> Object;
        fn gdk_display_get_n_monitors(display: Object) -> c_int;
        fn gdk_display_get_monitor(display: Object, i: c_int) -> Object;
        fn gdk_display_get_primary_monitor(display: Object) -> Object;
        fn gdk_display_get_default_seat(display: Object) -> Object;
        fn gdk_seat_get_pointer(seat: Object) -> Object;
        fn gdk_device_get_position(device: Object, screen: *mut Object, x: *mut c_int, y: *mut c_int);
        fn gdk_monitor_get_geometry(monitor: Object, r: *mut Rectangle);
        fn gdk_monitor_get_workarea(monitor: Object, r: *mut Rectangle);
        fn gdk_monitor_get_scale_factor(monitor: Object) -> c_int;
        fn gdk_screen_get_default() -> Object;
        fn gdk_screen_get_rgba_visual(screen: Object) -> Object;
        fn gdk_screen_is_composited(screen: Object) -> c_int;
        fn gdk_screen_get_active_window(screen: Object) -> Object;
        fn gdk_screen_get_window_stack(screen: Object) -> *mut List;
        fn gdk_atom_intern(name: *const c_char, only_if_there: c_int) -> Object;
        fn gdk_property_get(window: Object, property: Object, kind: Object, offset: c_ulong, length: c_ulong, delete: c_int, actual: *mut Object, format: *mut c_int, long: *mut c_int, data: *mut *mut u8) -> c_int;
        fn gdk_window_focus(window: Object, time: u32);
        fn gdk_window_set_group(window: Object, leader: Object);
        fn gdk_window_get_frame_extents(window: Object, r: *mut Rectangle);
        fn gdk_window_set_shadow_width(window: Object, left: c_int, right: c_int, top: c_int, bottom: c_int);
        fn gdk_event_get_event_type(event: Object) -> c_int;
        fn gdk_event_get_coords(event: Object, x: *mut c_double, y: *mut c_double) -> c_int;
        fn gdk_event_get_root_coords(event: Object, x: *mut c_double, y: *mut c_double) -> c_int;
        fn gdk_event_get_button(event: Object, button: *mut c_uint) -> c_int;
        fn gdk_event_get_scroll_deltas(event: Object, x: *mut c_double, y: *mut c_double) -> c_int;
        fn gdk_event_get_scroll_direction(event: Object, way: *mut c_int) -> c_int;
        fn gdk_event_get_keyval(event: Object, key: *mut c_uint) -> c_int;
        fn gdk_event_copy(event: Object) -> Object;
        fn gdk_event_free(event: Object);
        fn gdk_x11_get_server_time(window: Object) -> u32;
        fn gdk_x11_window_set_user_time(window: Object, time: u32);
    }
    "libgtk-3.so.0" {
        fn gtk_init_check(count: *mut c_int, args: *mut c_void) -> c_int;
        fn gtk_main();
        fn gtk_main_quit();
        fn gtk_window_new(kind: c_int) -> Object;
        fn gtk_window_set_title(window: Object, title: *const c_char);
        fn gtk_window_set_decorated(window: Object, on: c_int);
        fn gtk_window_set_type_hint(window: Object, hint: c_int);
        fn gtk_window_set_keep_above(window: Object, on: c_int);
        fn gtk_window_set_skip_taskbar_hint(window: Object, on: c_int);
        fn gtk_window_set_skip_pager_hint(window: Object, on: c_int);
        fn gtk_window_set_accept_focus(window: Object, on: c_int);
        fn gtk_window_set_focus_on_map(window: Object, on: c_int);
        fn gtk_window_set_resizable(window: Object, on: c_int);
        fn gtk_window_set_default_size(window: Object, w: c_int, h: c_int);
        fn gtk_window_get_size(window: Object, w: *mut c_int, h: *mut c_int);
        fn gtk_window_get_position(window: Object, x: *mut c_int, y: *mut c_int);
        fn gtk_window_set_default_icon(pixbuf: Object);
        fn gtk_window_set_position(window: Object, how: c_int);
        fn gtk_window_stick(window: Object);
        fn gtk_window_move(window: Object, x: c_int, y: c_int);
        fn gtk_window_resize(window: Object, w: c_int, h: c_int);
        fn gtk_window_is_active(window: Object) -> c_int;
        fn gtk_window_present_with_time(window: Object, time: u32);
        fn gtk_widget_show_all(widget: Object);
        fn gtk_widget_show(widget: Object);
        fn gtk_widget_hide(widget: Object);
        fn gtk_widget_get_visible(widget: Object) -> c_int;
        fn gtk_widget_activate(widget: Object) -> c_int;
        fn gtk_widget_destroy(widget: Object);
        fn gtk_widget_realize(widget: Object);
        fn gtk_widget_get_window(widget: Object) -> Object;
        fn gtk_widget_queue_draw(widget: Object);
        fn gtk_widget_set_app_paintable(widget: Object, on: c_int);
        fn gtk_widget_set_visual(widget: Object, visual: Object);
        fn gtk_widget_add_events(widget: Object, events: c_int);
        fn gtk_widget_set_size_request(widget: Object, w: c_int, h: c_int);
        fn gtk_widget_get_allocated_width(widget: Object) -> c_int;
        fn gtk_widget_get_allocated_height(widget: Object) -> c_int;
        fn gtk_widget_get_scale_factor(widget: Object) -> c_int;
        fn gtk_widget_input_shape_combine_region(widget: Object, region: Object);
        fn gtk_widget_shape_combine_region(widget: Object, region: Object);
        fn gtk_widget_set_tooltip_text(widget: Object, text: *const c_char);
        fn gtk_widget_set_sensitive(widget: Object, on: c_int);
        fn gtk_widget_set_halign(widget: Object, align: c_int);
        fn gtk_widget_set_valign(widget: Object, align: c_int);
        fn gtk_widget_set_hexpand(widget: Object, on: c_int);
        fn gtk_widget_has_focus(widget: Object) -> c_int;
        fn gtk_container_add(container: Object, child: Object);
        fn gtk_container_set_border_width(container: Object, width: c_uint);
        fn gtk_drawing_area_new() -> Object;
        fn gtk_menu_new() -> Object;
        fn gtk_menu_item_new_with_label(label: *const c_char) -> Object;
        fn gtk_check_menu_item_new_with_label(label: *const c_char) -> Object;
        fn gtk_separator_menu_item_new() -> Object;
        fn gtk_menu_item_activate(item: Object);
        fn gtk_menu_item_set_label(item: Object, label: *const c_char);
        fn gtk_menu_item_set_submenu(item: Object, menu: Object);
        fn gtk_check_menu_item_set_active(item: Object, on: c_int);
        fn gtk_check_menu_item_get_active(item: Object) -> c_int;
        fn gtk_menu_shell_insert(menu: Object, item: Object, position: c_int);
        fn gtk_menu_popup_at_pointer(menu: Object, event: Object);
        fn gtk_menu_popdown(menu: Object);
        fn gtk_dialog_new() -> Object;
        fn gtk_dialog_add_button(dialog: Object, label: *const c_char, response: c_int) -> Object;
        fn gtk_dialog_get_content_area(dialog: Object) -> Object;
        fn gtk_dialog_set_default_response(dialog: Object, response: c_int);
        fn gtk_dialog_run(dialog: Object) -> c_int;
        fn gtk_dialog_response(dialog: Object, response: c_int);
        fn gtk_entry_new() -> Object;
        fn gtk_entry_set_text(entry: Object, text: *const c_char);
        fn gtk_entry_get_text(entry: Object) -> *const c_char;
        fn gtk_entry_set_activates_default(entry: Object, on: c_int);
        fn gtk_entry_set_has_frame(entry: Object, on: c_int);
        fn gtk_label_new(text: *const c_char) -> Object;
        fn gtk_label_get_text(label: Object) -> *const c_char;
        fn gtk_label_set_text(label: Object, text: *const c_char);
        fn gtk_label_set_line_wrap(label: Object, on: c_int);
        fn gtk_label_set_max_width_chars(label: Object, n: c_int);
        fn gtk_label_set_xalign(label: Object, x: f32);
        fn gtk_label_set_selectable(label: Object, on: c_int);
        fn gtk_label_set_attributes(label: Object, attributes: Object);
        fn gtk_file_chooser_widget_new(action: c_int) -> Object;
        fn gtk_file_chooser_set_filename(chooser: Object, name: *const c_char) -> c_int;
        fn gtk_file_chooser_get_filename(chooser: Object) -> *mut c_char;
        fn gtk_file_chooser_get_current_folder(chooser: Object) -> *mut c_char;
        fn gtk_notebook_new() -> Object;
        fn gtk_notebook_append_page(notebook: Object, page: Object, label: Object) -> c_int;
        fn gtk_notebook_get_current_page(notebook: Object) -> c_int;
        fn gtk_notebook_set_current_page(notebook: Object, page: c_int);
        fn gtk_grid_new() -> Object;
        fn gtk_grid_attach(grid: Object, child: Object, x: c_int, y: c_int, w: c_int, h: c_int);
        fn gtk_grid_set_row_spacing(grid: Object, n: c_uint);
        fn gtk_grid_set_column_spacing(grid: Object, n: c_uint);
        fn gtk_box_new(way: c_int, spacing: c_int) -> Object;
        fn gtk_box_pack_start(b: Object, child: Object, expand: c_int, fill: c_int, padding: c_uint);
        fn gtk_combo_box_text_new() -> Object;
        fn gtk_combo_box_text_append_text(combo: Object, text: *const c_char);
        fn gtk_combo_box_text_remove_all(combo: Object);
        fn gtk_combo_box_get_active(combo: Object) -> c_int;
        fn gtk_combo_box_set_active(combo: Object, i: c_int);
        fn gtk_check_button_new() -> Object;
        fn gtk_check_button_new_with_label(label: *const c_char) -> Object;
        fn gtk_toggle_button_get_active(button: Object) -> c_int;
        fn gtk_toggle_button_set_active(button: Object, on: c_int);
        fn gtk_button_new_with_label(label: *const c_char) -> Object;
        fn gtk_button_new_from_icon_name(name: *const c_char, size: c_int) -> Object;
        fn gtk_scale_new_with_range(way: c_int, min: c_double, max: c_double, step: c_double) -> Object;
        fn gtk_scale_set_draw_value(scale: Object, on: c_int);
        fn gtk_range_get_value(range: Object) -> c_double;
        fn gtk_range_set_value(range: Object, value: c_double);
        fn gtk_scrolled_window_new(h: Object, v: Object) -> Object;
        fn gtk_scrolled_window_set_policy(window: Object, h: c_int, v: c_int);
        fn gtk_scrolled_window_set_min_content_height(window: Object, h: c_int);
        fn gtk_scrolled_window_set_shadow_type(window: Object, kind: c_int);
    }
    "libpango-1.0.so.0" {
        fn pango_attr_list_new() -> Object;
        fn pango_attr_list_insert(list: Object, attribute: Object);
        fn pango_attr_list_unref(list: Object);
        fn pango_attr_weight_new(weight: c_int) -> Object;
        fn pango_attr_scale_new(scale: c_double) -> Object;
    }
    "libX11.so.6" {
        fn XSetIOErrorHandler(f: extern "C" fn(Object) -> c_int) -> *const c_void;
    }
}

/// Values of GTK's enumerations, as its headers have them.
pub const TOPLEVEL: c_int = 0;
pub const POPUP: c_int = 1;
pub const HINT_UTILITY: c_int = 5;
pub const ALIGN_FILL: c_int = 0;
pub const ALIGN_START: c_int = 1;
pub const ALIGN_END: c_int = 2;
pub const ALIGN_CENTER: c_int = 3;
/// Motion, buttons going down and up, the mouse coming and going, and the wheel, finely or in notches.
pub const MOUSE: c_int = 1 << 2 | 1 << 8 | 1 << 9 | 1 << 12 | 1 << 13 | 1 << 21 | 1 << 23;
pub const BUTTON_PRESS: c_int = 4;

/// Loads a library, which stays loaded.
fn open(file: &str) -> Result<*mut c_void, String> {
    let name = text(file);
    // SAFETY: a valid name; these libraries do nothing when loaded.
    let lib = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if lib.is_null() { Err(format!("{file} is not installed")) } else { Ok(lib) }
}

/// The function called `name`, which ends with a 0, as the type the caller has for it.
fn find<F: Copy>(lib: *mut c_void, file: &str, name: &'static str) -> Result<F, String> {
    let c = CStr::from_bytes_with_nul(name.as_bytes()).expect("a name");
    // SAFETY: a library loaded, and the functions declared as its headers have them.
    unsafe { crate::platform::function(lib, c) }.ok_or_else(|| format!("{file} has no {}", name.trim_end_matches('\0')))
}

static FUNCTIONS: OnceLock<Functions> = OnceLock::new();

fn functions() -> &'static Functions {
    FUNCTIONS.get().expect("GTK is loaded")
}

static STARTED: AtomicBool = AtomicBool::new(false);

pub fn is_started() -> bool {
    STARTED.load(Ordering::Relaxed)
}

/// Has GTK ready for the desktop the environment names. Err says why there is none.
pub fn start() -> Result<(), String> {
    if FUNCTIONS.get().is_none() {
        let _ = FUNCTIONS.set(Functions::load()?);
    }
    // SAFETY: nothing of GTK is used before; the texts are copied or stay.
    unsafe {
        // Only there does a window know where it is, and can be put anywhere: on Wayland by way of Xwayland.
        gdk_set_allowed_backends(c"x11".as_ptr());
        // What desktops know the windows by, as the menu entry's file is called.
        g_set_prgname(c"fleetstrip".as_ptr());
        gdk_set_program_class(c"fleetstrip".as_ptr());
        if gtk_init_check(null_mut(), null_mut()) == 0 {
            return Err("no X server answers".into());
        }
        STARTED.store(true, Ordering::Relaxed);
        if let Some(icon) = crate::icon::app(128) {
            gtk_window_set_default_icon(pixbuf(icon));
        }
    }
    Ok(())
}

/// A picture as GTK takes it. It stays as long as the program.
fn pixbuf(p: tiny_skia::Pixmap) -> Object {
    let (w, h) = (p.width() as c_int, p.height() as c_int);
    let straight: Vec<u8> = p.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect();
    let data: &'static [u8] = Box::leak(straight.into_boxed_slice());
    // SAFETY: four bytes for each pixel, which stay.
    unsafe { gdk_pixbuf_new_from_data(data.as_ptr(), 0, 1, 8, w, h, 4 * w, None, null_mut()) }
}

/// Text as C takes it, up to a 0 there may be in it.
pub fn text(s: &str) -> CString {
    CString::new(s.split('\0').next().unwrap_or("")).expect("no 0 in it")
}

/// Text of GTK's, copied.
///
/// # Safety
///
/// `s` is null or a text that ends with a 0.
pub unsafe fn read(s: *const c_char) -> String {
    // SAFETY: the caller's.
    if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() }
}

/// Text GTK made for the caller, which is freed.
///
/// # Safety
///
/// `s` is null or a text to be freed with `g_free`, not used after this.
pub unsafe fn take(s: *mut c_char) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the caller's.
    unsafe {
        let copy = read(s);
        g_free(s.cast());
        Some(copy)
    }
}

/// Runs `f` on the main thread, in its turn among the events there. From any thread.
pub fn later(f: impl FnOnce() + Send + 'static) {
    extern "C" fn run(data: Data) -> c_int {
        // SAFETY: the box below, which this is given once.
        let f = unsafe { Box::from_raw(data.cast::<Box<dyn FnOnce() + Send>>()) };
        f();
        0
    }
    let f: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
    // SAFETY: this function of GLib's is for every thread.
    unsafe { g_idle_add_full(0, run, Box::into_raw(f).cast(), None) };
}

/// Runs `f` on the main thread once so many milliseconds have gone by. Its number, to call it off with `g_source_remove`.
pub fn after(ms: u32, f: impl FnOnce() + 'static) -> c_uint {
    type Once = Cell<Option<Box<dyn FnOnce()>>>;
    extern "C" fn run(data: Data) -> c_int {
        // SAFETY: the box below, freed by `free`.
        if let Some(f) = unsafe { &*data.cast::<Once>() }.take() {
            f();
        }
        0
    }
    extern "C" fn free(data: Data) {
        // SAFETY: as above, not used after this.
        drop(unsafe { Box::from_raw(data.cast::<Once>()) });
    }
    let f: Box<Once> = Box::new(Cell::new(Some(Box::new(f))));
    // SAFETY: the box stays until GLib frees it.
    unsafe { g_timeout_add_full(0, ms, run, Box::into_raw(f).cast(), Some(free)) }
}

/// Calls `f` when `object` gives `signal`, one with nothing to tell and no answer.
pub fn on(object: Object, signal: &CStr, f: impl Fn() + 'static) {
    type Heard = Box<dyn Fn()>;
    extern "C" fn heard(_: Object, data: Data) {
        // SAFETY: the box below, which lives as long as it is connected.
        let f = unsafe { &*data.cast::<Heard>() };
        f();
    }
    extern "C" fn free(data: Data, _: Object) {
        // SAFETY: as above, not used after this.
        drop(unsafe { Box::from_raw(data.cast::<Heard>()) });
    }
    let f: Box<Heard> = Box::new(Box::new(f));
    // SAFETY: an object that is there; the callback takes what the signal gives.
    unsafe { g_signal_connect_data(object, signal.as_ptr(), heard as *const c_void, Box::into_raw(f).cast(), Some(free), 0) };
}

/// Calls `f` when `widget` gives `signal`, one that comes with an event, or
/// with what to draw on. True if nothing more is to be done about it.
pub fn on_event(widget: Object, signal: &CStr, f: impl Fn(Object) -> bool + 'static) {
    type Heard = Box<dyn Fn(Object) -> bool>;
    extern "C" fn heard(_: Object, event: Object, data: Data) -> c_int {
        // SAFETY: the box below, which lives as long as it is connected.
        let f = unsafe { &*data.cast::<Heard>() };
        f(event) as c_int
    }
    extern "C" fn free(data: Data, _: Object) {
        // SAFETY: as above, not used after this.
        drop(unsafe { Box::from_raw(data.cast::<Heard>()) });
    }
    let f: Box<Heard> = Box::new(Box::new(f));
    // SAFETY: as for `on`.
    unsafe { g_signal_connect_data(widget, signal.as_ptr(), heard as *const c_void, Box::into_raw(f).cast(), Some(free), 0) };
}

/// What there is to know of an event of the mouse.
#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    /// Where it is in the window and on the screen, in points.
    pub at: (f64, f64),
    pub root: (f64, f64),
    pub button: u32,
    pub kind: c_int,
}

impl Mouse {
    /// # Safety
    ///
    /// `event` is an event that GTK gave, still there.
    pub unsafe fn of(event: Object) -> Self {
        let mut m = Self { at: (0.0, 0.0), root: (0.0, 0.0), button: 0, kind: 0 };
        // SAFETY: the caller's; places of the right size.
        unsafe {
            gdk_event_get_coords(event, &mut m.at.0, &mut m.at.1);
            gdk_event_get_root_coords(event, &mut m.root.0, &mut m.root.1);
            gdk_event_get_button(event, &mut m.button);
            m.kind = gdk_event_get_event_type(event);
        }
        m
    }
}

/// How far the wheel turned, or two fingers went, in notches: to the right and down.
///
/// # Safety
///
/// `event` is a scroll event that GTK gave, still there.
pub unsafe fn turned(event: Object) -> (f64, f64) {
    let (mut x, mut y, mut way) = (0.0, 0.0, 0);
    // SAFETY: the caller's; places of the right size.
    unsafe {
        if gdk_event_get_scroll_deltas(event, &mut x, &mut y) != 0 {
            return (x, y);
        }
        gdk_event_get_scroll_direction(event, &mut way);
    }
    match way {
        0 => (0.0, -1.0),
        1 => (0.0, 1.0),
        2 => (-1.0, 0.0),
        3 => (1.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// Where the mouse is on the screen, in points, as far as X knows: on Wayland,
/// where it was last over a window of X's.
pub fn mouse() -> (f64, f64) {
    let (mut x, mut y) = (0, 0);
    // SAFETY: the display that is open; no screen is asked for.
    unsafe {
        let seat = gdk_display_get_default_seat(gdk_display_get_default());
        gdk_device_get_position(gdk_seat_get_pointer(seat), null_mut(), &mut x, &mut y);
    }
    (x as f64, y as f64)
}

thread_local! {
    /// The last button pressed or let go on a window of ours, which a menu is opened for.
    static PRESSED: Cell<Object> = const { Cell::new(null_mut()) };
}

/// Notes the button event a menu may be opened for.
///
/// # Safety
///
/// `event` is an event that GTK gave, still there.
pub unsafe fn note_press(event: Object) {
    // SAFETY: the caller's; the copy is freed once there is another.
    unsafe {
        let old = PRESSED.replace(gdk_event_copy(event));
        if !old.is_null() {
            gdk_event_free(old);
        }
    }
}

/// Opens a menu under the mouse.
///
/// # Safety
///
/// `menu` is a menu that is there, all of it shown.
pub unsafe fn pop_up(menu: Object) {
    // SAFETY: the caller's, and an event of our own or none.
    unsafe { gtk_menu_popup_at_pointer(menu, PRESSED.get()) };
}

/// Shows a window with the keyboard in it, in front of the others: asked for
/// by the user, though not by a click in a window the desktop saw.
///
/// # Safety
///
/// `window` is a window that is there.
pub unsafe fn bring_forward(window: Object) {
    // SAFETY: the caller's.
    unsafe {
        gtk_widget_realize(window);
        let own = gtk_widget_get_window(window);
        let now = gdk_x11_get_server_time(own);
        // Or the desktop would only say that it is ready.
        gdk_x11_window_set_user_time(own, now);
        gtk_widget_show_all(window);
        gtk_window_present_with_time(window, now);
    }
}

/// Makes a window one of its own, apart from the program's others: desktops
/// keep a utility window above those of its group, also when one of them is in front.
///
/// # Safety
///
/// `window` is a window that is there.
pub unsafe fn part(window: Object) {
    // SAFETY: the caller's.
    unsafe {
        gtk_widget_realize(window);
        let own = gtk_widget_get_window(window);
        gdk_window_set_group(own, own);
    }
}

/// Has a window above all others, or among them under `front`, the window in front.
///
/// # Safety
///
/// `window` is a window that is there, and `front` the number of one.
pub unsafe fn keep_above(window: Object, front: Option<isize>) {
    // SAFETY: the caller's.
    unsafe {
        gtk_window_set_keep_above(window, front.is_none() as c_int);
        if let Some(front) = front {
            // What was above all others would still be above this one: it is asked for anew.
            let own = gtk_widget_get_window(front as Object);
            if !own.is_null() {
                gdk_window_focus(own, gdk_x11_get_server_time(own));
            }
        }
    }
}

/// Makes a window's background transparent, where the screen can show that. Before it is realized.
///
/// # Safety
///
/// `window` is a window that is there.
pub unsafe fn make_clear(window: Object) {
    // SAFETY: the caller's.
    unsafe {
        let visual = gdk_screen_get_rgba_visual(gdk_screen_get_default());
        if !visual.is_null() {
            gtk_widget_set_visual(window, visual);
        }
        gtk_widget_set_app_paintable(window, 1);
    }
}

/// Takes all off what a widget is to draw on, and has what comes next go over that.
///
/// # Safety
///
/// `cr` is what a widget is to draw on, in answer to its signal for that.
pub unsafe fn clear(cr: Object) {
    // SAFETY: the caller's.
    unsafe {
        cairo_set_operator(cr, 1); // SOURCE
        cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 0.0);
        cairo_paint_with_alpha(cr, 1.0);
        cairo_set_operator(cr, 2); // OVER
    }
}

/// Whether the desktop runs on Wayland, and X as a guest there.
pub fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// The part of a window made of these rectangles, for the mouse or for all of it; none leaves nothing.
///
/// # Safety
///
/// `set` is one of the functions that shape a widget, and `window` one that is there.
pub unsafe fn shape(set: unsafe fn(Object, Object), window: Object, parts: &[Rectangle]) {
    // SAFETY: the caller's; the region is copied.
    unsafe {
        let region = cairo_region_create();
        for r in parts {
            cairo_region_union_rectangle(region, r);
        }
        set(window, region);
        cairo_region_destroy(region);
    }
}

/// Pixels as cairo takes them: blue first, opacity multiplied in.
pub struct Pixels {
    data: Vec<u8>,
    w: c_int,
    h: c_int,
    /// Pixels per point.
    scale: f64,
}

impl Pixels {
    pub fn new(p: &tiny_skia::Pixmap, scale: f64) -> Self {
        let data = p.pixels().iter().flat_map(|p| [p.blue(), p.green(), p.red(), p.alpha()]).collect();
        Self { data, w: p.width() as c_int, h: p.height() as c_int, scale }
    }

    /// From pixels that are blue first already.
    pub fn ready((w, h, pixels): (u32, u32, Vec<[u8; 4]>), scale: f64) -> Self {
        Self { data: pixels.into_flattened(), w: w as c_int, h: h as c_int, scale }
    }

    /// Paints them at (x, y), in points, as opaque as said.
    ///
    /// # Safety
    ///
    /// `cr` is what a widget is to draw on, in answer to its signal for that.
    pub unsafe fn paint(&self, cr: Object, (x, y): (f64, f64), opacity: f64) {
        // SAFETY: the caller's; four bytes for each pixel, which outlive the surface.
        unsafe {
            // CAIRO_FORMAT_ARGB32.
            let surface = cairo_image_surface_create_for_data(self.data.as_ptr(), 0, self.w, self.h, 4 * self.w);
            cairo_surface_set_device_scale(surface, self.scale, self.scale);
            cairo_set_source_surface(cr, surface, x, y);
            cairo_paint_with_alpha(cr, opacity);
            // What is drawn on lets go of it, too.
            cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 0.0);
            cairo_surface_destroy(surface);
        }
    }
}

/// What a window of another program keeps under `property`, up to this many
/// numbers of four bytes: the size in bits of what it is made of, and the bytes.
unsafe fn property(window: Object, property: &CStr, most: c_ulong) -> Option<(c_int, Vec<u8>)> {
    let (mut kind, mut format, mut long, mut data) = (null_mut(), 0, 0, null_mut());
    // SAFETY: a window GDK gave; places of the right size, and data that is freed.
    unsafe {
        let found = gdk_property_get(window, gdk_atom_intern(property.as_ptr(), 0), null_mut(), 0, 4 * most, 0, &mut kind, &mut format, &mut long, &mut data);
        if found == 0 || data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, long.max(0) as usize).to_vec();
        g_free(data.cast());
        Some((format, bytes))
    }
}

/// A number a window of another program keeps, such as its process.
///
/// # Safety
///
/// `window` is a window GDK gave.
pub unsafe fn number(window: Object, name: &CStr) -> Option<u32> {
    // SAFETY: the caller's.
    let (format, bytes) = unsafe { property(window, name, 1) }?;
    // Numbers of 32 bits come as long ones.
    let long = bytes.get(..size_of::<c_long>()).filter(|_| format == 32)?;
    Some(c_long::from_ne_bytes(long.try_into().ok()?) as u32)
}

/// The words a window of another program keeps, such as its title.
///
/// # Safety
///
/// `window` is a window GDK gave.
pub unsafe fn words(window: Object, name: &CStr) -> Option<String> {
    // SAFETY: the caller's.
    let (format, bytes) = unsafe { property(window, name, 256) }?;
    (format == 8).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// The tray icon's library, which not every desktop has.
pub struct Indicator {
    pub new: unsafe extern "C" fn(*const c_char, *const c_char, c_int) -> Object,
    pub set_status: unsafe extern "C" fn(Object, c_int),
    pub set_menu: unsafe extern "C" fn(Object, Object),
    pub set_icon: unsafe extern "C" fn(Object, *const c_char, *const c_char),
    pub set_title: unsafe extern "C" fn(Object, *const c_char),
}

pub fn indicator() -> Result<&'static Indicator, String> {
    static LOADED: OnceLock<Result<Indicator, String>> = OnceLock::new();
    let load = || {
        const NAMES: [&str; 2] = ["libayatana-appindicator3.so.1", "libappindicator3.so.1"];
        let (file, lib) = NAMES.iter().find_map(|n| Some((*n, open(n).ok()?))).ok_or_else(|| format!("{} is not installed", NAMES[0]))?;
        Ok(Indicator {
            new: find(lib, file, "app_indicator_new\0")?,
            set_status: find(lib, file, "app_indicator_set_status\0")?,
            set_menu: find(lib, file, "app_indicator_set_menu\0")?,
            set_icon: find(lib, file, "app_indicator_set_icon_full\0")?,
            set_title: find(lib, file, "app_indicator_set_title\0")?,
        })
    };
    LOADED.get_or_init(load).as_ref().map_err(Clone::clone)
}

/// Lets GTK do what it has to do now.
#[cfg(test)]
pub fn settle() {
    for _ in 0..200 {
        // SAFETY: on the thread GTK was started on.
        while unsafe { g_main_context_iteration(null_mut(), 0) } != 0 {}
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
