//! What the gallery's window shows on Linux and Windows, where all in it is
//! drawn here, as on the panel: the previews of the widgets, which scroll, each
//! with its name and a choice of sizes under it, and a line at the foot that
//! says what to do. The window itself, and what the mouse does in it, is each
//! system's own.
//!
//! Places in the window are in points from its top left; those of the previews
//! from the top left of all of them.

use crate::floating::Frame;
use crate::gallery::{self, Flow, Shown};
use crate::layout::Kind;
use crate::render::text::Weight;
use crate::render::{Canvas, Rect, Style};
use crate::snapshot::Sample;
use crate::theme::Theme;
use std::cell::{Cell, RefCell};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// How far the mouse goes with a preview held, in points, before it carries the widget instead of clicking it.
pub const CLICK: f64 = 4.0;
/// How large the widget carried is, of its size on the layout, and how opaque, in percent:
/// where it would land shows round it, and what is under it through it.
const CARRIED: f64 = 0.9;
pub const OPAQUE: u32 = 80;
/// How high the line at the window's foot is, in points.
const FOOT: f64 = 32.0;
/// How wide the choice of sizes is, at the right end of a preview's name.
const CHOICE: f64 = 58.0;
/// The bar that scrolls, at the right edge: its width with the room beside it, and the least it is high.
const BAR: f64 = 12.0;
const BAR_LEAST: f64 = 30.0;
/// How far one notch of the wheel scrolls, in points.
pub const NOTCH: f64 = 90.0;
/// The corner radius of a card with the unit of nothing round it, in units of the layout.
const CORNER: f64 = 23.0;

/// A preview with its name under it and its sizes to choose from.
pub struct Tile {
    pub kind: Kind,
    name: &'static str,
    pub sizes: Vec<[u8; 2]>,
    pub size: [u8; 2],
    picture: Option<Pixmap>,
}

/// What of the window is under the mouse, or held by it: tiles by their number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Preview(usize),
    Sizes(usize),
    Bar,
}

/// What came of following a change to how the gallery looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    /// Other widgets or words: what is dragged is to be let go.
    Anew,
    /// Other colours or fonts.
    Dressed,
    Same,
}

/// The previews, as the window shows them now. Nothing in a RefCell stays borrowed when a function returns.
pub struct Previews {
    pub shown: RefCell<Shown>,
    sample: RefCell<Sample>,
    /// The tiles of each group, one after another, and how many each has.
    pub tiles: RefCell<Vec<Tile>>,
    groups: Cell<[usize; 3]>,
    pub flow: RefCell<Flow>,
    /// The window's inside in pixels, and pixels per point.
    inside: Cell<(u32, u32)>,
    pub scale: Cell<f64>,
    pub scrolled: Cell<f64>,
    canvas: RefCell<Option<Canvas>>,
    /// What is wrong, said at the window's foot; None for what to do there.
    problem: RefCell<Option<String>>,
    pub hot: Cell<Option<Part>>,
    /// The part the mouse holds, which stays lit wherever that goes.
    pub held: Cell<Option<Part>>,
    /// Has the window drawn anew.
    redraw: Box<dyn Fn()>,
}

impl Previews {
    pub fn new(shown: &Shown, scale: f64, redraw: impl Fn() + 'static) -> Self {
        Self {
            shown: RefCell::new(shown.clone()),
            sample: RefCell::new(Sample::new(shown.lang)),
            tiles: RefCell::default(),
            groups: Cell::new([0; 3]),
            flow: RefCell::default(),
            inside: Cell::new((1, 1)),
            scale: Cell::new(scale),
            scrolled: Cell::new(0.0),
            canvas: RefCell::new(None),
            problem: RefCell::new(None),
            hot: Cell::new(None),
            held: Cell::new(None),
            redraw: Box::new(redraw),
        }
    }

    /// The part of the window the previews show in, in points.
    pub fn view(&self) -> (f64, f64) {
        let ((w, h), k) = (self.inside.get(), self.scale.get());
        (w as f64 / k, (h as f64 / k - FOOT).max(1.0))
    }

