//! Notifications, as Windows shows them, and the sound that goes with them.

use super::wide;
use std::sync::Once;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::HSTRING;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};

/// What Windows knows FleetStrip by, for its notifications.
const APP: &str = "io.github.hey-koko-app.fleetstrip";

/// Where in the registry Windows keeps that.
pub fn key() -> String {
    format!(r"Software\Classes\AppUserModelId\{APP}")
}

/// Tells Windows the name and the icon to show with notifications, which it
/// takes from a program's shortcut in the Start menu otherwise. It lists
/// FleetStrip among the apps whose notifications can be turned off then.
pub fn ask_to_notify() {
    static DONE: Once = Once::new();
    DONE.call_once(|| {
        let mut about = vec![("DisplayName", "FleetStrip".to_string())];
        let icon = crate::config::dir().map(|d| d.join("icon.png"));
        if let (Some(path), Some(Ok(png))) = (icon, crate::icon::app(128).map(|p| p.encode_png())) {
            if path.is_file() || std::fs::write(&path, png).is_ok() {
                about.push(("IconUri", path.display().to_string()));
            }
        }
        let key = wide(key());
        for (name, value) in about {
            let value = wide(value);
            // SAFETY: valid names, and a text as long as said.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
        }
    });
}

/// `s` as text in XML.
fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // Not allowed in XML, however they are written.
            c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Shows a notification, if the user allows them. It makes no sound: that is a setting of its own.
pub fn notify(title: &str, body: &str) {
    ask_to_notify();
    if let Err(e) = toast(title, body) {
        eprintln!("FleetStrip: cannot notify: {e}");
    }
}

fn toast(title: &str, body: &str) -> windows::core::Result<()> {
    let (title, body) = (escaped(title), escaped(body));
    let xml = format!(r#"<toast><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual><audio silent="true"/></toast>"#);
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?.Show(&ToastNotification::CreateToastNotification(&document)?)
}

/// Plays the sound the system has for notifications.
pub fn play_sound() {
    // SAFETY: a valid name, of a sound in the system's settings.
    unsafe { PlaySoundW(wide("Notification.Default").as_ptr(), std::ptr::null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_written_as_text() {
        assert_eq!(escaped("a < b & \"c\"\u{1b} 修复"), "a &lt; b &amp; \"c\" 修复");
        let document = XmlDocument::new().unwrap();
        assert!(document.LoadXml(&HSTRING::from(format!("<t>{}</t>", escaped("<&>\u{0}")))).is_ok());
    }

    /// Shows one, where somebody is to see it: only when asked to.
    #[test]
    fn a_notification_arrives() {
        if std::env::var_os("FLEETSTRIP_TEST_NOTIFY").is_none() {
            return;
        }
        notify("FleetStrip", "Test & <fine>");
        play_sound();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let shown = ToastNotificationManager::History().unwrap().GetHistoryWithId(&HSTRING::from(APP)).unwrap().Size().unwrap();
        ToastNotificationManager::History().unwrap().ClearWithId(&HSTRING::from(APP)).unwrap();
        assert_eq!(shown, 1);
    }
}
