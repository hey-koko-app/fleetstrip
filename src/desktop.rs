//! Desktops: named sets of layouts, one for each picture, shown one at a time
//! and switched between as a whole. FleetStrip comes with two: the fleet, and
//! this machine alone, which the fleet's desktop falls back to while no
//! machine answers. The user can add, copy, rename, remove and reorder them,
//! and have those they choose take turns on show.

use crate::layout::{self, Board, Layouts, Placed, Preset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One desktop. A picture whose layout is None shows the preset's layout, or
/// nothing on a desktop without a preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Desktop {
    pub name: String,
    /// The desktop shown instead while no machine of the fleet answers; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fallback: String,
    /// The built-in layouts it has until they are changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<Preset>,
    /// Whether it is one of the two FleetStrip comes with, which can be
    /// renamed and moved but not deleted. A copy of one is not.
    #[serde(default, skip_serializing_if = "is_no")]
    pub builtin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "layout::lenient")]
    pub strip: Option<Vec<Placed>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "layout::lenient")]
    pub standing: Option<Vec<Placed>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "layout::lenient")]
    pub square: Option<Vec<Placed>>,
    /// The layouts for panels of other shapes, by their grids (`Board::grid_name`).
    /// One not here is fitted from another panel's (`source`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "layout::lenient_panels")]
    pub panels: BTreeMap<String, Vec<Placed>>,
    /// Whether it takes its turn when the desktops take turns on show.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub rotate: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

fn is_no(b: &bool) -> bool {
    !*b
}

impl Desktop {
    /// A desktop with nothing on it.
    pub fn empty(name: &str) -> Self {
        Self { name: name.into(), fallback: String::new(), preset: None, builtin: false, strip: None, standing: None, square: None, panels: BTreeMap::new(), rotate: true }
    }

    fn slot(&self, board: Board) -> Option<&Vec<Placed>> {
        match board {
            Board::Strip => self.strip.as_ref(),
            Board::Standing => self.standing.as_ref(),
            Board::Square => self.square.as_ref(),
            Board::Panel(_) => self.panels.get(&board.grid_name()),
        }
    }

    /// The layout of a picture: the user's, or the preset's, or for a panel the
    /// one of another panel fitted into it.
    pub fn get(&self, board: Board) -> Vec<Placed> {
        match (self.slot(board), self.source(board)) {
            (Some(items), _) => items.clone(),
            (None, Some(from)) => layout::refit(from, &self.get(from), board),
            (None, None) => self.preset.map(|p| layout::default_layout(board, p)).unwrap_or_default(),
        }
    }

    /// Whether the user made a layout for this picture.
    pub fn has_own(&self, board: Board) -> bool {
        self.slot(board).is_some()
    }

    /// The panel's picture whose layout the one for `board` is fitted from while
    /// it has none of its own: the 1920 x 400 one's, which is the preset's if
    /// the user made none, or else whichever the user made one for. None for
    /// the square, and where there is no other.
    pub fn source(&self, board: Board) -> Option<Board> {
        let other = matches!(board, Board::Panel(_));
        if board == Board::Square || (!other && self.preset.is_some()) {
            return None;
        }
        let made = |b: &Board| *b != board && (self.preset.is_some() || self.has_own(*b));
        let first = [board.model(), Board::Strip, Board::Standing].into_iter().find(made);
        first.or_else(|| {
            let panels = self.panels.keys().filter(|&name| !other || *name != board.grid_name()).filter_map(|name| Board::of_grid(name));
            // Mounted the same way, and the largest.
            panels.max_by_key(|b| (b.lying() == board.lying(), b.size().0 * b.size().1))
        })
    }

    /// Keeps a layout; None goes back to the preset's, or the one fitted from the strip's.
    pub fn set(&mut self, board: Board, items: Option<Vec<Placed>>) {
        let slot = match board {
            Board::Strip => &mut self.strip,
            Board::Standing => &mut self.standing,
            Board::Square => &mut self.square,
            Board::Panel(_) => {
                match items {
                    Some(items) => self.panels.insert(board.grid_name(), items),
                    None => self.panels.remove(&board.grid_name()),
                };
                return;
            }
        };
        *slot = items;
    }