    /// Makes the tiles anew, for the picture edited and the language.
    pub fn make(&self) {
        let (board, t) = {
            let shown = self.shown.borrow();
            (shown.board, shown.lang.strings())
        };
        let (mut tiles, mut counts) = (Vec::new(), [0; 3]);
        for (count, (_, kinds)) in counts.iter_mut().zip(gallery::groups(t)) {
            for &kind in kinds {
                let Some(size) = gallery::first_size(kind, board) else { continue };
                tiles.push(Tile { kind, name: (t.widget_name)(kind), sizes: gallery::sizes(kind, board), size, picture: None });
                *count += 1;
            }
        }
        self.tiles.replace(tiles);
        self.groups.set(counts);
        self.scrolled.set(0.0);
        self.hot.set(None);
        self.lay_out();
    }

    /// The window's inside has this size now, in pixels.
    pub fn resize(&self, inside: (u32, u32)) {
        self.inside.set((inside.0.max(1), inside.1.max(1)));
        self.lay_out();
    }

    /// The window is on a screen of another scale.
    pub fn rescale(&self, scale: f64) {
        self.scale.set(scale);
        self.canvas.replace(None);
        self.forget_pictures();
    }

    /// Puts everything where it goes in the width there is.
    fn lay_out(&self) {
        let board = self.shown.borrow().board;
        let sizes: Vec<(f64, f64)> = self.tiles.borrow().iter().map(|t| gallery::preview_size(t.size, board, gallery::SCALE)).collect();
        let mut rest = &sizes[..];
        let mut groups = Vec::new();
        for n in self.groups.get() {
            let (group, later) = rest.split_at(n);
            groups.push(group.to_vec());
            rest = later;
        }
        self.flow.replace(gallery::flow(self.view().0, &groups));
        self.scroll_to(self.scrolled.get());
        (self.redraw)();
    }

    /// How far the previews can be scrolled.
    pub fn most(&self) -> f64 {
        (self.flow.borrow().height - self.view().1).max(0.0)
    }

    pub fn scroll_to(&self, y: f64) {
        let y = y.clamp(0.0, self.most());
        if self.scrolled.replace(y) != y {
            (self.redraw)();
        }
    }

    /// The bar is held, and went this far, in points, from where the previews were `scrolled`.
    pub fn drag_bar(&self, scrolled: f64, gone: f64) {
        let h = self.view().1;
        self.scroll_to(scrolled + gone * self.most() / (h - self.bar_long()).max(1.0));
    }

    fn bar_long(&self) -> f64 {
        let h = self.view().1;
        (h * h / self.flow.borrow().height).max(BAR_LEAST)
    }

    /// Where the bar is that scrolls; None where all is in view.
    fn bar(&self) -> Option<Rect> {
        let (w, h) = self.view();
        if self.flow.borrow().height <= h {
            return None;
        }
        let long = self.bar_long();
        let y = (h - long) * self.scrolled.get() / self.most().max(1.0);
        Some(Rect::new((w - BAR + 3.0) as f32, y as f32 + 3.0, BAR as f32 - 6.0, long as f32 - 6.0))
    }

    /// What of the window is at this point of it.
    pub fn part_at(&self, (x, y): (f64, f64)) -> Option<Part> {
        let (w, h) = self.view();
        if x < 0.0 || y < 0.0 || x >= w || y >= h {
            return None;
        }
        if x >= w - BAR && self.bar().is_some() {
            return Some(Part::Bar);
        }
        let y = y + self.scrolled.get();
        let (flow, tiles) = (self.flow.borrow(), self.tiles.borrow());
        flow.previews.iter().zip(tiles.iter()).enumerate().find_map(|(i, ((preview, name), tile))| {
            if preview.contains(x, y) {
                Some(Part::Preview(i))
            } else if tile.sizes.len() > 1 && choice(name).contains(x, y) {
                Some(Part::Sizes(i))
            } else {
                None
            }
        })
    }

    pub fn light(&self, part: Option<Part>) {
        if self.hot.replace(part) != part {
            (self.redraw)();
        }
    }

