//! Writes the app icon as an .iconset folder for `iconutil`.
//!
//! ```text
//! cargo run --release --example make-icon -- target/FleetStrip.iconset
//! ```

fn main() {
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("usage: make-icon OUT.iconset");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&out).expect("create the iconset folder");
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let icon = fleetstrip::icon::app(size * scale).expect("draw the icon");
            let name = if scale == 2 { format!("icon_{size}x{size}@2x.png") } else { format!("icon_{size}x{size}.png") };
            icon.save_png(format!("{out}/{name}")).expect("write the icon");
        }
    }
}
