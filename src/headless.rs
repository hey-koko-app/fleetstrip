//! FleetStrip on Linux: the panel only, without a menu or windows, so that it
//! also runs on a machine nobody is logged in to, as a service. What it shows
//! is set in the settings file; what happens is written to the log.

use crate::engine::Engine;
use crate::signals;

/// Drives the panel until a signal asks to stop.
pub fn run() -> ! {
    let held = signals::hold();
    if let Some(path) = crate::config::path() {
        eprintln!("FleetStrip {}, settings in {}", env!("CARGO_PKG_VERSION"), path.display());
    }
    let mut engine = Engine::start(|_| {}, |_| {}, |_| {});
    signals::wait(&held);
    // The picture on its way to the panel is sent to its end.
    engine.stop();
    std::process::exit(0)
}
