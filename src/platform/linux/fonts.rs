//! Installed fonts, as fontconfig's `fc-list` and `fc-match` tell of them.

use crate::config::FontSettings;
use crate::platform::{FaceSource, Faces, FontSet};
use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What stands in for fonts not installed, the first there is: for letters and digits, and for Chinese.
const LATIN: [&str; 5] = ["Ubuntu Sans", "Noto Sans", "Cantarell", "DejaVu Sans", "Liberation Sans"];
const CHINESE: [&str; 5] = ["Noto Sans CJK SC", "Noto Sans SC", "Source Han Sans SC", "WenQuanYi Micro Hei", "Droid Sans Fallback"];

/// Medium, semibold and bold, as fontconfig counts weights and as a variable font's axis does.
const WEIGHTS: [(f32, f32); 3] = [(100.0, 500.0), (180.0, 600.0), (200.0, 700.0)];

const FORMAT: &str = "%{file}\t%{index}\t%{weight}\t%{slant}\t%{width}\t%{variable}\n";

/// The fonts `fonts` names, each as the default where it is missing.
pub fn font_set(fonts: &FontSettings) -> FontSet {
    static FOUND: Mutex<Option<HashMap<FontSettings, FontSet>>> = Mutex::new(None);
    if let Some(set) = FOUND.lock().ok().and_then(|f| f.as_ref()?.get(fonts).cloned()) {
        return set;
    }
    let first = |chosen: &str, defaults: &[&str]| std::iter::once(chosen).chain(defaults.iter().copied()).find_map(family_faces);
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

/// The faces of the font fontconfig has for `c`, when no font chosen has it.
pub fn fallback_faces(c: char) -> Option<Faces> {
    let family = ask("fc-match", &["-f", "%{family[0]}", &format!("sans-serif:charset={:x}", c as u32)])?;
    family_faces(family.trim())
}

/// The font letters and digits are written in, where the one chosen is missing, too.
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

/// The family name of an installed font, as the system writes it.
pub fn font_family(name: &str) -> Option<String> {
    /// The list, and when it was asked for: a window of choices looks for one after another.
    static LIST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let name = name.trim();
    let mut list = LIST.lock().ok()?;
    if list.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(5)) {
        *list = Some((Instant::now(), ask("fc-list", &[":", "-f", "%{family}\n"])?));
    }
    let (_, families) = list.as_ref()?;
    families.lines().flat_map(|l| l.split(',')).find(|f| f.eq_ignore_ascii_case(name)).map(str::to_string)
}

fn ask(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    String::from_utf8(out.stdout).ok().filter(|s| out.status.success() && !s.trim().is_empty())
}

/// A font family's faces for medium, semibold and bold. None if it is not installed.
fn family_faces(name: &str) -> Option<Faces> {
    // In a pattern these part one thing from the next.
    let escaped: String = name.trim().chars().flat_map(|c| "\\-:,=".contains(c).then_some('\\').into_iter().chain([c])).collect();
    if escaped.is_empty() {
        return None;
    }
    pick(&ask("fc-list", &[&format!(":family={escaped}"), "-f", FORMAT])?)
}

/// Of the faces `fc-list` gave in `FORMAT`, those for the three weights: one
/// variable font for all, or of the weights there are the nearest to each.
fn pick(list: &str) -> Option<Faces> {
    let upright = list.lines().filter_map(|l| {
        let mut parts = l.split('\t');
        let (file, index, weight, slant, width, variable) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let index: u32 = index.parse().ok()?;
        (slant == "0" && (width.starts_with('[') || width == "100")).then_some((file, index, weight, variable == "True"))
    });
    let (variable, fixed): (Vec<_>, Vec<_>) = upright.partition(|f| f.3);
    if let Some(&(file, index, ..)) = variable.iter().find(|f| f.2.starts_with('[')) {
        return Some(WEIGHTS.map(|(_, axis)| Some(FaceSource { path: file.into(), index: index & 0xFFFF, weight: Some(axis) })));
    }
    // An index with more to it than the face's place in the file is one of a variable font's own weights.
    let fixed: Vec<(f32, FaceSource)> = fixed
        .into_iter()
        .filter(|f| f.1 <= 0xFFFF)
        .filter_map(|(file, index, weight, _)| Some((weight.parse().ok()?, FaceSource { path: file.into(), index, weight: None })))
        .collect();
    let nearest = |wanted: f32| fixed.iter().min_by(|a, b| (a.0 - wanted).abs().total_cmp(&(b.0 - wanted).abs())).map(|f| f.1.clone());
    let faces = WEIGHTS.map(|(wanted, _)| nearest(wanted));
    faces[0].is_some().then_some(faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_font_gives_every_weight() {
        let list = "/f/Sans-Italic[wght].ttf\t0\t[0 205]\t100\t[75 100]\tTrue\n\
                    /f/Sans[wght].ttf\t0\t80\t0\t100\tFalse\n\
                    /f/Sans[wght].ttf\t196608\t200\t0\t100\tFalse\n\
                    /f/Sans[wght].ttf\t0\t[0 205]\t0\t[75 100]\tTrue\n";
        let faces = pick(list).unwrap();
        let of = |w| Some(FaceSource { path: "/f/Sans[wght].ttf".into(), index: 0, weight: Some(w) });
        assert_eq!(faces, [of(500.0), of(600.0), of(700.0)]);
    }

    #[test]
    fn the_nearest_weights_are_taken() {
        let list = "/f/CJK-Bold.ttc\t2\t200\t0\t100\tFalse\n/f/CJK-Regular.ttc\t2\t80\t0\t100\tFalse\n";
        let of = |path: &str| Some(FaceSource { path: path.into(), index: 2, weight: None });
        assert_eq!(pick(list).unwrap(), [of("/f/CJK-Regular.ttc"), of("/f/CJK-Bold.ttc"), of("/f/CJK-Bold.ttc")]);
        assert!(pick("").is_none());
    }
}
