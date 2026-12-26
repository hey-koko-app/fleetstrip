//! The pictures: the widgets of a layout on their grid, what the layout
//! editor shows over them, and a calibration picture. In either theme and any
//! language of `i18n`.

use crate::floating::Badge;
use crate::i18n::Strings;
use crate::layout::{self, Board, Placed, Widget};
use crate::render::{Canvas, Rect, Style, Weight};
use crate::widgets::{self, Data};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 400;
/// Side of the square picture, in the strip's units: at the same scale both
/// show text at the same size.
pub const SQUARE: u32 = 400;

fn s(size: f32) -> Style {
    Style::new(size)
}

/// Whether the picture is taller than wide: for a panel mounted on its end.
fn standing(c: &Canvas) -> bool {
    c.height() > c.width()
}

/// The widgets of `items`, each in its cells.
pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, board: Board, items: &[Placed]) {
    cards(c, t, d, board, layout::arrange(board, items));
}

/// The widgets of the layout being edited, each in `rects`: in its cells, or
/// on its way there. The one selected, which is the one dragged, goes over the
/// others on its way.
pub fn draw_edit(c: &mut Canvas, t: &Strings, d: &Data, view: &EditView, rects: &[Rect]) {
    let mut placed: Vec<(&Placed, Rect)> = view.items.iter().zip(rects.iter().copied()).collect();
    if let Some(i) = view.selected.filter(|&i| i < placed.len()) {
        let top = placed.remove(i);
        placed.push(top);
    }
    cards(c, t, d, view.board, placed);
}

