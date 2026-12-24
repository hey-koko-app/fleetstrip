//! Data from the internet for the weather, air and stocks widgets. Fetched over
//! https with the system's curl, so FleetStrip links no TLS library of its
//! own, and only while such a widget is on show.

pub mod air;
pub mod stocks;
pub mod weather;

use std::process::Stdio;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const USER_AGENT: &str = concat!("FleetStrip/", env!("CARGO_PKG_VERSION"));

/// The body of an https GET, or what went wrong.
pub fn get(url: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    let curl = if cfg!(target_os = "macos") {
        "/usr/bin/curl"
    } else if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    };
    let out = crate::platform::command(curl)
        .args(["--silent", "--show-error", "--fail", "--compressed", "--proto", "=https", "--max-filesize", "4000000"])
        .args(["--max-time", &timeout.as_secs().max(1).to_string(), "--user-agent", USER_AGENT])
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(out.stdout)
}

/// `s` as a value in a URL's query.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A background thread's wake-up call: `ring` ends its current `wait` early.
#[derive(Clone, Default)]
pub struct Bell(Arc<(Mutex<bool>, Condvar)>);

impl Bell {
    pub fn ring(&self) {
        let (flag, cv) = &*self.0;
        if let Ok(mut rung) = flag.lock() {
            *rung = true;
            cv.notify_all();
        }
    }

    /// Sleeps for `d` or until rung.
    pub fn wait(&self, d: Duration) {
        let (flag, cv) = &*self.0;
        let Ok(rung) = flag.lock() else { return };
        if let Ok((mut rung, _)) = cv.wait_timeout_while(rung, d, |r| !*r) {
            *rung = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(encode("^GSPC"), "%5EGSPC");
        assert_eq!(encode("New York"), "New%20York");
        assert_eq!(encode("上海"), "%E4%B8%8A%E6%B5%B7");
        assert_eq!(encode("600519.SS"), "600519.SS");
    }
}