    /// Puts a picture back to a built-in layout, or empties it (None).
    pub fn reset(&mut self, board: Board, to: Option<Preset>) {
        // A panel of another shape goes with the strip, which is the preset's only while unchanged.
        if to.is_some() && to == self.preset && (board.model() == board || self.slot(board.model()).is_none()) {
            self.set(board, None);
        } else {
            self.set(board, Some(to.map(|p| layout::default_layout(board, p)).unwrap_or_default()));
        }
    }
}

/// The names of the two desktops FleetStrip comes with, in English whatever
/// the language and on every system, and what they were called before: in
/// Chinese when that was the language, and This Mac.
pub const FLEET: &str = "Fleet";
pub const ALONE: &str = "Local";
pub const FORMER_NAMES: [(&str, &str); 3] = [("机群", FLEET), ("本机", ALONE), ("This Mac", ALONE)];

/// The two desktops FleetStrip comes with, named `fleet` and `alone`, with the
/// layouts an earlier version kept in `legacy`.
pub fn builtin(fleet: &str, alone: &str, legacy: &Layouts) -> Vec<Desktop> {
    let make = |name: &str, preset: Preset, fallback: &str| {
        let mut d = Desktop { preset: Some(preset), fallback: fallback.into(), builtin: true, ..Desktop::empty(name) };
        for board in Board::ALL {
            d.set(board, legacy.get(board, preset));
        }
        d
    };
    vec![make(fleet, Preset::Fleet, alone), make(alone, Preset::Alone, "")]
}

/// The desktop with this name, the first if none has it.
pub fn find(desktops: &[Desktop], name: &str) -> usize {
    desktops.iter().position(|d| d.name == name).unwrap_or(0)
}

/// The desktop shown while `current` is chosen: its fallback, while no machine
/// answers and it has one; otherwise itself. Only one step: a fallback's own
/// fallback is not followed.
pub fn shown(desktops: &[Desktop], current: usize, fleet_answers: bool) -> usize {
    let Some(d) = desktops.get(current) else { return 0 };
    if fleet_answers || d.fallback.is_empty() {
        return current;
    }
    desktops.iter().position(|o| o.name == d.fallback).unwrap_or(current)
}

/// The desktop to choose to go `by` steps from the one shown, `from`: the next
/// one that shows something else, passing over those that would fall back to
/// what is shown now. `from` itself if every one would.
pub fn step(desktops: &[Desktop], from: usize, by: i32, fleet_answers: bool) -> usize {
    let n = desktops.len() as i64;
    for k in 1..n {
        let to = (from as i64 + by.signum() as i64 * k).rem_euclid(n) as usize;
        if shown(desktops, to, fleet_answers) != from {
            return to;
        }
    }
    from
}

/// The desktop a word from the command line means: "next" or "previous" from
/// `from`, or one by its name, letter case aside if none has it exactly.
pub fn asked(desktops: &[Desktop], from: usize, word: &str, fleet_answers: bool) -> Option<usize> {
    let named = |same: &dyn Fn(&str) -> bool| desktops.iter().position(|d| same(&d.name));
    match word {
        "next" => Some(step(desktops, from, 1, fleet_answers)),
        "previous" => Some(step(desktops, from, -1, fleet_answers)),
        _ => named(&|n| n == word).or_else(|| named(&|n| n.to_lowercase() == word.to_lowercase())),
    }
}

/// The desktop to choose when the next one's turn comes, after `current`:
/// the next that takes turns and shows something other than what is shown
/// now. None while the one chosen does not take turns itself, as when the
/// user chose it to stay on, or when no other would show anything new.
pub fn next_turn(desktops: &[Desktop], current: usize, fleet_answers: bool) -> Option<usize> {
    if !desktops.get(current)?.rotate {
        return None;
    }
    let now = shown(desktops, current, fleet_answers);
    let n = desktops.len();
    (1..n).map(|k| (current + k) % n).find(|&i| desktops[i].rotate && shown(desktops, i, fleet_answers) != now)
}