    pub fn hold(&self, part: Option<Part>) {
        if self.held.replace(part) != part {
            (self.redraw)();
        }
    }

    /// The window's inside as it looks now: its size in pixels, and those in
    /// the order both systems take them in, blue first, opaque.
    pub fn draw(&self) -> Option<(u32, u32, Vec<[u8; 4]>)> {
        let (pixels, k) = (self.inside.get(), self.scale.get());
        let shown = self.shown.borrow().clone();
        let (t, th) = (shown.lang.strings(), Theme::get(shown.look.mode));
        let mut canvas = self.canvas.borrow_mut();
        if canvas.as_ref().is_none_or(|c| (c.pixmap.width(), c.pixmap.height()) != pixels) {
            let units = ((pixels.0 as f64 / k).ceil() as u32, (pixels.1 as f64 / k).ceil() as u32);
            *canvas = Canvas::sized(units, pixels).map_err(|e| eprintln!("FleetStrip: cannot draw the gallery: {e}")).ok();
        }
        let c = canvas.as_mut()?;
        c.set_theme(th);
        c.set_fonts(&shown.look.font);
        let (w, h) = self.view();
        let all = Rect::new(0.0, 0.0, pixels.0 as f32, pixels.1 as f32);
        c.fill_rect(all, th.background_bottom);
        let up = self.scrolled.get();
        let in_view = |f: &Frame| f.y + f.h > up && f.y < up + h;
        let flow = self.flow.borrow();
        for (at, (title, _)) in flow.titles.iter().zip(gallery::groups(t)).filter(|(at, _)| in_view(at)) {
            c.text_max(title, at.x as f32, (at.y - up) as f32 + 15.0, Style::new(15.0).bold(), at.w as f32);
        }
        let hot = self.held.get().or(self.hot.get());
        let mut tiles = self.tiles.borrow_mut();
        for (i, ((preview, name), tile)) in flow.previews.iter().zip(tiles.iter_mut()).enumerate() {
            if !in_view(&Frame { h: preview.h + name.h + 8.0, ..*preview }) {
                continue;
            }
            if tile.picture.is_none() {
                match self.sample.borrow().widget(tile.kind, tile.size, shown.board, (gallery::SCALE * k) as f32, &shown.look) {
                    Ok(p) => tile.picture = Some(p),
                    Err(e) => eprintln!("FleetStrip: cannot draw {:?} for the gallery: {e}", tile.kind),
                }
            }
            if let Some(p) = &tile.picture {
                let (x, y) = ((preview.x * k).round(), ((preview.y - up) * k).round());
                // The preview may be shown smaller than it is, to fit the window.
                let fit = preview.w * k / p.width() as f64;
                let (fit, quality) = if fit > 0.99 { (1.0, FilterQuality::Nearest) } else { (fit, FilterQuality::Bilinear) };
                let paint = PixmapPaint { quality, ..Default::default() };
                c.pixmap.draw_pixmap(0, 0, p.as_ref(), &paint, Transform::from_row(fit as f32, 0.0, 0.0, fit as f32, x as f32, y as f32), None);
            }
            if hot == Some(Part::Preview(i)) {
                let whole = gallery::preview_size(tile.size, shown.board, 1.0).0;
                let r = Rect::new(preview.x as f32, (preview.y - up) as f32, preview.w as f32, preview.h as f32);
                c.outline(r.inset(1.0, 1.0), (CORNER * preview.w / whole) as f32, th.cpu, 2.0);
            }
            let line = (name.y - up) as f32 + 14.0;
            let several = tile.sizes.len() > 1;
            let room = name.w - if several { CHOICE } else { 0.0 };
            c.text_max(tile.name, name.x as f32, line, Style::new(12.5).color(th.ink2), room as f32);
            if several {
                let at = choice(name);
                let ink = if hot == Some(Part::Sizes(i)) { th.cpu } else { th.ink3 };
                let right = (at.x + at.w) as f32;
                c.text(&format!("{} × {}", tile.size[0], tile.size[1]), right - 12.0, line, Style::new(12.0).color(ink).right());
                let (x, y) = (right - 7.0, line - 5.5);
                c.polygon(&[(x, y), (x + 7.0, y), (x + 3.5, y + 4.5)], ink);
            }
        }
        if let Some(bar) = self.bar() {
            let held = hot == Some(Part::Bar);
            c.pill(bar, if held { th.ink2 } else { th.ink3.alpha(0.6) }, None);
        }
        // The foot, over what scrolls by.
        c.fill_rect(Rect::new(0.0, h as f32, all.w, FOOT as f32 + 2.0), th.background_bottom);
        c.fill_rect(Rect::new(0.0, h as f32, all.w, 1.0), th.grid);
        let problem = self.problem.borrow();
        let (words, ink) = problem.as_deref().map_or((t.gallery_hint, th.ink3), |p| (p, th.warning_text));
        let room = w as f32 - 40.0;
        let wide = c.text_width(words, 12.5, Weight::Medium).min(room);
        c.text_max(words, (w as f32 - wide) / 2.0, h as f32 + 20.5, Style::new(12.5).color(ink), room);
        Some((pixels.0, pixels.1, c.pixmap.pixels().iter().map(|p| [p.blue(), p.green(), p.red(), 255]).collect()))
    }

