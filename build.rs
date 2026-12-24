//! Gives the program for Windows its icon, its version, and a manifest that
//! asks for the system's current controls and pixels as they are. They go in as
//! a resource file, written here, which Microsoft's linker and LLVM's take as
//! it is, so that no other tool is needed.

use std::path::PathBuf;

const ICON: &str = "packaging/windows/fleetstrip.ico";
const MANIFEST: &str = "packaging/windows/fleetstrip.manifest";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed={MANIFEST}");
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|v| v == value);
    // GNU's linker takes none; there the program goes without.
    if !is("CARGO_CFG_TARGET_OS", "windows") || is("CARGO_CFG_TARGET_ENV", "gnu") && !is("CARGO_CFG_TARGET_ABI", "llvm") {
        return;
    }
    let read = |path: &str| std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("a folder to write to")).join("fleetstrip.res");
    std::fs::write(&out, resources(&read(ICON), &read(MANIFEST), &std::env::var("CARGO_PKG_VERSION").expect("a version"))).expect("write the resources");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// Fills up to a whole number of 4 bytes.
fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Adds a resource of this kind, by its number.
fn add(out: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
    const ENGLISH: u16 = 0x0409;
    out.extend((data.len() as u32).to_le_bytes());
    // The length of what is before the data.
    out.extend(32u32.to_le_bytes());
    for id in [kind, number] {
        out.extend([0xFF, 0xFF]);
        out.extend(id.to_le_bytes());
    }
    out.extend([0; 6]);
    out.extend(ENGLISH.to_le_bytes());
    out.extend([0; 8]);
    out.extend(data);
    pad(out);
}

fn resources(ico: &[u8], manifest: &[u8], version: &str) -> Vec<u8> {
    let (icon, icon_group, version_info, manifest_kind) = (3, 14, 16, 24);
    // An empty one first says that this is a file of resources.
    let mut out = Vec::new();
    add(&mut out, 0, 0, &[]);
    // Each picture on its own, and the list of them, which numbers them instead of telling their places in the file.
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut list = ico[..6].to_vec();
    for i in 0..count {
        let entry = &ico[6 + 16 * i..][..16];
        let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
        add(&mut out, icon, i as u16 + 1, &ico[number(12)..][..number(8)]);
        list.extend(&entry[..12]);
        list.extend((i as u16 + 1).to_le_bytes());
    }
    add(&mut out, icon_group, 1, &list);
    add(&mut out, version_info, 1, &version_of(version));
    add(&mut out, manifest_kind, 1, manifest);
    out
}

/// Text as Windows has it, with a 0 at its end.
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// A part of what tells of the version: its name, its value, and the parts in it.
fn part(name: &str, value: &[u8], text: bool, parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0; 6];
    out.extend(wide(name));
    pad(&mut out);
    out.extend(value);
    for p in parts {
        pad(&mut out);
        out.extend(p);
    }
    let long = if text { value.len() / 2 } else { value.len() };
    let head = [out.len() as u16, long as u16, text as u16].map(u16::to_le_bytes).concat();
    out[..6].copy_from_slice(&head);
    out
}

fn version_of(version: &str) -> Vec<u8> {
    let mut numbers = version.split(['.', '-', '+']).map(|n| n.parse::<u32>().unwrap_or(0));
    let mut next = || numbers.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    // A VS_FIXEDFILEINFO: the version of the file and of the product, for Windows on any PC, an app.
    let fixed = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0u32].map(u32::to_le_bytes).concat();
    let words = [
        ("CompanyName", "hey-koko-app"),
        ("FileDescription", "FleetStrip"),
        ("FileVersion", version),
        ("InternalName", "fleetstrip"),
        ("LegalCopyright", "MIT or Apache-2.0"),
        ("OriginalFilename", "fleetstrip.exe"),
        ("ProductName", "FleetStrip"),
        ("ProductVersion", version),
    ];
    let words = words.map(|(name, value)| part(name, &wide(value), true, &[]));
    // American English, in Unicode.
    let strings = part("StringFileInfo", &[], true, &[part("040904b0", &[], true, &words)]);
    let translation = part("VarFileInfo", &[], true, &[part("Translation", &[0x09, 0x04, 0xB0, 0x04], false, &[])]);
    part("VS_VERSION_INFO", &fixed, false, &[strings, translation])
}
