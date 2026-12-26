//! Notifications, as the desktop shows them, and the sound that goes with them.

use std::process::{Command, Stdio};

/// The sound, by the name themes have for it, and the file of the one that is everywhere.
const SOUND: &str = "message-new-instant";
const FILE: &str = "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga";

/// Runs a program on a thread of its own, for it to be waited for. False if it did not do its work.
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// `s` as the desktop takes it, which reads marks such as <b> in it.
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Shows a notification, if the user allows them. It makes no sound: that is a setting of its own.
pub fn notify(title: &str, body: &str) {
    let (title, body) = (title.to_string(), escaped(body));
    std::thread::spawn(move || {
        let to = ["org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify"];
        let mut args = vec!["--user", "--timeout=5", "--", "call"];
        args.extend(to);
        // The program, the one it replaces, its icon, the words, no buttons, one hint, and as long as is usual.
        args.extend(["susssasa{sv}i", "FleetStrip", "0", "fleetstrip", &title, &body, "0", "1", "suppress-sound", "b", "true", "-1"]);
        if !run("busctl", &args) {
            eprintln!("FleetStrip: cannot notify: no desktop takes notifications");
        }
    });
}

pub fn play_sound() {
    std::thread::spawn(|| {
        let _ = run("canberra-gtk-play", &["-i", SOUND]) || run("pw-play", &[FILE]) || run("paplay", &[FILE]);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn marks_are_words() {
        assert_eq!(super::escaped("<b> & \"c\""), "&lt;b&gt; &amp; \"c\"");
    }
}