    /// The picture drawn last.
    #[cfg(test)]
    pub fn save(&self, path: &std::path::Path) {
        self.canvas.borrow().as_ref().unwrap().pixmap.save_png(path).unwrap();
    }

    /// Lets the pictures go, to be drawn anew.
    fn forget_pictures(&self) {
        for tile in self.tiles.borrow_mut().iter_mut() {
            tile.picture = None;
        }
        (self.redraw)();
    }

    /// The sizes preview `i` can have, and the one it has; and the corner of
    /// the window under the right end of the choice, for a menu to hang from.
    pub fn sizes(&self, i: usize) -> Option<(Vec<[u8; 2]>, [u8; 2], (f64, f64))> {
        let at = choice(&self.flow.borrow().previews.get(i)?.1);
        let tiles = self.tiles.borrow();
        let tile = tiles.get(i)?;
        Some((tile.sizes.clone(), tile.size, (at.x + at.w, at.y + at.h - self.scrolled.get())))
    }

    pub fn set_size(&self, i: usize, size: [u8; 2]) {
        if let Some(t) = self.tiles.borrow_mut().get_mut(i) {
            (t.size, t.picture) = (size, None);
        }
        self.lay_out();
        // The name goes last, as the choice of sizes beside it is where the mouse is.
        let (preview, name) = self.flow.borrow().previews[i];
        let h = self.view().1;
        let y = self.scrolled.get().min(preview.y - 8.0).max(name.y + name.h + 8.0 - h);
        self.scroll_to(y);
    }

    /// The widget preview `i` is of.
    pub fn widget(&self, i: usize) -> Option<(Kind, [u8; 2])> {
        self.tiles.borrow().get(i).map(|t| (t.kind, t.size))
    }

    /// A picture of preview `i` for the mouse to carry, nearly as large as the
    /// widget is on the layout, and where in it, in pixels, the mouse holds it
    /// that took the preview at this point of the window.
    pub fn carried(&self, i: usize, (x, y): (f64, f64)) -> Option<(Pixmap, (f64, f64))> {
        let (kind, size) = self.widget(i)?;
        let preview = self.flow.borrow().previews[i].0;
        let y = y + self.scrolled.get();
        let picture = {
            let shown = self.shown.borrow();
            let k = shown.fraction * CARRIED * self.scale.get();
            self.sample.borrow().widget(kind, size, shown.board, k as f32, &shown.look)
        };
        let picture = picture.map_err(|e| eprintln!("FleetStrip: cannot draw {kind:?} to be carried: {e}")).ok()?;
        let held = ((x - preview.x) / preview.w * picture.width() as f64, (y - preview.y) / preview.h * picture.height() as f64);
        Some((picture, held))
    }

