//! The windows of other programs: brings the one forward that a Claude Code
//! session runs in. Only those X knows of: on Wayland no program may.

use super::gtk::{self, Object};
use std::collections::HashSet;
use std::ptr::null_mut;

/// How far up a process's parents its window is looked for.
const PARENTS: usize = 16;

/// The process that started `pid`.
fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The program's name, in brackets, may have spaces and brackets in it.
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// The process `pid` and those above it, up to the one that starts everything.
fn chain(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut next = pid;
    while next > 1 && chain.len() < PARENTS && !chain.contains(&next) {
        chain.push(next);
        next = parent(next).unwrap_or(0);
    }
    chain
}

/// Brings the window forward that the process `pid` runs in; of several, one
/// with `folder` in its title, as editors have it, or else the one in front.
/// From any thread.
pub fn bring_forward(pid: i32, folder: Option<&str>) {
    let folder = folder.and_then(|f| f.rsplit('/').next()).map(str::to_string);
    let processes: HashSet<u32> = chain(pid as u32, parent).into_iter().collect();
    gtk::later(move || {
        // SAFETY: GTK is started, on this thread; the list is freed, and its windows are GDK's own.
        unsafe {
            let list = gtk::gdk_screen_get_window_stack(gtk::gdk_screen_get_default());
            let (mut found, mut titled): (Object, Object) = (null_mut(), null_mut());
            let mut at = list;
            // From the back to the front: the last is the one in front.
            while !at.is_null() {
                let window = (*at).data;
                if gtk::number(window, c"_NET_WM_PID").is_some_and(|p| processes.contains(&p)) {
                    found = window;
                    if folder.as_ref().is_some_and(|f| gtk::words(window, c"_NET_WM_NAME").is_some_and(|t| t.contains(f.as_str()))) {
                        titled = window;
                    }
                }
                at = (*at).next;
            }
            let window = if titled.is_null() { found } else { titled };
            if !window.is_null() {
                gtk::gdk_window_focus(window, 0);
            }
            gtk::g_list_free(list);
        }
    });
}

/// Run from the one test that has GTK, on its thread.
#[cfg(test)]
pub fn check() {
    // Another program's window, on X as here. Without that program, there is nothing to try.
    let other = std::process::Command::new("zenity").args(["--info", "--title", "notes — koko", "--text", "!"]).env("GDK_BACKEND", "x11").spawn();
    let Ok(mut other) = other else { return };
    // SAFETY: GTK is started, on this thread; the list is freed, and its windows are GDK's own.
    let front = || unsafe {
        let window = gtk::gdk_screen_get_active_window(gtk::gdk_screen_get_default());
        if window.is_null() { None } else { gtk::number(window, c"_NET_WM_PID") }
    };
    let until = |pid: u32| (0..15).any(|_| {
        gtk::settle();
        front() == Some(pid)
    });
    assert!(until(other.id()));
    // One of our own takes its place, until it is asked for again.
    unsafe {
        let own = gtk::gtk_window_new(gtk::TOPLEVEL);
        gtk::bring_forward(own);
        assert!(until(std::process::id()));
        bring_forward(other.id() as i32, Some("/home/me/koko"));
        let came = until(other.id());
        gtk::gtk_widget_destroy(own);
        let _ = other.kill();
        let _ = other.wait();
        assert!(came);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_followed_to_the_one_with_the_window() {
        let of = |pid| match pid {
            40 => Some(30),
            30 => Some(20),
            20 => Some(1),
            // A ring there cannot be is not run round for ever.
            7 => Some(8),
            8 => Some(7),
            _ => None,
        };
        assert_eq!(chain(40, of), [40, 30, 20]);
        assert_eq!(chain(7, of), [7, 8]);
        assert_eq!(parent(std::process::id()), Some(std::os::unix::process::parent_id()));
    }
}
