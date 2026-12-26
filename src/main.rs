// Started from the desktop, no console window opens; from a terminal, `main` writes to that one.
#![cfg_attr(windows, windows_subsystem = "windows")]

const HELP: &str = "\
FleetStrip — a live status strip for your Mac and the machines around it.

Usage:
  fleetstrip                       run the menu bar app, on Windows in the taskbar's corner; on
                                   Linux on the desktop there is, or else drive the panel only;
                                   run again there, it opens the settings
  fleetstrip desktop [next|previous|NAME]
                                   choose the desktop the one running shows, within a second or
                                   two; left out, list them
  fleetstrip quit                  Linux and Windows: stop the one running, as its menu does
  fleetstrip install [--dir DIR]   Windows: install it, or this version over an earlier one, for you
                                   alone: into the Start menu and the list of installed apps
  fleetstrip uninstall [--purge]   Windows: take it away again; --purge, with its settings
  fleetstrip snapshot OUT.png [MODE] [--lang en|zh-Hans|zh-Hant] [--appearance light|dark] [--scale N]
                              [--vertical|--horizontal] [--edit] [--panel WIDTHxHEIGHT]
                                   draw one picture to a PNG without the panel;
                                   MODE is local, live (default), demo, demo-local, demo-widgets,
                                   busy, many, few, calibration, or square and demo-square for
                                   the floating window; --vertical draws the picture for a panel
                                   on its end; --panel, the picture of a panel of that many
                                   pixels; --edit adds what the layout editor shows
  fleetstrip --version
";

fn main() {
    #[cfg(windows)]
    fleetstrip::platform::windows::use_terminal();
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("snapshot") => {
            if let Err(e) = fleetstrip::snapshot::run(&args[2..]) {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
        Some("desktop") => desktop(&args[2..]),
        #[cfg(windows)]
        Some("install" | "uninstall") => installed(&args[1..]),
        #[cfg(windows)]
        None if fleetstrip::platform::windows::install::is_setup() => fleetstrip::platform::windows::install::set_up(),
        #[cfg(windows)]
        Some("quit") => match fleetstrip::platform::windows::quit::ask() {
            Ok(true) => println!("FleetStrip has stopped"),
            Ok(false) => println!("FleetStrip is not running"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        #[cfg(target_os = "linux")]
        Some("quit") => println!("{}", if fleetstrip::headless::quit() { "FleetStrip has stopped" } else { "FleetStrip is not running" }),
        Some("--version" | "-V") => println!("fleetstrip {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h" | "help") => print!("{HELP}"),
        #[cfg(not(target_os = "linux"))]
        _ => fleetstrip::app::run(),
        #[cfg(target_os = "linux")]
        _ => fleetstrip::headless::run(),
    }
}

/// Chooses a desktop, and lists them all with that one marked.
fn desktop(args: &[String]) {
    // A name of several words needs no quotes.
    let word = Some(args.join(" ")).filter(|w| !w.is_empty());
    let path = fleetstrip::config::path().ok_or_else(|| "there is no home folder".to_string());
    match path.and_then(|p| fleetstrip::config::choose_desktop(&p, word.as_deref())) {
        Ok((names, chosen)) => names.iter().enumerate().for_each(|(i, n)| println!("{} {n}", if i == chosen { "*" } else { " " })),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// Installs FleetStrip or takes it away, and says what was done.
#[cfg(windows)]
fn installed(args: &[String]) {
    use fleetstrip::platform::windows::{install, open_address};
    let (mut dir, mut purge) = (None, false);
    let mut rest = args[1..].iter();
    let said = loop {
        match rest.next().map(String::as_str) {
            Some("--dir") if args[0] == "install" => match rest.next() {
                Some(d) => dir = Some(std::path::PathBuf::from(d)),
                None => break Err("--dir needs a folder".to_string()),
            },
            Some("--purge") if args[0] == "uninstall" => purge = true,
            Some(other) => break Err(format!("what is '{other}'? See --help")),
            None if args[0] == "uninstall" => {
                break install::uninstall(purge).map(|folder| format!("Removed FleetStrip from {}{}", folder.display(), if purge { ", and its settings" } else { "; its settings stay" }));
            }
            None => {
                break install::install(dir).map(|program| {
                    // Over SSH it would end with the connection.
                    if install::has_desktop() {
                        open_address(&program.display().to_string());
                        format!("Installed {} and started it", program.display())
                    } else {
                        format!("Installed {}: start it from the Start menu", program.display())
                    }
                });
            }
        }
    };
    match said {
        Ok(done) => println!("{done}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
