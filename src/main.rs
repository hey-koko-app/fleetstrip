const HELP: &str = "\
FleetStrip — a live status strip for your Mac and the machines around it.

Usage:
  fleetstrip                       run the menu bar app; on Linux, drive the panel until stopped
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
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("snapshot") => {
            if let Err(e) = fleetstrip::snapshot::run(&args[2..]) {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
        Some("--version" | "-V") => println!("fleetstrip {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h" | "help") => print!("{HELP}"),
        #[cfg(not(target_os = "linux"))]
        _ => fleetstrip::app::run(),
        #[cfg(target_os = "linux")]
        _ => fleetstrip::headless::run(),
    }
}
