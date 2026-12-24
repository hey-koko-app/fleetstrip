//! Installed fonts, as the registry lists them: by their names in English,
//! each with its file.

use super::{text, wide};
use crate::config::FontSettings;
use crate::platform::{FaceSource, Faces, FontSet, map_file};
use rustybuzz::ttf_parser::{Face, Tag, fonts_in_collection, name_id};
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW, RegOpenKeyExW};

/// What stands in for fonts not installed, the first there is: for letters and digits, and for Chinese.
const LATIN: [&str; 3] = ["Segoe UI Variable", "Segoe UI", "Arial"];
const CHINESE: [&str; 4] = ["Microsoft YaHei", "DengXian", "SimHei", "SimSun"];

/// Looked through in turn for characters no font chosen has.
const REST: [&str; 9] = ["Segoe UI", "Segoe UI Symbol", "Microsoft YaHei", "Microsoft JhengHei", "Yu Gothic", "Malgun Gothic", "Nirmala UI", "Leelawadee UI", "SimSun-ExtB"];

/// Medium, semibold and bold.
const WEIGHTS: [f32; 3] = [500.0, 600.0, 700.0];

const LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// The fonts `fonts` names, each as the default where it is missing.
pub fn font_set(fonts: &FontSettings) -> FontSet {
    static FOUND: Mutex<Option<HashMap<FontSettings, FontSet>>> = Mutex::new(None);
    if let Some(set) = FOUND.lock().ok().and_then(|f| f.as_ref()?.get(fonts).cloned()) {
        return set;
    }
    let first = |chosen: &str, defaults: &[&str]| std::iter::once(chosen).chain(defaults.iter().copied()).find_map(|n| family(n).map(|f| f.1));
    let chinese = first(&fonts.chinese, &CHINESE);
    let set = FontSet {
        latin: first(&fonts.latin, &LATIN).or_else(|| chinese.clone()).unwrap_or_default(),
        languages: chinese.into_iter().collect(),
    };
    if let Ok(mut found) = FOUND.lock() {
        found.get_or_insert_with(HashMap::new).insert(fonts.clone(), set.clone());
    }
    set
}

/// The font letters and digits are written in: the one chosen, or what stands in for it.
pub fn latin_in_use(fonts: &FontSettings) -> String {
    in_use(&fonts.latin, &LATIN)
}

/// The same for Chinese.
pub fn chinese_in_use(fonts: &FontSettings) -> String {
    in_use(&fonts.chinese, &CHINESE)
}

fn in_use(chosen: &str, defaults: &[&str]) -> String {
    std::iter::once(chosen).chain(defaults.iter().copied()).find_map(font_family).unwrap_or_else(|| chosen.to_string())
}

/// The faces of a font that has `c`, when no font chosen has it.
pub fn fallback_faces(c: char) -> Option<Faces> {
    REST.iter().filter_map(|n| family(n)).map(|f| f.1).find(|faces| {
        let has = |f: &FaceSource| Face::parse(map_file(&f.path)?, f.index).ok()?.glyph_index(c);
        faces[0].as_ref().and_then(has).is_some()
    })
}

/// The family name of an installed font, as the font writes it.
pub fn font_family(name: &str) -> Option<String> {
    family(name).map(|f| f.0)
}

/// The fonts installed for everybody and for the user: (name, file).
fn installed() -> &'static [(String, PathBuf)] {
    static INSTALLED: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // A file without a folder is in the system's own.
        let folder = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("Fonts");
        [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().flat_map(listed).map(|(name, file)| (name, folder.join(file))).collect()
    })
}