/// `name` if no other desktop than `skip` has it, else `name 2`, `name 3`…
pub fn unique(desktops: &[Desktop], name: &str, skip: Option<usize>) -> String {
    let taken = |n: &str| desktops.iter().enumerate().any(|(i, d)| Some(i) != skip && d.name == n);
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|k| format!("{name} {k}")).find(|n| !taken(n)).unwrap_or_default()
}

/// Adds `desktop` after the one at `after`, with a name no other has. Returns its index.
pub fn add(desktops: &mut Vec<Desktop>, after: usize, mut desktop: Desktop) -> usize {
    desktop.name = unique(desktops, desktop.name.trim(), None);
    desktop.builtin = false;
    let at = (after + 1).min(desktops.len());
    desktops.insert(at, desktop);
    at
}

/// Renames a desktop; fallbacks to it follow. False if the name is empty or unchanged.
pub fn rename(desktops: &mut [Desktop], index: usize, name: &str) -> bool {
    let name = name.trim();
    let Some(old) = desktops.get(index).filter(|d| !d.builtin).map(|d| d.name.clone()) else { return false };
    if name.is_empty() || name == old {
        return false;
    }
    let name = unique(desktops, name, Some(index));
    set_name(desktops, index, name);
    true
}

/// Names the desktop at `index`, and the fallbacks to it with it.
fn set_name(desktops: &mut [Desktop], index: usize, name: String) {
    let old = desktops[index].name.clone();
    for d in desktops.iter_mut() {
        if d.fallback == old {
            d.fallback = name.clone();
        }
    }
    desktops[index].name = name;
}

/// The name one of FleetStrip's own desktops always has; None for the user's own.
pub fn own_name(desktop: &Desktop) -> Option<&'static str> {
    match (desktop.builtin, desktop.preset) {
        (true, Some(Preset::Fleet)) => Some(FLEET),
        (true, Some(Preset::Alone)) => Some(ALONE),
        _ => None,
    }
}

/// Gives FleetStrip's own desktops back the names they always have, after an
/// earlier version, or a hand in the settings file, changed them; another
/// desktop with one of these names gets a number. Returns the names changed,
/// old and new, in turn.
pub fn keep_own_names(desktops: &mut [Desktop]) -> Vec<(String, String)> {
    let mut changed = Vec::new();
    for i in 0..desktops.len() {
        let Some(own) = own_name(&desktops[i]).filter(|own| desktops[i].name != *own) else { continue };
        if let Some(other) = desktops.iter().position(|d| d.name == own) {
            let name = unique(desktops, own, None);
            changed.push((desktops[other].name.clone(), name.clone()));
            set_name(desktops, other, name);
        }
        changed.push((desktops[i].name.clone(), own.to_string()));
        set_name(desktops, i, own.to_string());
    }
    changed
}

/// Whether the desktop at `index` can be deleted: not one of FleetStrip's own, nor the last one.
pub fn deletable(desktops: &[Desktop], index: usize) -> bool {
    desktops.len() > 1 && desktops.get(index).is_some_and(|d| !d.builtin)
}

/// Removes a desktop, if it can be deleted; fallbacks to it are dropped.
/// Returns the index of the desktop to show instead.
pub fn remove(desktops: &mut Vec<Desktop>, index: usize) -> usize {
    if !deletable(desktops, index) {
        return index.min(desktops.len().saturating_sub(1));
    }
    let gone = desktops.remove(index);
    for d in desktops.iter_mut() {
        if d.fallback == gone.name {
            d.fallback.clear();
        }
    }
    index.min(desktops.len() - 1)
}

