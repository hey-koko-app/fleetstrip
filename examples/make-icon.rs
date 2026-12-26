//! Writes the app icon as an .iconset folder for `iconutil`, as an .ico file
//! for Windows, or as a picture for Linux.
//!
//! ```text
//! cargo run --release --example make-icon -- target/FleetStrip.iconset
//! cargo run --release --example make-icon -- packaging/windows/fleetstrip.ico
//! cargo run --release --example make-icon -- packaging/linux/fleetstrip.png
//! ```

/// An .ico file: a list of the pictures, then these, as PNG files.
fn ico() -> Vec<u8> {
    const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let pictures = SIZES.map(|size| fleetstrip::icon::app(size).expect("draw the icon").encode_png().expect("write the icon"));
    let mut out = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut at = 6 + 16 * SIZES.len();
    for (size, picture) in SIZES.iter().zip(&pictures) {
        // 0 stands for 256; one plane of 32 bits a pixel.
        out.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((picture.len() as u32).to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        at += picture.len();
    }
    out.extend(pictures.concat());
    out
}

fn main() {
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("usage: make-icon OUT.iconset | OUT.ico | OUT.png");
        std::process::exit(2);
    };
    if out.ends_with(".ico") {
        std::fs::write(&out, ico()).expect("write the icon file");
        return;
    }
    if out.ends_with(".png") {
        fleetstrip::icon::app(256).expect("draw the icon").save_png(&out).expect("write the icon");
        return;
    }
    std::fs::create_dir_all(&out).expect("create the iconset folder");
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let icon = fleetstrip::icon::app(size * scale).expect("draw the icon");
            let name = if scale == 2 { format!("icon_{size}x{size}@2x.png") } else { format!("icon_{size}x{size}.png") };
            icon.save_png(format!("{out}/{name}")).expect("write the icon");
        }
    }
}