/// The widgets, each in its rectangle.
fn cards(c: &mut Canvas, t: &Strings, d: &Data, board: Board, placed: Vec<(&Placed, Rect)>) {
    let pinned: Vec<&str> = placed
        .iter()
        .filter_map(|(p, _)| match &p.widget {
            Widget::Machine { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    // Cards are redrawn only when the layout, or what decides their borders, changes.
    let mut hasher = DefaultHasher::new();
    for (p, r) in &placed {
        p.hash(&mut hasher);
        (r.x.to_bits(), r.y.to_bits()).hash(&mut hasher);
    }
    let mut key = format!("{board:?} {:x}", hasher.finish());
    for (p, r) in &placed {
        key.push(' ');
        widgets::chrome(&p.widget, d, &pinned, *r, &mut key);
    }
    c.begin(&key);
    for (p, r) in placed {
        widgets::draw(c, t, d, &p.widget, &pinned, r);
    }
}

// MARK: Editing

/// What the mouse is over in the layout editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Widget(usize),
    /// The handle on a widget's corner.
    Handle(usize),
    /// The button in a widget's top-right corner that removes it.
    Close(usize),
    Cell([u8; 2]),
}

/// What the layout editor shows: the layout being changed, what the mouse is
/// over, and the widget being moved or resized.
#[derive(Clone, Debug, PartialEq)]
pub struct EditView {
    pub board: Board,
    /// The desktop whose layout this is, by its place in the list.
    pub desktop: usize,
    pub items: Vec<Placed>,
    pub selected: Option<usize>,
    pub hover: Option<Hover>,
    /// Where the widget at this index, or a new one (None), would go, at what size, and whether it fits there.
    pub ghost: Option<(Option<usize>, [u8; 2], [u8; 2], bool)>,
}

impl EditView {
    /// Where each widget is drawn when it is in its cells.
    pub fn rects(&self) -> Vec<Rect> {
        self.items.iter().map(|p| self.board.rect(p.at, p.size)).collect()
    }
}

/// How long widgets of the layout being edited take to slide to other cells.
pub const EDIT_SLIDE: Duration = Duration::from_millis(300);

/// Widgets of the layout being edited sliding to other cells: since when,
/// and where each was drawn then.
#[derive(Clone, Debug, Default)]
pub struct Slide(Option<(Instant, Vec<Rect>)>);

impl Slide {
    /// Where each widget of `view` is drawn at `now`: in its cells, or on its way there.
    pub fn rects(&self, view: &EditView, now: Instant) -> Vec<Rect> {
        let to = view.rects();
        let Some((since, from)) = self.0.as_ref().filter(|(_, from)| from.len() == to.len()) else { return to };
        let p = (now.saturating_duration_since(*since).as_secs_f32() / EDIT_SLIDE.as_secs_f32()).min(1.0);
        // Easing in and out along a sine, as desktops slide; edges on whole units, to stay sharp.
        let k = (1.0 - (std::f32::consts::PI * p).cos()) / 2.0;
        let at = |a: f32, b: f32| (a + (b - a) * k).round();
        from.iter()
            .zip(to)
            .map(|(f, t)| {
                let (x, y) = (at(f.x, t.x), at(f.y, t.y));
                Rect::new(x, y, at(f.max_x(), t.max_x()) - x, at(f.max_y(), t.max_y()) - y)
            })
            .collect()
    }

    /// When the widgets on their way get there.
    pub fn until(&self) -> Option<Instant> {
        self.0.as_ref().map(|(since, _)| *since + EDIT_SLIDE)
    }

    /// The layout edited went from `old` to `new` at `now`: widgets in other
    /// cells slide there from where they are drawn. Nothing slides once
    /// widgets come, go, change size or become others, as in another picture.
    pub fn next(&mut self, old: Option<&EditView>, new: Option<&EditView>, now: Instant) {
        let (Some(old), Some(new)) = (old, new) else {
            self.0 = None;
            return;
        };
        let same = old.board == new.board
            && old.desktop == new.desktop
            && old.items.len() == new.items.len()
            && old.items.iter().zip(&new.items).all(|(a, b)| a.widget == b.widget && a.size == b.size);
        if !same {
            self.0 = None;
        } else if old.items.iter().zip(&new.items).any(|(a, b)| a.at != b.at) {
            self.0 = Some((now, self.rects(old, now)));
        }
    }
}

/// Over the widgets, each drawn in `rects`: the free cells, a handle on each
/// widget's corner to resize it, the edge of what the mouse is over, and
/// where a widget being dragged would land.
pub fn overlay(c: &mut Canvas, view: &EditView, rects: &[Rect]) {
    let th = c.theme();
    let board = view.board;
    let (cols, rows) = board.grid();
    let accent = th.cpu;
    let apart = |a: &Rect, b: &Rect| a.max_x() <= b.x || b.max_x() <= a.x || a.max_y() <= b.y || b.max_y() <= a.y;
    for y in 0..rows {
        for x in 0..cols {
            let r = board.rect([x, y], [1, 1]);
            // Not under a widget still on its way.
            if layout::widget_at(&view.items, [x, y]).is_none() && rects.iter().all(|w| apart(&r, w)) {
                if view.hover == Some(Hover::Cell([x, y])) {
                    c.pill(r, accent.alpha(0.12), Some(16.0));
                    c.outline(r, 16.0, accent, 1.5);
                } else {
                    c.outline(r, 16.0, th.ink3.alpha(0.45), 1.5);
                }
            }
        }
    }
    for (i, (p, &r)) in view.items.iter().zip(rects).enumerate() {
        if !board.holds(p.at, p.size) {
            continue;
        }
        let hovered = matches!(view.hover, Some(Hover::Widget(h) | Hover::Handle(h) | Hover::Close(h)) if h == i);
        if view.selected == Some(i) {
            c.outline(r, 22.0, accent, 3.0);
        } else if hovered {
            c.outline(r, 22.0, accent, 1.5);
        }
        // The corner handle, larger under the mouse.
        let big = view.hover == Some(Hover::Handle(i));
        let (hx, hy) = (r.max_x() - 13.0, r.max_y() - 13.0);
        c.dot(hx, hy, if big { 13.0 } else { 10.0 }, th.card_bottom, false);
        c.dot(hx, hy, if big { 10.0 } else { 7.0 }, accent, false);
        // Under the mouse, a button to remove it, as large as the handle;
        // larger and red under the mouse itself.
        if hovered {
            let (cx, cy) = crate::editor::close_button(r);
            let on = view.hover == Some(Hover::Close(i));
            let (fill, mark) = if on { (th.critical, crate::theme::Rgba::hex(0xFFFFFF)) } else { (th.ink3, th.card_bottom) };
            c.dot(cx, cy, if on { 13.0 } else { 10.0 }, th.card_bottom, false);
            c.dot(cx, cy, if on { 10.0 } else { 7.0 }, fill, false);
            let k = if on { 3.5 } else { 2.5 };
            c.line(cx - k, cy - k, cx + k, cy + k, 1.5, mark);
            c.line(cx - k, cy + k, cx + k, cy - k, 1.5, mark);
        }
    }
    if let Some((i, at, size, ok)) = view.ghost {
        if let Some(&from) = i.and_then(|i| rects.get(i)) {
            c.pill(from, th.background_bottom.alpha(0.6), Some(22.0));
        }
        let to = board.rect(at, size);
        let color = if ok { accent } else { th.critical };
        c.pill(to, color.alpha(0.16), Some(22.0));
        c.outline(to, 22.0, color, 3.0);
    }
}

/// The floating window's picture at `(w, h)` pixels, cut to round corners, with a
/// border over its edge, where the system does not do that itself.
pub fn framed(picture: &tiny_skia::Pixmap, (w, h): (u32, u32), radius: f32, line: f32, theme: &crate::theme::Theme) -> Option<tiny_skia::Pixmap> {
    use crate::render::{Rect, rounded};
    use tiny_skia::{FillRule, FilterQuality, Paint, Pattern, Pixmap, SpreadMode, Stroke, Transform};
    let near = |a: u32, b: u32| a.abs_diff(b) <= 1;
    // A pixel more or less is how either was rounded: then the picture's own size, to be sharp.
    let exact = near(w, picture.width()) && near(h, picture.height());
    let (w, h) = if exact { (picture.width(), picture.height()) } else { (w, h) };
    let mut out = Pixmap::new(w, h)?;
    let fit = Transform::from_scale(w as f32 / picture.width() as f32, h as f32 / picture.height() as f32);
    let quality = if exact { FilterQuality::Nearest } else { FilterQuality::Bilinear };
    let mut paint = Paint { shader: Pattern::new(picture.as_ref(), SpreadMode::Pad, quality, 1.0, fit), anti_alias: true, ..Default::default() };
    let all = Rect::new(0.0, 0.0, w as f32, h as f32);
    out.fill_path(&rounded(all, radius)?, &paint, FillRule::Winding, Transform::identity(), None);
    let half = line / 2.0;
    let edge = Rect::new(half, half, all.w - line, all.h - line);
    paint.set_color(theme.outline.color());
    out.stroke_path(&rounded(edge, radius - half)?, &paint, &Stroke { width: line, ..Default::default() }, Transform::identity(), None);
    Some(out)
}

/// A button on a corner of the floating window: round like a widget's close
/// button, but larger, `floating::BADGE` points across and drawn at `scale`
/// pixels per point, with a ring in the window's border colour so it stands
/// apart from what is behind it. A cross closes, and is red while `lit`, under
/// the mouse; an arrow along the diagonal resizes, and is blue then; a plus
/// opens the gallery of widgets, and is green then.
pub fn badge(kind: Badge, th: &crate::theme::Theme, lit: bool, scale: f32) -> Option<tiny_skia::Pixmap> {
    use crate::theme::Rgba;
    use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let size = crate::floating::BADGE as f32;
    let px = (size * scale).round().max(1.0) as u32;
    let mut p = Pixmap::new(px, px)?;
    let t = Transform::from_scale(scale, scale);
    let paint = |c: Rgba| {
        let mut p = Paint::default();
        p.set_color(c.color());
        p.anti_alias = true;
        p
    };
    let mid = size / 2.0;
    let disc = |p: &mut Pixmap, r: f32, c: Rgba| {
        if let Some(path) = PathBuilder::from_circle(mid, mid, r) {
            p.fill_path(&path, &paint(c), FillRule::Winding, t, None);
        }
    };
    let (fill, mark) = match (kind, lit) {
        (_, false) => (th.ink3, th.card_bottom),
        (Badge::Close, true) => (th.critical, Rgba::hex(0xFFFFFF)),
        (Badge::Resize, true) => (th.cpu, Rgba::hex(0xFFFFFF)),
        (Badge::Add, true) => (th.good, Rgba::hex(0xFFFFFF)),
    };
    disc(&mut p, mid - 0.5, th.card_bottom);
    if let Some(path) = PathBuilder::from_circle(mid, mid, mid - 1.0) {
        p.stroke_path(&path, &paint(th.outline), &Stroke { width: 1.0, ..Default::default() }, t, None);
    }
    disc(&mut p, mid - 4.0, fill);
    let k = 4.0;
    let mut pb = PathBuilder::new();
    if kind != Badge::Add {
        pb.move_to(mid - k, mid - k);
        pb.line_to(mid + k, mid + k);
    }
    match kind {
        Badge::Add => {
            let k = 5.0;
            pb.move_to(mid - k, mid);
            pb.line_to(mid + k, mid);
            pb.move_to(mid, mid - k);
            pb.line_to(mid, mid + k);
        }
        Badge::Close => {
            pb.move_to(mid - k, mid + k);
            pb.line_to(mid + k, mid - k);
        }
        // A head at each end, pointing away from the middle.
        Badge::Resize => {
            for end in [-k, k] {
                let back = end - 4.5 * end.signum();
                pb.move_to(mid + back, mid + end);
                pb.line_to(mid + end, mid + end);
                pb.line_to(mid + end, mid + back);
            }
        }
    }
    if let Some(path) = pb.finish() {
        let stroke = Stroke { width: 2.0, line_cap: LineCap::Round, ..Default::default() };
        p.stroke_path(&path, &paint(mark), &stroke, t, None);
    }
    Some(p)
}

// MARK: Desktops

/// Over a picture with no widgets: how to add some.
pub fn empty(c: &mut Canvas, t: &Strings) {
    let th = c.theme();
    let (w, h) = (c.width(), c.height());
    let lines = wrap(c, t.desktop_empty, 24.0, Weight::Medium, w - 2.0 * layout::MARGIN - 64.0);
    let top = h / 2.0 - (lines.len() as f32 - 1.0) * 16.0 + 8.0;
    for (i, line) in lines.iter().enumerate() {
        c.text(line, w / 2.0, top + i as f32 * 32.0, s(24.0).color(th.ink3).center());
    }
}

/// The name of the desktop just switched to, over a dot for each desktop with
/// its own lit, in a pill at the bottom of the picture. `opacity` from 1 to 0
/// as it fades out.
pub fn toast(c: &mut Canvas, name: &str, index: usize, count: usize, opacity: f32) {
    let th = c.theme();
    let fade = |color: crate::theme::Rgba| color.alpha(color.a * opacity.clamp(0.0, 1.0));
    let (w, h) = (c.width(), c.height());
    let (dot, gap, pad) = (5.0, 18.0, 30.0);
    let dots = count.max(1) as f32 * gap - gap + dot * 2.0;
    let widest = w - 2.0 * layout::MARGIN - 2.0 * pad;
    let text = c.text_width(name, 30.0, Weight::Bold).min(widest);
    let (pw, ph) = (text.max(dots).max(140.0) + 2.0 * pad, 96.0);
    let r = Rect::new((w - pw) / 2.0, h - layout::MARGIN - 20.0 - ph, pw, ph);
    // A soft shadow, so it stands apart from the cards under it.
    for (grow, a) in [(10.0, 0.08), (6.0, 0.12), (3.0, 0.16)] {
        c.pill(Rect::new(r.x - grow, r.y - grow + 4.0, r.w + 2.0 * grow, r.h + 2.0 * grow), fade(crate::theme::Rgba::hex(0x000000).alpha(a)), Some(28.0 + grow));
    }
    c.pill(r, fade(th.card_top), Some(28.0));
    c.outline(r, 28.0, fade(th.outline), 1.5);
    c.text_max(name, r.mid_x(), r.y + 46.0, s(30.0).bold().color(fade(th.ink)).center(), widest);
    let left = r.mid_x() - dots / 2.0 + dot;
    for i in 0..count {
        let lit = i == index;
        let color = if lit { th.ink } else { th.ink3.alpha(th.ink3.a * 0.6) };
        c.dot(left + i as f32 * gap, r.y + 72.0, if lit { dot + 0.5 } else { dot }, fade(color), false);
    }
}

// MARK: Calibration

/// Shows whether the panel displays the whole picture and which way is up.
pub fn calibration(c: &mut Canvas, t: &Strings) {
    let th = c.theme();
    c.end_layout();
    c.background();
    let (w, h) = (c.width(), c.height());
    for (i, col) in [th.critical, th.warning, th.good].into_iter().enumerate() {
        let d = i as f32 * 10.0 + 2.0;
        c.stroke_rect(Rect::new(d, d, w - d * 2.0, h - d * 2.0), col, 4.0);
    }
    c.text(t.calibration_up, w / 2.0, 110.0, s(40.0).bold().color(th.ink2).center());
    let size_text = format!("{} × {}", w as u32, h as u32);
    if standing(c) {
        // Too narrow for the hint on one line: it is broken, round the middle.
        let lines = wrap(c, t.calibration_hint, 40.0, Weight::Bold, w - 80.0);
        let top = h / 2.0 - (lines.len() as f32 - 1.0) * 26.0;
        for (i, line) in lines.iter().enumerate() {
            c.text(line, w / 2.0, top + i as f32 * 52.0, s(40.0).bold().center());
        }
        c.text(&size_text, w / 2.0, top + lines.len() as f32 * 52.0 + 40.0, s(36.0).color(th.ink2).center());
        return;
    }
    let size = [64.0, 56.0, 48.0, 40.0]
        .into_iter()
        .find(|&size| c.text_width(t.calibration_hint, size, Weight::Bold) <= w - 160.0)
        .unwrap_or(36.0);
    c.text(t.calibration_hint, w / 2.0, 220.0, s(size).bold().center());
    c.text(&size_text, w / 2.0, 300.0, s(36.0).color(th.ink2).center());
}

/// `text` in lines no wider than `max`: broken at spaces, and between any two
/// characters of a word too wide by itself, as Chinese is written.
fn wrap(c: &mut Canvas, text: &str, size: f32, weight: Weight, max: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if c.text_width(&joined, size, weight) <= max {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for ch in word.chars() {
            line.push(ch);
            if line.chars().count() > 1 && c.text_width(&line, size, weight) > max {
                line.pop();
                lines.push(std::mem::replace(&mut line, ch.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edited_widgets_slide_to_other_cells() {
        let view = |cpu: [u8; 2]| EditView {
            board: Board::Strip,
            desktop: 0,
            items: vec![Placed::new(Widget::Clock, [0, 0], [2, 2]), Placed::new(Widget::Cpu, cpu, [2, 2])],
            selected: None,
            hover: None,
            ghost: None,
        };
        let (a, b, c) = (view([4, 0]), view([2, 0]), view([8, 0]));
        let cell = |v: &EditView| v.rects()[1];
        let t = Instant::now();
        let mut s = Slide::default();
        s.next(None, Some(&a), t);
        assert_eq!(s.until(), None);
        // The CPU slides from its cells to the others, easing in and out; the clock stays.
        s.next(Some(&a), Some(&b), t);
        assert_eq!(s.until(), Some(t + EDIT_SLIDE));
        assert_eq!(s.rects(&b, t)[1], cell(&a));
        let half = s.rects(&b, t + EDIT_SLIDE / 2)[1];
        assert_eq!(half.x, ((cell(&a).x + cell(&b).x) / 2.0).round());
        assert!(s.rects(&b, t + EDIT_SLIDE / 4)[1].x > half.x + (cell(&a).x - half.x) / 2.0);
        assert_eq!(s.rects(&b, t + EDIT_SLIDE), b.rects());
        // Sent off elsewhere half way, it goes on from where it is.
        s.next(Some(&b), Some(&c), t + EDIT_SLIDE / 2);
        assert_eq!(s.rects(&c, t + EDIT_SLIDE / 2)[1], half);
        // The mouse over something else: the slide goes on.
        let lit = EditView { hover: Some(Hover::Widget(0)), ..c.clone() };
        s.next(Some(&c), Some(&lit), t + EDIT_SLIDE);
        assert_eq!(s.until(), Some(t + EDIT_SLIDE / 2 + EDIT_SLIDE));
        // A widget changed size, or another layout: nothing slides.
        let bigger = EditView { items: vec![c.items[0].clone(), Placed::new(Widget::Cpu, [2, 0], [4, 2])], ..c.clone() };
        s.next(Some(&lit), Some(&bigger), t + EDIT_SLIDE);
        assert_eq!((s.until(), s.rects(&bigger, t + EDIT_SLIDE)), (None, bigger.rects()));
        s.next(Some(&a), Some(&EditView { desktop: 1, ..b.clone() }), t);
        assert_eq!(s.until(), None);
    }

    #[test]
    fn the_badges_are_round_and_lit_under_the_mouse() {
        use crate::theme::{DARK, LIGHT};
        for (th, kind) in [&DARK, &LIGHT].into_iter().flat_map(|th| [Badge::Close, Badge::Resize, Badge::Add].map(|kind| (th, kind))) {
            let Some(off) = badge(kind, th, false, 2.0) else { panic!("no badge") };
            let Some(on) = badge(kind, th, true, 2.0) else { panic!("no badge") };
            assert_eq!((off.width(), off.height()), (56, 56));
            // Clear past the round edge, so only the circle is seen.
            assert_eq!(off.pixel(1, 1).map(|p| p.alpha()), Some(0));
            // In the middle the mark; above it the fill, grey and then in colour.
            let fill = |p: &tiny_skia::Pixmap| p.pixel(28, 14).map(|p| (p.red(), p.green(), p.blue(), p.alpha()));
            let rgb = |c: crate::theme::Rgba| ((c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8, 255);
            assert_eq!(fill(&off), Some(rgb(th.ink3)));
            let color = match kind {
                Badge::Close => th.critical,
                Badge::Resize => th.cpu,
                Badge::Add => th.good,
            };
            assert_eq!(fill(&on), Some(rgb(color)));
        }
    }
    use crate::metrics::LocalSnapshot;
    use crate::timefmt::LocalTime;
    use std::collections::HashMap;

    #[test]
    fn every_widget_draws_at_every_size_it_offers() {
        let Ok(mut c) = Canvas::new(WIDTH, HEIGHT) else { return };
        let (local, history, weather, quotes) = (LocalSnapshot::default(), HashMap::new(), HashMap::new(), HashMap::new());
        let now = LocalTime { unix: 0, year: 2026, month: 12, day: 17, hour: 9, minute: 5, second: 0, weekday: 4, offset: 0 };
        let d = Data {
            local: &local,
            fleet: None,
            history: &history,
            llm_history: &crate::metrics::History::default(),
            now: &now,
            moment: 0,
            weather: &weather,
            air: &HashMap::new(),
            quotes: &quotes,
            fahrenheit: false,
            red_rises: false,
            claude: &[],
            usage: &crate::claude_usage::Reading::default(),
            tokens: None,
            codex: &[],
            codex_usage: &crate::claude_usage::Reading::default(),
            codex_tokens: None,
            media: &crate::media::Book::new(),
            media_scale: 1.0,
            zones: &crate::zones::Book::new(),
            week_start: 1,
        };
        let t = crate::i18n::Lang::En.strings();
        let kinds = layout::Kind::LOCAL.iter().chain(&layout::Kind::FLEET).chain(&layout::Kind::OTHER);
        for kind in kinds {
            for &size in kind.sizes().offered() {
                if Board::Strip.holds([0, 0], size) {
                    draw(&mut c, t, &d, Board::Strip, &[Placed::new(kind.widget(), [0, 0], size)]);
                }
            }
        }
        // The usage, read, with one limit nearly reached.
        use crate::claude_usage::{Limit, Reading, Usage, Window};
        let limits = vec![
            Limit { window: Window::Session, percent: 95.0, resets_at: Some(3600) },
            Limit { window: Window::Week, percent: 40.0, resets_at: Some(86_400 * 3) },
            Limit { window: Window::WeekOf("Opus".into()), percent: 80.0, resets_at: None },
        ];
        let usage = Reading { usage: Some(Usage { limits, fetched: 0, warning: 75.0, critical: 90.0 }), problem: None };
        // And the tokens, counted.
        use crate::claude_tokens::{Count, Stats};
        let day = Count { input: 10, output: 1_500_000, cache_write: 5_000_000, cache_read: 290_000_000, cost: 129.0, unpriced: 0 };
        let tokens = Stats { days: [day; crate::claude_tokens::DAYS], month: day, models: vec![("claude-opus-5-5".into(), day)] };
        // Codex's, with a window of 30 days.
        let month = vec![Limit { window: Window::Span(43_200), percent: 3.0, resets_at: Some(86_400 * 20) }];
        let codex_usage = Reading { usage: Some(Usage { limits: month, fetched: 0, warning: 75.0, critical: 90.0 }), problem: None };
        let d = Data { usage: &usage, tokens: Some(&tokens), codex_usage: &codex_usage, codex_tokens: Some(&tokens), ..d };
        use layout::Kind::{ClaudeTokens, ClaudeUsage, CodexTokens, CodexUsage};
        for kind in [ClaudeUsage, ClaudeTokens, CodexUsage, CodexTokens] {
            for &size in kind.sizes().offered() {
                draw(&mut c, t, &d, Board::Strip, &[Placed::new(kind.widget(), [0, 0], size)]);
            }
        }
    }

    #[test]
    fn a_desktops_name_shows_on_every_picture() {
        for board in Board::ALL {
            let (w, h) = board.size();
            let Ok(mut c) = Canvas::new(w, h) else { return };
            toast(&mut c, "A desktop whose name is far too long for the square window", 2, 5, 0.5);
            toast(&mut c, "", 0, 1, 1.0);
            empty(&mut c, crate::i18n::Lang::ZhHans.strings());
        }
    }

    #[test]
    fn the_floating_picture_is_cut_to_round_corners_with_a_border() {
        use tiny_skia::{IntSize, Pixmap};
        let p = Pixmap::from_vec([10, 200, 30, 255].repeat(200 * 100), IntSize::from_wh(200, 100).unwrap()).unwrap();
        let out = framed(&p, (201, 100), 20.0, 1.0, &crate::theme::DARK).unwrap();
        // A pixel off is the picture's own size.
        assert_eq!((out.width(), out.height()), (200, 100));
        assert_eq!(out.pixel(0, 0).unwrap().alpha(), 0);
        let middle = out.pixel(100, 50).unwrap();
        assert_eq!((middle.red(), middle.green(), middle.blue(), middle.alpha()), (10, 200, 30, 255));
        let edge = out.pixel(100, 0).unwrap();
        assert!(edge.red() > 10 && edge.alpha() == 255);
        let larger = framed(&p, (400, 200), 20.0, 1.0, &crate::theme::DARK).unwrap();
        assert_eq!((larger.width(), larger.pixel(200, 100).unwrap().green()), (400, 200));
    }
}
