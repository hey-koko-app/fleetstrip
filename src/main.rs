fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => println!("fleetstrip {}", env!("CARGO_PKG_VERSION")),
        _ => fleetstrip::app::run(),
    }
}