fn listed(root: HKEY) -> Vec<(String, String)> {
    let mut list = Vec::new();
    // SAFETY: valid names, as much room as said for each value, and the key closed at the end.
    unsafe {
        let mut key = null_mut();
        if RegOpenKeyExW(root, wide(LIST).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return list;
        }
        let (mut name, mut file) = (vec![0u16; 1024], vec![0u16; 1024]);
        for i in 0.. {
            let (mut name_size, mut file_size, mut kind) = (name.len() as u32, (file.len() * 2) as u32, 0);
            file.fill(0);
            match RegEnumValueW(key, i, name.as_mut_ptr(), &mut name_size, null_mut(), &mut kind, file.as_mut_ptr().cast(), &mut file_size) {
                0 if kind == REG_SZ => list.push((text(&name), text(&file))),
                // ERROR_MORE_DATA: a value longer than any font's.
                0 | 234 => {}
                _ => break,
            }
        }
        RegCloseKey(key);
    }
    list
}

/// One face of a family.
struct Member {
    source: FaceSource,
    weight: f32,
    /// Whether it has every weight, along an axis.
    variable: bool,
}

/// A font family by its name in English: the name as the font writes it, and
/// its faces for medium, semibold and bold. None if it is not installed.
fn family(name: &str) -> Option<(String, Faces)> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return None;
    }
    let (mut written, mut members, mut seen) = (None, Vec::new(), Vec::new());
    for (listed, path) in installed() {
        // "Segoe UI Semibold (TrueType)", "Microsoft YaHei & Microsoft YaHei UI (TrueType)"
        if !listed.to_lowercase().contains(&wanted.to_lowercase()) || seen.contains(&path) {
            continue;
        }
        seen.push(path);
        let Some(data) = map_file(path) else { continue };
        for index in 0..fonts_in_collection(data).unwrap_or(1) {
            let Ok(face) = Face::parse(data, index) else { continue };
            let names = face.names().into_iter().filter(|n| [name_id::FAMILY, name_id::TYPOGRAPHIC_FAMILY].contains(&n.name_id));
            let Some(own) = names.filter_map(|n| n.to_string()).find(|n| n.eq_ignore_ascii_case(wanted)) else { continue };
            if face.is_italic() || face.width().to_number() != 5 {
                continue;
            }
            written.get_or_insert(own);
            let variable = face.variation_axes().into_iter().any(|a| a.tag == Tag::from_bytes(b"wght"));
            members.push(Member { source: FaceSource { path: path.clone(), index, weight: None }, weight: face.weight().to_number() as f32, variable });
        }
    }
    Some((written?, pick(&members)?))
}

/// One variable font for all three weights, or of the weights there are the nearest to each.
fn pick(members: &[Member]) -> Option<Faces> {
    if let Some(m) = members.iter().find(|m| m.variable) {
        return Some(WEIGHTS.map(|w| Some(FaceSource { weight: Some(w), ..m.source.clone() })));
    }
    let nearest = |wanted: f32| members.iter().min_by(|a, b| (a.weight - wanted).abs().total_cmp(&(b.weight - wanted).abs())).map(|m| m.source.clone());
    let faces = WEIGHTS.map(nearest);
    faces[0].is_some().then_some(faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(path: &str, weight: f32, variable: bool) -> Member {
        Member { source: FaceSource { path: path.into(), index: 0, weight: None }, weight, variable }
    }

    #[test]
    fn the_nearest_weights_are_taken() {
        let of = |path: &str| Some(FaceSource { path: path.into(), index: 0, weight: None });
        assert_eq!(pick(&[member("r", 400.0, false), member("b", 700.0, false), member("l", 300.0, false)]), Some([of("r"), of("b"), of("b")]));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn a_variable_font_gives_every_weight() {
        let of = |w| Some(FaceSource { path: "v".into(), index: 0, weight: Some(w) });
        assert_eq!(pick(&[member("r", 400.0, false), member("v", 400.0, true)]), Some([of(500.0), of(600.0), of(700.0)]));
    }

    #[test]
    fn the_fonts_of_windows_are_found() {
        assert_eq!(font_family("segoe ui").as_deref(), Some("Segoe UI"));
        assert_eq!(font_family("No Such Font"), None);
        let set = font_set(&FontSettings::default());
        assert!(set.latin.iter().all(Option::is_some));
        assert!(fallback_faces('→').is_some());
    }
}