/// Moves a desktop one place earlier (`by` < 0) or later. Returns where it is now.
pub fn shift(desktops: &mut [Desktop], index: usize, by: i32) -> usize {
    let to = index as i64 + by.signum() as i64;
    if index >= desktops.len() || to < 0 || to >= desktops.len() as i64 {
        return index;
    }
    desktops.swap(index, to as usize);
    to as usize
}

/// Which desktop the one at `index` falls back to while no machine answers; None for none.
pub fn set_fallback(desktops: &mut [Desktop], index: usize, to: Option<usize>) {
    let name = to.filter(|&t| t != index).and_then(|t| desktops.get(t)).map(|d| d.name.clone()).unwrap_or_default();
    if let Some(d) = desktops.get_mut(index) {
        d.fallback = name;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_made_on_a_small_panel_shows_on_the_long_one() {
        let small = Board::of(1280, 480);
        let mut d = Desktop::empty("New");
        assert_eq!((d.source(Board::Strip), d.source(small)), (None, None));
        let own = vec![Placed::new(Widget::Claude, [0, 0], [4, 4]), Placed::new(Widget::Clock, [4, 0], [4, 2])];
        d.set(small, Some(own.clone()));
        let kinds = |items: Vec<Placed>| items.iter().map(|p| p.widget.kind()).collect::<Vec<_>>();
        for board in [Board::Strip, Board::Standing, Board::of(1600, 720)] {
            assert_eq!(kinds(d.get(board)), kinds(own.clone()), "{board:?}");
            assert_eq!(d.source(board).map(Board::grid), Some((12, 4)));
        }
        // The square is the window's, not a panel's: it stays empty.
        assert!(d.get(Board::Square).is_empty());
        // Once the long one has its own, a third panel goes by that; the small one can too.
        d.set(Board::Strip, Some(vec![Placed::new(Widget::Weather { city: "".into(), unit: Default::default() }, [0, 0], [4, 4])]));
        assert_eq!((d.source(Board::of(1600, 720)), d.source(small)), (Some(Board::Strip), Some(Board::Strip)));
        assert_eq!(d.get(small), own);
        d.set(small, None);
        assert_eq!(kinds(d.get(small)), kinds(d.get(Board::Strip)));
        // One that comes with FleetStrip has the preset's on the long one, whatever the small one has.
        let mut own = Desktop { preset: Some(Preset::Alone), ..Desktop::empty("Local") };
        own.set(small, Some(Vec::new()));
        assert_eq!((own.source(Board::Strip), own.get(Board::Strip)), (None, layout::default_layout(Board::Strip, Preset::Alone)));
    }

    #[test]
    fn a_panel_of_another_shape_follows_the_strip_until_it_has_its_own_layout() {
        let small = Board::of(1280, 480);
        let mut d = Desktop { preset: Some(Preset::Alone), ..Desktop::empty("Test") };
        assert_eq!(d.get(small), layout::default_layout(small, Preset::Alone));
        d.set(Board::Strip, Some(vec![Placed::new(Widget::Clock, [16, 0], [4, 4])]));
        assert_eq!(d.get(small), [Placed::new(Widget::Clock, [0, 0], [4, 4])]);
        // Standing, a desktop with no layout for that goes by the strip's too.
        let lying = Desktop { strip: d.strip.clone(), ..Desktop::empty("Lying") };
        assert_eq!(lying.get(Board::of(480, 1280)), [Placed::new(Widget::Clock, [0, 0], [4, 4])]);
        assert_eq!(lying.source(Board::of(480, 1280)), Some(Board::Strip));
        // Its own stays as it is, whatever the strip does, and is only for its shape.
        let own = vec![Placed::new(Widget::Claude, [3, 0], [8, 4])];
        d.set(small, Some(own.clone()));
        d.set(Board::Strip, Some(Vec::new()));
        assert_eq!(d.get(small), own);
        assert!(d.get(Board::of(1600, 720)).is_empty());
        let text = toml::to_string(&d).unwrap();
        assert!(text.contains("[[panels.12x4]]"), "{text}");
        assert_eq!(toml::from_str::<Desktop>(&text).unwrap(), d);
        // Back to the built-in layout, though the strip was changed.
        d.reset(small, Some(Preset::Alone));
        assert_eq!(d.get(small), layout::default_layout(small, Preset::Alone));
        d.reset(small, None);
        assert!(d.get(small).is_empty());
    }
    use crate::layout::{Fit, Speed, Widget};

    fn two() -> Vec<Desktop> {
        builtin("Fleet", "This Mac", &Layouts::default())
    }

    #[test]
    fn desktops_that_take_turns_come_on_in_order() {
        let mut d = two();
        d.push(Desktop::empty("Photos"));
        d.push(Desktop { rotate: false, ..Desktop::empty("Stocks") });
        // Fleet, This Mac, Photos, then round again; never Stocks.
        assert_eq!(next_turn(&d, 0, true), Some(1));
        assert_eq!(next_turn(&d, 1, true), Some(2));
        assert_eq!(next_turn(&d, 2, true), Some(0));
        // Chosen to stay on, it stays.
        assert_eq!(next_turn(&d, 3, true), None);
        // With no machine answering the fleet's desktop shows This Mac, and This
        // Mac itself, showing the same, is passed over.
        assert_eq!(next_turn(&d, 2, false), Some(0));
        assert_eq!(next_turn(&d, 0, false), Some(2));
        // Only one that takes turns: none to go to.
        d[1].rotate = false;
        d[2].rotate = false;
        assert_eq!(next_turn(&d, 0, true), None);
        // Written only when it does not take turns.
        let text = toml::to_string(&d[1]).unwrap();
        assert!(text.contains("rotate = false"), "{text}");
        assert!(!toml::to_string(&d[0]).unwrap().contains("rotate"));
        let back: Desktop = toml::from_str("name = \"A\"").unwrap();
        assert!(back.rotate);
    }

    #[test]
    fn the_builtin_desktops_have_the_default_layouts() {
        let d = two();
        assert_eq!(d[0].get(Board::Strip), layout::default_layout(Board::Strip, Preset::Fleet));
        assert_eq!(d[1].get(Board::Standing), layout::default_layout(Board::Standing, Preset::Alone));
        assert_eq!(d[0].fallback, "This Mac");
        assert!(Desktop::empty("Photos").get(Board::Square).is_empty());
    }

    #[test]
    fn layouts_of_earlier_versions_move_into_the_builtin_desktops() {
        let text = "[[strip.fleet]]\nwidget = \"claude\"\nat = [0, 0]\nsize = [4, 4]\n\n\
                    [[square.alone]]\nwidget = \"clock\"\nat = [0, 0]\nsize = [4, 4]\n";
        let legacy: Layouts = toml::from_str(text).unwrap();
        let d = builtin("Fleet", "This Mac", &legacy);
        assert_eq!(d[0].get(Board::Strip), vec![Placed::new(Widget::Claude, [0, 0], [4, 4])]);
        assert_eq!(d[1].get(Board::Square), vec![Placed::new(Widget::Clock, [0, 0], [4, 4])]);
        // Pictures not changed then keep following the defaults.
        assert_eq!(d[0].standing, None);
        assert_eq!(d[1].get(Board::Strip), layout::default_layout(Board::Strip, Preset::Alone));
    }

    #[test]
    fn desktops_read_and_write_as_toml() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct File {
            desktops: Vec<Desktop>,
        }
        let mut d = two();
        d[0].set(Board::Strip, Some(vec![Placed::new(Widget::Stocks { symbols: vec!["AAPL".into()] }, [8, 0], [4, 2])]));
        let mut photos = Desktop::empty("Photos");
        let media = Widget::media("~/Pictures/Panel".into());
        photos.set(Board::Strip, Some(vec![Placed::new(media, [0, 0], [20, 4])]));
        let fit = Widget::Media { path: String::new(), seconds: 30, fit: Fit::Whole, shuffle: true, speed: Speed::new(1.5) };
        photos.set(Board::Square, Some(vec![Placed::new(fit, [0, 0], [4, 4])]));
        d.push(photos);
        let file = File { desktops: d };
        let text = toml::to_string(&file).unwrap();
        assert!(text.contains("[[desktops]]\nname = \"Fleet\"\nfallback = \"This Mac\"\npreset = \"fleet\"\nbuiltin = true"), "{text}");
        assert!(text.contains("[[desktops.strip]]\nwidget = \"stocks\""), "{text}");
        // Options at their defaults are left out.
        assert!(text.contains("path = \"~/Pictures/Panel\"\nat = [0, 0]"), "{text}");
        assert!(text.contains("seconds = 30") && text.contains("fit = \"whole\"") && text.contains("shuffle = true") && text.contains("speed = 1.5"), "{text}");
        // Pictures not changed are not written.
        assert!(!text.contains("standing"), "{text}");
        assert_eq!(toml::from_str::<File>(&text).unwrap(), file);
        // A widget not understood is left out, not the desktop.
        let text = "[[desktops]]\nname = \"A\"\n[[desktops.strip]]\nwidget = \"teapot\"\nat = [0, 0]\nsize = [2, 2]\n\
                    [[desktops.strip]]\nwidget = \"clock\"\nat = [2, 0]\nsize = [2, 2]\n";
        let read: File = toml::from_str(text).unwrap();
        assert_eq!(read.desktops[0].get(Board::Strip), vec![Placed::new(Widget::Clock, [2, 0], [2, 2])]);
    }

    #[test]
    fn the_fleet_desktop_falls_back_while_no_machine_answers() {
        let d = two();
        assert_eq!(shown(&d, 0, true), 0);
        assert_eq!(shown(&d, 0, false), 1);
        assert_eq!(shown(&d, 1, false), 1);
        // A fallback that names no desktop is ignored.
        let mut lost = two();
        lost[0].fallback = "Gone".into();
        assert_eq!(shown(&lost, 0, false), 0);
        assert_eq!(find(&d, "This Mac"), 1);
        assert_eq!(find(&d, "Gone"), 0);
    }

    #[test]
    fn stepping_passes_over_desktops_that_would_show_the_same() {
        let mut d = two();
        d.push(Desktop::empty("Photos"));
        assert_eq!(step(&d, 0, 1, true), 1);
        assert_eq!(step(&d, 2, 1, true), 0);
        assert_eq!(step(&d, 0, -1, true), 2);
        // No machine answers: Fleet would show This Mac, so from This Mac it is passed over.
        assert_eq!(step(&d, 1, 1, false), 2);
        // Onwards from Photos, Fleet is chosen, and shows This Mac until the machines answer.
        assert_eq!(step(&d, 2, 1, false), 0);
        assert_eq!(step(&d, 1, -1, false), 2);
        // Only Fleet and This Mac: nothing else to show.
        assert_eq!(step(&two(), 1, 1, false), 1);
    }

    #[test]
    fn the_command_line_asks_for_a_desktop() {
        let mut d = two();
        d.push(Desktop::empty("照片"));
        d.push(Desktop::empty("FLEET"));
        assert_eq!(asked(&d, 0, "next", true), Some(1));
        assert_eq!(asked(&d, 0, "previous", true), Some(3));
        // Without machines, Fleet would show This Mac again.
        assert_eq!(asked(&d, 1, "previous", false), Some(3));
        assert_eq!((asked(&d, 0, "照片", true), asked(&d, 0, "this mac", true)), (Some(2), Some(1)));
        assert_eq!((asked(&d, 0, "FLEET", true), asked(&d, 1, "fleet", true)), (Some(3), Some(0)));
        assert_eq!(asked(&d, 0, "Gone", true), None);
    }

    #[test]
    fn adding_renaming_moving_and_removing() {
        let mut d = two();
        let i = add(&mut d, 0, Desktop::empty(" This Mac "));
        assert_eq!((i, d[1].name.as_str()), (1, "This Mac 2"));
        // FleetStrip's own keep their names.
        assert!(!rename(&mut d, 2, "Mac"));
        assert_eq!(d[2].name, "This Mac");
        assert!(rename(&mut d, 1, "Mac"));
        assert!(!rename(&mut d, 1, "  "));
        // The fallback follows the rename.
        set_fallback(&mut d, 0, Some(1));
        assert!(rename(&mut d, 1, "This Mac"));
        assert_eq!((d[1].name.as_str(), d[0].fallback.as_str()), ("This Mac 2", "This Mac 2"));
        assert!(rename(&mut d, 1, "Mac 2"));
        assert_eq!(d[0].fallback, "Mac 2");
        set_fallback(&mut d, 0, Some(2));
        assert_eq!(shift(&mut d, 1, -1), 0);
        assert_eq!(d[0].name, "Mac 2");
        assert_eq!(shift(&mut d, 0, -1), 0);
        set_fallback(&mut d, 0, Some(2));
        assert_eq!(d[0].fallback, "This Mac");
        set_fallback(&mut d, 0, Some(0));
        assert_eq!(d[0].fallback, "");
        // This Mac is FleetStrip's own and stays; Mac 2, added, goes.
        assert!(!deletable(&d, 2) && deletable(&d, 0));
        assert_eq!(remove(&mut d, 2), 2);
        assert_eq!(d.len(), 3);
        // Removing Mac 2 drops Fleet's fallback to it.
        set_fallback(&mut d, 1, Some(0));
        assert_eq!(remove(&mut d, 0), 0);
        assert_eq!((d[0].name.as_str(), d[0].fallback.as_str()), ("Fleet", ""));
        // FleetStrip's own two stay, and so does the last one of a user's own.
        assert_eq!(remove(&mut d, 0), 0);
        assert_eq!(d.len(), 2);
        let mut one = vec![Desktop::empty("A")];
        assert!(!deletable(&one, 0));
        remove(&mut one, 0);
        assert_eq!(one.len(), 1);
        // A copy of one of FleetStrip's own is the user's.
        let copy = d[0].clone();
        let i = add(&mut d, 0, copy);
        assert!(d[0].builtin && !d[i].builtin && deletable(&d, i));
    }

    #[test]
    fn fleetstrip_s_own_desktops_get_their_names_back() {
        let mut d = builtin("Fleet", "ThisMac", &Layouts::default());
        d.push(Desktop { fallback: "ThisMac".into(), ..Desktop::empty("Local") });
        let changed = keep_own_names(&mut d);
        let names: Vec<_> = d.iter().map(|d| (d.name.as_str(), d.fallback.as_str())).collect();
        // The user's own Local makes way, and fallbacks follow both.
        assert_eq!(names, [("Fleet", "Local"), ("Local", ""), ("Local 2", "Local")]);
        assert_eq!(changed, [("Local".to_string(), "Local 2".to_string()), ("ThisMac".to_string(), "Local".to_string())]);
        assert!(keep_own_names(&mut d).is_empty());
        // A copy is the user's own, and keeps its name.
        let copy = d[1].clone();
        add(&mut d, 1, copy);
        assert!(keep_own_names(&mut d).is_empty());
    }

    #[test]
    fn resetting_goes_back_to_a_preset_or_empties() {
        let mut d = two();
        d[0].set(Board::Strip, Some(vec![]));
        d[0].reset(Board::Strip, Some(Preset::Fleet));
        assert_eq!(d[0].strip, None);
        d[0].reset(Board::Strip, Some(Preset::Alone));
        assert_eq!(d[0].get(Board::Strip), layout::default_layout(Board::Strip, Preset::Alone));
        d[0].reset(Board::Strip, None);
        assert_eq!(d[0].strip, Some(vec![]));
    }
}