    /// Brings the previews up to date with `shown`.
    pub fn follow(&self, shown: &Shown) -> Followed {
        let was = self.shown.replace(shown.clone());
        if was.lang != shown.lang {
            self.sample.replace(Sample::new(shown.lang));
        }
        if was.lang != shown.lang || was.board != shown.board {
            self.problem.replace(None);
            self.make();
            Followed::Anew
        } else if was.look != shown.look {
            self.forget_pictures();
            Followed::Dressed
        } else {
            Followed::Same
        }
    }

    /// Says what is wrong at the window's foot, or what to do there (None).
    pub fn say(&self, problem: Option<&str>) {
        self.problem.replace(problem.map(str::to_string));
        (self.redraw)();
    }
}

/// Where the choice of sizes is on the line with a preview's name.
fn choice(name: &Frame) -> Frame {
    Frame { x: name.x + name.w - CHOICE, w: CHOICE, ..*name }
}

/// A frame with y growing the other way, as `gallery::place` takes it.
pub fn flipped(f: Frame) -> Frame {
    Frame { y: -(f.y + f.h), ..f }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::layout::Board;
    use crate::snapshot::Look;
    use crate::theme::Mode;
    use std::rc::Rc;

    #[test]
    fn previews_are_found_sized_and_scrolled() {
        let shown = Shown { lang: Lang::ZhHans, board: Board::Strip, fraction: 0.5, look: Look { mode: Mode::Dark, fahrenheit: false, red_rises: true, font: Default::default() } };
        let drawn = Rc::new(Cell::new(0));
        let count = drawn.clone();
        let p = Previews::new(&shown, 2.0, move || count.set(count.get() + 1));
        p.resize((2000, 960));
        p.make();
        let (preview, name) = p.flow.borrow().previews[0];
        assert_eq!(p.part_at((preview.x + 20.0, preview.y + 20.0)), Some(Part::Preview(0)));
        assert_eq!(p.part_at((name.x + name.w - 10.0, name.y + 8.0)), Some(Part::Sizes(0)));
        assert_eq!((p.part_at((995.0, 10.0)), p.part_at((10.0, 470.0)), p.part_at((-1.0, 10.0))), (Some(Part::Bar), None, None));
        // What is lit is drawn anew, once.
        let before = drawn.get();
        p.light(Some(Part::Preview(0)));
        p.light(Some(Part::Preview(0)));
        assert_eq!(drawn.get(), before + 1);
        // The whole way down, and no further; the bar goes that far with the mouse.
        p.scroll_to(1e6);
        assert_eq!(p.scrolled.get(), p.most());
        p.drag_bar(0.0, 1e6);
        assert_eq!(p.scrolled.get(), p.most());
        p.scroll_to(0.0);
        // Another size is another preview, and all of it stays in view.
        let (sizes, now, _) = p.sizes(0).unwrap();
        let other = *sizes.iter().find(|s| **s != now).unwrap();
        p.set_size(0, other);
        assert_eq!(p.widget(0).unwrap().1, other);
        // Carried, it is held where the preview was.
        let (preview, _) = p.flow.borrow().previews[0];
        let (picture, held) = p.carried(0, (preview.x + preview.w / 2.0, preview.y + preview.h / 2.0 - p.scrolled.get())).unwrap();
        let near = |a: f64, b: u32| (a - b as f64 / 2.0).abs() < 1e-6;
        assert!(near(held.0, picture.width()) && near(held.1, picture.height()), "{held:?}");
        p.say(Some("!"));
        let (w, h, pixels) = p.draw().unwrap();
        assert_eq!((w, h, pixels.len()), (2000, 960, 2000 * 960));
        // A picture of all of it, if one is asked for.
        if let Some(path) = std::env::var_os("FLEETSTRIP_TEST_PICTURE") {
            p.save(path.as_ref());
        }
        // Another picture has other sizes to choose from.
        assert_eq!(p.follow(&shown), Followed::Same);
        assert_eq!(p.follow(&Shown { board: Board::Square, ..shown }), Followed::Anew);
        assert!(p.tiles.borrow().iter().all(|t| t.sizes.iter().all(|s| s[0] <= 4)));
    }
}
