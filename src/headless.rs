//! FleetStrip on Linux: with a menu and windows where there is a desktop to
//! show them on, and otherwise the panel only, so that it also runs on a
//! machine nobody is logged in to, as a service. What it shows then is set in
//! the settings file, and what happens is written to the log. Started again on
//! a desktop, it moves there.

use crate::engine::Engine;
use crate::platform::linux::gtk;
use crate::platform::linux::session::{self, Asked, Running};
use crate::signals;
use std::sync::mpsc::channel;

/// Runs until a signal, the menu or `fleetstrip quit` asks to stop.
pub fn run() -> ! {
    // Before any thread is made, as GTK does.
    signals::hold();
    let desktop = session::desktop();
    // Started for the user's desktop, at login or from its menu.
    let service = desktop.is_some() && session::start_service();
    let Some(running) = Running::first() else {
        // The one there shows itself here.
        if desktop.is_some_and(|d| session::ask(&if service { Asked::Move(d) } else { Asked::Show(d) })) {
            std::process::exit(0);
        }
        eprintln!("FleetStrip is running already");
        std::process::exit(1)
    };
    if let Some(path) = crate::config::path() {
        eprintln!("FleetStrip {}, settings in {}", env!("CARGO_PKG_VERSION"), path.display());
    }
    if desktop.is_some() {
        match gtk::start() {
            Ok(()) => crate::app::run(running),
            Err(e) => eprintln!("FleetStrip: no menu and no windows: {e}"),
        }
    }
    drive(running)
}

/// Has the FleetStrip running stop, and waits for that. False if there is none.
pub fn quit() -> bool {
    session::ask(&Asked::Quit) && session::wait_for_end(std::time::Duration::from_secs(10))
}

/// Drives the panel only, until asked to stop or to move to a desktop.
fn drive(mut running: Running) -> ! {
    let held = signals::hold();
    let (asked, wait) = channel();
    let hear = asked.clone();
    running.listen(move |a| {
        let _ = hear.send(a);
    });
    let mut engine = Engine::start(|_| {}, |_| {}, |_| {});
    std::thread::spawn(move || {
        signals::wait(&held);
        let _ = asked.send(Asked::Quit);
    });
    let last = wait.recv();
    // The picture on its way to the panel is sent to its end.
    engine.stop();
    if let Ok(Asked::Move(desktop) | Asked::Show(desktop)) = last {
        eprintln!("FleetStrip: moving to the desktop {}", desktop.first().map_or("", |d| &d.1));
        session::move_to(running, &desktop);
        std::process::exit(1)
    }
    std::process::exit(0)
}
