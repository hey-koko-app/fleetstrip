//! The gallery: a window beside the layout being edited with a preview of
//! every widget, drawn with sample data. A preview dragged onto the layout
//! adds the widget where it is dropped; a click adds it where there is room.
//! Here are what it offers and where things go; the window itself is in
//! `platform`.

use crate::floating::{BADGE, Frame, GAP};
use crate::i18n::{Lang, Strings};
use crate::layout::{Board, Kind};
use crate::snapshot::Look;

/// Points per unit of the layout at which previews are shown.
pub const SCALE: f64 = 0.6;
/// The window's size in points where there is room for it, and the least it is useful at.
pub const SIZE: (f64, f64) = (1000.0, 480.0);
pub const LEAST: (f64, f64) = (300.0, 220.0);
/// Room round the previews and between them; between rows, above a group's
/// title and under it; the least width of a preview's name with the choice of
/// sizes beside it, how high that line is, and how far under the preview.
const MARGIN: f64 = 20.0;
const APART: f64 = 20.0;
const ROWS: f64 = 14.0;
const GROUPS: f64 = 10.0;
pub const TITLE: f64 = 20.0;
const UNDER_TITLE: f64 = 8.0;
const NAME_WIDTH: f64 = 176.0;
pub const NAME: f64 = 20.0;
const UNDER_PREVIEW: f64 = 4.0;

/// What the window tells the app. Points are on the screen, as the floating
/// window's `picture_point` takes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A widget of this kind and size is dragged, the mouse and the widget's
    /// middle at these points; None while the mouse is over the gallery itself.
    Carry(Kind, [u8; 2], Option<((f64, f64), (f64, f64))>),
    /// The widget dragged was let go where it was carried last.
    Drop,
    /// A preview was clicked: a widget of this kind and size is wanted, wherever there is room.
    Add(Kind, [u8; 2]),
}

/// What decides how the gallery looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub lang: Lang,
    /// The picture whose layout is edited, and the fraction of its size it is shown at.
    pub board: Board,
    pub fraction: f64,
    pub look: Look,
}

/// The widgets offered, in groups with a title each.
pub fn groups(t: &Strings) -> [(&'static str, &'static [Kind]); 3] {
    [(t.widgets_this_mac, &Kind::LOCAL), (t.widgets_fleet, &Kind::FLEET), (t.widgets_more, &Kind::OTHER)]
}

/// The sizes a widget is offered in that the picture can hold.
pub fn sizes(kind: Kind, board: Board) -> Vec<[u8; 2]> {
    kind.sizes().offered().iter().copied().filter(|&s| board.holds([0, 0], s)).collect()
}

/// The size a widget is first previewed in: the one nearest four cells by two,
/// so that most previews are alike and line up.
pub fn first_size(kind: Kind, board: Board) -> Option<[u8; 2]> {
    sizes(kind, board).into_iter().min_by_key(|s| s[0].abs_diff(4) + s[1].abs_diff(2))
}

/// A preview's size in points at `scale` points per unit, with the unit of nothing round its card.
pub fn preview_size(size: [u8; 2], board: Board, scale: f64) -> (f64, f64) {
    let r = board.rect([0, 0], size);
    ((r.w as f64 + 2.0) * scale, (r.h as f64 + 2.0) * scale)
}

/// Where everything goes in the window, y growing downward.
#[derive(Debug, Default, PartialEq)]
pub struct Flow {
    /// The groups' titles, each across the whole width.
    pub titles: Vec<Frame>,
    /// Each preview, and the line with its name under it.
    pub previews: Vec<(Frame, Frame)>,
    pub height: f64,
}

/// Lays the previews of `groups`, each of its size in points, out in rows in a
/// window `width` points wide. Those of a row have their tops on one line, each
/// with its name under it. A preview wider than the window is shown smaller.
pub fn flow(width: f64, groups: &[Vec<(f64, f64)>]) -> Flow {
    let across = (width - 2.0 * MARGIN).max(1.0);
    let mut out = Flow::default();
    let mut y = GROUPS;
    for group in groups {
        out.titles.push(Frame::new(MARGIN, y, across, TITLE));
        y += TITLE + UNDER_TITLE;
        let fitted: Vec<(f64, f64)> = group.iter().map(|&(w, h)| (w * (across / w).min(1.0), h * (across / w).min(1.0))).collect();
        let wide = |w: f64| w.max(NAME_WIDTH).min(across);
        let mut rest = &fitted[..];
        while !rest.is_empty() {
            let mut x = 0.0;
            let row = rest.iter().take_while(|&&(w, _)| {
                let fits = x == 0.0 || x + wide(w) <= across;
                x += wide(w) + APART;
                fits
            });
            let (row, later) = rest.split_at(row.count());
            let highest = row.iter().map(|&(_, h)| h).fold(0.0, f64::max);
            let mut x = MARGIN;
            for &(w, h) in row {
                out.previews.push((Frame::new(x, y, w, h), Frame::new(x, y + h + UNDER_PREVIEW, wide(w), NAME)));
                x += wide(w) + APART;
            }
            y += highest + UNDER_PREVIEW + NAME + ROWS;
            rest = later;
        }
        y += GROUPS;
    }
    out.height = y;
    out
}

