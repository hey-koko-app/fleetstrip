//! Small dialogs, made of GTK's own controls, so that text is typed as anywhere
//! else, with an input method for Chinese too.

use super::gtk::{self, Object};
use std::path::{Path, PathBuf};

const OK: i32 = -5;
const CANCEL: i32 = -6;
const MARGIN: u32 = 18;
/// How wide what is in it gets at least, in points.
const WIDTH: i32 = 380;
/// About how many characters wide a line of the message gets.
const LINE: i32 = 52;

/// Asks for a line of text in a small dialog. None if cancelled.
pub fn ask_text(title: &str, message: &str, initial: &str, ok: &str, cancel: &str) -> Option<String> {
    // SAFETY: GTK is started, on this thread; what is made goes with the dialog, and texts are copied.
    unsafe {
        let dialog = Dialog::new(title, message, ok, cancel);
        let entry = gtk::gtk_entry_new();
        gtk::gtk_entry_set_text(entry, gtk::text(initial).as_ptr());
        gtk::gtk_entry_set_activates_default(entry, 1);
        gtk::gtk_box_pack_start(dialog.inside, entry, 0, 1, 0);
        dialog.run().then(|| gtk::read(gtk::gtk_entry_get_text(entry)))
    }
}

/// Asks whether to go ahead, in a small dialog with `ok` as the button that does.
pub fn confirm(title: &str, message: &str, ok: &str, cancel: &str) -> bool {
    // SAFETY: as above.
    unsafe { Dialog::new(title, message, ok, cancel).run() }
}

/// Asks for a folder of pictures and videos, or one file; `start` is what is chosen at first.
pub fn choose_media(message: &str, choose: &str, start: Option<&Path>) -> Option<PathBuf> {
    let cancel = crate::config::Store::open().current.language.resolve().strings().cancel;
    // SAFETY: as above; the names GTK makes are freed.
    unsafe {
        let dialog = Dialog::new("", message, choose, cancel);
        gtk::gtk_window_set_resizable(dialog.window, 1);
        gtk::gtk_window_set_default_size(dialog.window, 860, 600);
        // To open files. A folder chosen in it is one, too: only its own button would go into that.
        let chooser = gtk::gtk_file_chooser_widget_new(0);
        if let Some(start) = start.and_then(Path::to_str) {
            gtk::gtk_file_chooser_set_filename(chooser, gtk::text(start).as_ptr());
        }
        gtk::gtk_box_pack_start(dialog.inside, chooser, 1, 1, 0);
        let window = dialog.window;
        gtk::on(chooser, c"file-activated", move || gtk::gtk_dialog_response(window, OK));
        let chosen = dialog.run();
        // Nothing chosen in it: the folder it shows.
        let name = gtk::take(gtk::gtk_file_chooser_get_filename(chooser)).or_else(|| gtk::take(gtk::gtk_file_chooser_get_current_folder(chooser)));
        name.filter(|n| chosen && !n.is_empty()).map(PathBuf::from)
    }
}

/// A dialog that goes with this, and the box for what it asks with.
struct Dialog {
    window: Object,
    inside: Object,
}

impl Drop for Dialog {
    fn drop(&mut self) {
        // SAFETY: a window of our own, not used after this.
        unsafe { gtk::gtk_widget_destroy(self.window) };
    }
}

impl Dialog {
    /// # Safety
    ///
    /// GTK is started, on this thread.
    unsafe fn new(title: &str, message: &str, ok: &str, cancel: &str) -> Self {
        // SAFETY: the caller's.
        unsafe {
            let window = gtk::gtk_dialog_new();
            gtk::gtk_window_set_title(window, c"FleetStrip".as_ptr());
            // In the middle of the screen the mouse is on, above the floating window and the gallery.
            gtk::gtk_window_set_position(window, 1);
            gtk::gtk_window_set_keep_above(window, 1);
            gtk::gtk_window_set_type_hint(window, 1);
            gtk::gtk_window_set_skip_taskbar_hint(window, 1);
            gtk::gtk_window_set_resizable(window, 0);
            gtk::gtk_dialog_add_button(window, gtk::text(cancel).as_ptr(), CANCEL);
            gtk::gtk_dialog_add_button(window, gtk::text(ok).as_ptr(), OK);
            gtk::gtk_dialog_set_default_response(window, OK);
            let content = gtk::gtk_dialog_get_content_area(window);
            let inside = gtk::gtk_box_new(1, 10);
            gtk::gtk_container_set_border_width(inside, MARGIN);
            gtk::gtk_widget_set_size_request(inside, WIDTH, -1);
            gtk::gtk_box_pack_start(content, inside, 1, 1, 0);
            for (words, large) in [(title, true), (message, false)] {
                if !words.is_empty() {
                    gtk::gtk_box_pack_start(inside, label(words, large), 0, 0, 0);
                }
            }
            Self { window, inside }
        }
    }

    /// Shows the dialog until it is answered. True for the button that goes ahead.
    unsafe fn run(&self) -> bool {
        // SAFETY: a window of our own.
        unsafe {
            gtk::bring_forward(self.window);
            gtk::gtk_dialog_run(self.window) == OK
        }
    }
}

/// Words broken into lines; `large` ones are a title.
unsafe fn label(words: &str, large: bool) -> Object {
    // SAFETY: GTK is started, on this thread; the attributes are copied.
    unsafe {
        let l = gtk::gtk_label_new(gtk::text(words).as_ptr());
        gtk::gtk_label_set_line_wrap(l, 1);
        gtk::gtk_label_set_max_width_chars(l, LINE);
        gtk::gtk_label_set_xalign(l, 0.0);
        if large {
            let list = gtk::pango_attr_list_new();
            gtk::pango_attr_list_insert(list, gtk::pango_attr_weight_new(600));
            gtk::pango_attr_list_insert(list, gtk::pango_attr_scale_new(1.15));
            gtk::gtk_label_set_attributes(l, list);
            gtk::pango_attr_list_unref(list);
        }
        l
    }
}