/// Where the window goes in `area` of the screen, beside the layout edited at
/// `beside`, y growing upward: below it if there is room for all of the
/// window, or else above, right or left of it; made smaller where there is
/// room for all of it nowhere. Over the layout if there is hardly any.
pub fn place(beside: Frame, area: Frame) -> Frame {
    let area = Frame::new(area.x + GAP, area.y + GAP, area.w - 2.0 * GAP, area.h - 2.0 * GAP);
    // Clear of the buttons on the layout's corners.
    let clear = BADGE / 2.0 + GAP;
    let (left, right) = (beside.x - clear, beside.x + beside.w + clear);
    let (bottom, top) = (beside.y - clear, beside.y + beside.h + clear);
    let free = [
        Frame { h: bottom - area.y, ..area },
        Frame { y: top, h: area.y + area.h - top, ..area },
        Frame { x: right, w: area.x + area.w - right, ..area },
        Frame { w: left - area.x, ..area },
    ];
    let size = |f: &Frame| (SIZE.0.min(f.w), SIZE.1.min(f.h));
    let useful = |f: &&Frame| f.w >= LEAST.0 && f.h >= LEAST.1;
    let room = |f: &Frame| size(f).0 * size(f).1;
    let whole = free.iter().find(|f| size(f) == SIZE);
    let best = whole.or_else(|| free.iter().filter(useful).max_by(|a, b| room(a).total_cmp(&room(b)))).copied().unwrap_or(area);
    let (w, h) = size(&best);
    let (x, y) = beside.center();
    let held = |v: f64, lo: f64, hi: f64| v.min(hi).max(lo);
    Frame::new(held(x - w / 2.0, best.x, best.x + best.w - w), held(y - h / 2.0, best.y, best.y + best.h - h), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_widget_is_offered_for_every_picture() {
        let kinds = || Kind::LOCAL.into_iter().chain(Kind::FLEET).chain(Kind::OTHER);
        for board in Board::ALL {
            for kind in kinds() {
                let first = first_size(kind, board).unwrap_or_else(|| panic!("{kind:?} has no size for {board:?}"));
                assert!(sizes(kind, board).contains(&first));
            }
        }
        assert_eq!(first_size(Kind::Cpu, Board::Strip), Some([4, 2]));
        assert_eq!(first_size(Kind::ThisMac, Board::Strip), Some([4, 4]));
        // No size the picture cannot hold: nothing wider than the square.
        assert!(sizes(Kind::Media, Board::Square).iter().all(|s| s[0] <= 4 && s[1] <= 4));
        assert!(sizes(Kind::Machines, Board::Standing).contains(&[4, 12]) && !sizes(Kind::Machines, Board::Strip).contains(&[4, 12]));
    }

    #[test]
    fn previews_flow_in_rows() {
        let (wide, small, tall) = ((220.0, 100.0), (100.0, 100.0), (220.0, 200.0));
        let f = flow(760.0, &[vec![wide, tall, small, wide], vec![small]]);
        let at = |i: usize| f.previews[i].0;
        // Three fit in a row, their tops on one line; the small one leaves room for its name.
        assert_eq!((at(0).x, at(1).x, at(2).x), (20.0, 260.0, 500.0));
        assert_eq!((at(0).y, at(2).y), (at(1).y, at(1).y));
        assert_eq!(f.previews[0].1.y, at(0).y + 100.0 + UNDER_PREVIEW);
        assert_eq!((at(3).x, at(4).x), (20.0, 20.0));
        assert!(at(3).y > f.previews[1].1.y + NAME);
        // Each group has its title above it, and all is within the height.
        assert_eq!(f.titles.len(), 2);
        assert!(f.titles[1].y > f.previews[3].1.y + NAME && at(4).y >= f.titles[1].y + TITLE);
        assert!(f.height >= f.previews[4].1.y + NAME);
        // One wider than the window is shown smaller, in its own shape.
        let f = flow(440.0, &[vec![(800.0, 200.0)]]);
        assert_eq!((f.previews[0].0.w, f.previews[0].0.h), (400.0, 100.0));
        // No two previews lie over each other.
        let f = flow(620.0, &[vec![tall, small, wide, small, small, tall]]);
        for (i, (a, _)) in f.previews.iter().enumerate() {
            for (b, _) in &f.previews[i + 1..] {
                assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y);
            }
        }
    }

    #[test]
    fn the_window_goes_beside_the_layout() {
        let area = Frame::new(0.0, 60.0, 1920.0, 990.0);
        let apart = |a: Frame, b: Frame| a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
        // High up, there is room for all of it below; low down, above.
        let strip = Frame::new(240.0, 700.0, 1440.0, 300.0);
        let f = place(strip, area);
        assert_eq!((f.w, f.h), SIZE);
        assert!(f.y + f.h < strip.y);
        let low = Frame { y: 100.0, ..strip };
        assert!(place(low, area).y > low.y + low.h);
        // In the middle it is lower, but clear of the layout; beside a standing one it goes to a side.
        for beside in [Frame { y: 400.0, ..strip }, Frame::new(800.0, 80.0, 200.0, 940.0), Frame::new(700.0, 350.0, 400.0, 400.0)] {
            let f = place(beside, area);
            assert!(apart(f, beside), "{f:?} over {beside:?}");
            assert!(f.w >= LEAST.0 && f.h >= LEAST.1);
            assert!(f.x >= area.x && f.y >= area.y && f.x + f.w <= area.x + area.w && f.y + f.h <= area.y + area.h);
        }
        // With no room anywhere it goes over the layout, on the screen all the same.
        let f = place(area, area);
        assert!(f.w >= LEAST.0 && f.y >= area.y);
    }
}
