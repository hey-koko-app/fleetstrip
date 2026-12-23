//! The floating window: how large it is, and where it comes to rest when it is
//! dragged or resized. Frames are in points, in the platform's screen
//! coordinates; the rules here treat both axes alike, so they hold whichever
//! way the y axis grows. The window itself is in `platform`.

use crate::config::{WindowKind, WindowSettings};
use crate::screens;

/// Whether this platform has the window yet.
pub const SUPPORTED: bool = cfg!(target_os = "macos");

/// What the window tells the app. Points of the picture are fractions of its
/// width and height, from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Dropped after a drag, or moved to fit a new size: the top-left corner in
    /// points from the top left of the main screen.
    Moved((i32, i32)),
    /// Right-click or Control-click at this point of the picture: show a menu here.
    Menu((f64, f64)),
    /// A click that did not move the window, at this point of the picture.
    Click((f64, f64)),
    /// Now on a screen with this many pixels per point.
    Backing(f64),
    /// While a layout is edited: the mouse moved over the window, went down,
    /// was dragged or came up here, or left the window.
    Pointer(Pointer, (f64, f64)),
    /// A swipe or a turn of the wheel, not while editing: to the next desktop (1) or the one before (-1).
    Swipe(i32),
    /// The close button on the corner was clicked: while a layout is edited,
    /// to stop editing; otherwise to turn the window off.
    Close,
    /// The mouse came over the window or its close button (true), or left both (false).
    Hover(bool),
    /// The window's bottom-right corner was dragged to this size, in percent.
    Resize(u32),
    /// While a layout is edited: the resize button was clicked, not dragged,
    /// for a menu of the sizes.
    Sizes,
}

/// The round buttons on the window's right corners, each half outside it: to
/// close it, or to stop editing; and, while a layout is edited, to resize it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Close,
    Resize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Move,
    Down,
    Drag,
    Up,
    Leave,
}

/// How close to an edge of the screen the window has to come to snap to it.
pub const SNAP: f64 = 24.0;
/// Space left between a snapped window and the edge.
pub const GAP: f64 = 8.0;
/// How wide the buttons on the corners are, in points. They sit half outside
/// the window, so they cover no widget's own close button or handle. The close
/// button is there while a layout is edited, and while the mouse is over the window.
pub const BADGE: f64 = 28.0;
/// The grip on the window's bottom-right corner looks like the handle on a
/// widget's corner in the layout editor, as that shows at 75%: a blue dot in
/// a ring. These are their radii in points, and a little larger under the mouse.
pub const GRIP_DOT: (f64, f64) = (5.25, 7.5);
pub const GRIP_RING: (f64, f64) = (7.5, 9.75);
/// How wide the grip's square is, in points: room for the larger ring.
pub const GRIP: f64 = 22.0;
/// How near the grip's centre the mouse takes hold of it, in points.
pub const GRIP_REACH: f64 = 14.0;
/// Corner radius at full size: the cards' radius plus the margin around them,
/// so the window's corners follow the cards inside.
const CORNER: f64 = 38.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// The picture's size in layout units; at 100% a unit is a point.
pub fn layout(kind: WindowKind) -> (u32, u32) {
    match kind {
        WindowKind::Square => (screens::SQUARE, screens::SQUARE),
        WindowKind::Off | WindowKind::Strip => (screens::WIDTH, screens::HEIGHT),
    }
}

/// The window's size in points.
pub fn size(s: &WindowSettings) -> (f64, f64) {
    let (w, h) = layout(s.show);
    let f = s.fraction();
    (w as f64 * f, h as f64 * f)
}

pub fn corner_radius(s: &WindowSettings) -> f64 {
    CORNER * s.fraction()
}

/// The largest fraction of a picture's size that fits in `area`.
fn room(picture: (u32, u32), area: Frame) -> f64 {
    ((area.w - 2.0 * GAP) / picture.0 as f64).min((area.h - 2.0 * GAP) / picture.1 as f64)
}

/// The sizes, in percent and the largest first, that a picture whose layout is
/// edited can be shown at in `area`: those that fit, or all but fit, and
/// always the smallest.
pub fn edit_sizes(picture: (u32, u32), area: Frame) -> Vec<u32> {
    let room = room(picture, area) * 100.0;
    let sizes = WindowSettings::EDIT_SIZES;
    let least = sizes[sizes.len() - 1];
    sizes.into_iter().filter(|&s| s == least || room >= 0.95 * s as f64).collect()
}

/// The size, in percent, to edit a picture's layout at in `area`: the one
/// `wished` for, or else one large enough to work in; a smaller one where that
/// does not fit.
pub fn edit_size(picture: (u32, u32), area: Frame, wished: Option<u32>) -> u32 {
    let wished = wished.unwrap_or(if picture.0.max(picture.1) <= 400 { 100 } else { 75 });
    let sizes = edit_sizes(picture, area);
    sizes.iter().copied().find(|&s| s <= wished).unwrap_or(sizes[sizes.len() - 1])
}

/// The fraction of a picture's size the window shows it at while its layout is
/// edited at `percent`: that, or a little less to stay inside `area`.
pub fn edit_fraction(picture: (u32, u32), area: Frame, percent: u32) -> f64 {
    (percent as f64 / 100.0).min(room(picture, area))
}

/// The part of `area` a window whose layout is edited may take: room is left
/// on the right, above and below for the buttons hanging over its corners.
pub fn edit_area(area: Frame) -> Frame {
    Frame { x: area.x, y: area.y + BADGE / 2.0, w: area.w - BADGE / 2.0, h: area.h - BADGE }
}

/// The window's corner radius at `fraction` of the picture's size.
pub fn corner_at(fraction: f64) -> f64 {
    CORNER * fraction
}

/// How far in from both the right and the bottom edge the grip's centre is at
/// `fraction` of the picture's size: as near the corner as its larger ring
/// can be and stay inside the window's round corner.
pub fn grip_center(fraction: f64) -> f64 {
    let (r, ring) = (corner_at(fraction), GRIP_RING.1 + 1.5);
    ring.max(r - (r - ring) / std::f64::consts::SQRT_2)
}

/// The size, in percent, a window resized from its corner takes when the mouse
/// asks for `w` x `h` points: the one of `sizes` nearest to it, for a picture of
/// `layout` units. Width and height count by how long each side is, so a strip
/// goes mostly by its width and a square by both alike.
pub fn size_for(layout: (u32, u32), w: f64, h: f64, sizes: &[u32]) -> u32 {
    let (lw, lh) = (layout.0 as f64, layout.1 as f64);
    // The fraction that best fits both sides: the drag seen along the picture's diagonal.
    let f = (w * lw + h * lh) / (lw * lw + lh * lh).max(1.0) * 100.0;
    sizes.iter().copied().min_by(|a, b| (*a as f64 - f).abs().total_cmp(&(*b as f64 - f).abs())).unwrap_or(50)
}

/// One axis of `snap`: the window starts at `pos` and is `len` long; the area spans `lo..hi`.
fn snap_axis(pos: f64, len: f64, lo: f64, hi: f64) -> f64 {
    let (min, max) = (lo + GAP, hi - GAP - len);
    if max <= min {
        // Larger than the area: its start stays in view.
        return min;
    }
    if pos < min + SNAP {
        min
    } else if pos > max - SNAP {
        max
    } else {
        pos
    }
}

/// Where a window moved to `f` comes to rest in `area`, the part of the screen
/// windows may use: near an edge it snaps to `GAP` from it, and it does not leave the area.
pub fn snap(f: Frame, area: Frame) -> Frame {
    Frame {
        x: snap_axis(f.x, f.w, area.x, area.x + area.w),
        y: snap_axis(f.y, f.h, area.y, area.y + area.h),
        ..f
    }
}

/// The window at a new size: an edge it was snapped to stays where it is,
/// otherwise its centre stays.
pub fn resized(f: Frame, w: f64, h: f64, area: Frame) -> Frame {
    let axis = |pos: f64, len: f64, new: f64, lo: f64, hi: f64| {
        if (pos - (lo + GAP)).abs() < 0.5 {
            pos
        } else if (pos + len - (hi - GAP)).abs() < 0.5 {
            hi - GAP - new
        } else {
            pos + (len - new) / 2.0
        }
    };
    let moved = Frame {
        x: axis(f.x, f.w, w, area.x, area.x + area.w),
        y: axis(f.y, f.h, h, area.y, area.y + area.h),
        w,
        h,
    };
    snap(moved, area)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Frame = Frame { x: 0.0, y: 25.0, w: 1470.0, h: 900.0 };

    #[test]
    fn sizes_follow_the_picture() {
        let s = |show, size| WindowSettings { show, size, ..Default::default() };
        assert_eq!(size(&s(WindowKind::Strip, 50)), (960.0, 200.0));
        assert_eq!(size(&s(WindowKind::Strip, 75)), (1440.0, 300.0));
        assert_eq!(size(&s(WindowKind::Square, 25)), (100.0, 100.0));
        assert_eq!(corner_radius(&s(WindowKind::Square, 50)), 19.0);
    }

    #[test]
    fn editing_shows_the_picture_large_but_on_the_screen() {
        let (strip, square, standing) = ((1920, 400), (400, 400), (400, 1920));
        let shown = |picture, area, wished| edit_fraction(picture, area, edit_size(picture, area, wished));
        // The buttons on the corners leave a 1470-point screen just room enough.
        let area = edit_area(AREA);
        assert_eq!(shown(strip, area, None), 0.75);
        assert_eq!(shown(square, area, None), 1.0);
        let f = shown(standing, area, None);
        assert!(1920.0 * f <= area.h - 2.0 * GAP && f > 0.4);
        // Every button stays on the screen, on each side it can hang over.
        assert_eq!((area.x, area.y - AREA.y, AREA.w - area.w, AREA.h - area.h), (0.0, BADGE / 2.0, BADGE / 2.0, BADGE));
    }

    #[test]
    fn a_layout_is_edited_at_a_size_the_screen_has_room_for() {
        let (strip, square, standing) = ((1920, 400), (400, 400), (400, 1920));
        let screen = |w, h| edit_area(Frame::new(0.0, 0.0, w, h));
        assert_eq!(edit_sizes(strip, screen(2560.0, 1050.0)), [100, 75, 50]);
        assert_eq!(edit_sizes(square, screen(1470.0, 900.0)), [100, 75, 50]);
        assert_eq!(edit_sizes(strip, screen(1470.0, 900.0)), [75, 50]);
        // All but the full size fits: offered, and shown as large as fits.
        let hd = screen(1920.0, 1050.0);
        assert_eq!(edit_sizes(strip, hd), [100, 75, 50]);
        let f = edit_fraction(strip, hd, 100);
        assert!(f < 1.0 && f > 0.95 && 1920.0 * f <= hd.w - 2.0 * GAP + 1e-9);
        // Not even the smallest fits: that one, as large as fits.
        assert_eq!(edit_sizes(standing, screen(1470.0, 900.0)), [50]);
        assert!(edit_fraction(standing, screen(1470.0, 900.0), 50) < 0.5);
        // The size wished for, or the next smaller one there is room for.
        assert_eq!(edit_size(strip, hd, Some(100)), 100);
        assert_eq!(edit_size(strip, screen(1470.0, 900.0), Some(100)), 75);
        assert_eq!(edit_size(strip, hd, Some(50)), 50);
        assert_eq!(edit_size(strip, hd, Some(10)), 50);
    }

    #[test]
    fn snaps_near_an_edge_and_stays_free_elsewhere() {
        let f = |x, y| snap(Frame::new(x, y, 200.0, 200.0), AREA);
        // Free in the middle.
        assert_eq!(f(500.0, 300.0), Frame::new(500.0, 300.0, 200.0, 200.0));
        // Within SNAP of the left and the top edge (y grows downward here).
        assert_eq!(f(20.0, 50.0), Frame::new(GAP, 25.0 + GAP, 200.0, 200.0));
        // Past the right edge: held at GAP from it.
        assert_eq!(f(1400.0, 300.0).x, 1470.0 - GAP - 200.0);
        // Just outside the snapping distance.
        assert_eq!(f(GAP + SNAP + 1.0, 300.0).x, GAP + SNAP + 1.0);
    }

    #[test]
    fn resizing_from_the_corner_takes_the_nearest_size() {
        const SIZES: [u32; 3] = WindowSettings::SIZES;
        let strip = layout(WindowKind::Strip);
        let square = layout(WindowKind::Square);
        assert_eq!(size_for(strip, 960.0, 200.0, &SIZES), 50);
        // A strip goes by its width: a little taller changes nothing.
        assert_eq!(size_for(strip, 960.0, 260.0, &SIZES), 50);
        assert_eq!(size_for(strip, 1300.0, 200.0, &SIZES), 75);
        assert_eq!(size_for(strip, 2400.0, 500.0, &SIZES), 75);
        assert_eq!(size_for(strip, 600.0, 120.0, &SIZES), 25);
        // Halfway between two sizes is the turning point.
        assert_eq!(size_for(square, 245.0, 245.0, &SIZES), 50);
        assert_eq!(size_for(square, 255.0, 255.0, &SIZES), 75);
        // A square counts both sides alike.
        assert_eq!(size_for(square, 300.0, 100.0, &SIZES), 50);
        // Dragged past the window's own corner.
        assert_eq!(size_for(square, -40.0, -40.0, &SIZES), 25);
    }

    #[test]
    fn the_grip_stays_inside_the_round_corner() {
        for size in WindowSettings::SIZES {
            let f = size as f64 / 100.0;
            let (d, r, ring) = (grip_center(f), corner_at(f), GRIP_RING.1);
            assert!(d >= ring, "{size}%: off the edges");
            if d < r {
                // From the centre of the corner's arc to the far side of the ring.
                assert!((r - d) * std::f64::consts::SQRT_2 + ring <= r + 1e-9, "{size}%: past the corner");
            }
            // As near the corner as that allows.
            assert!(d <= ring + 1.5 || (r - d) * std::f64::consts::SQRT_2 + ring + 1.5 >= r - 1e-9);
        }
    }

    #[test]
    fn a_window_wider_than_the_screen_keeps_its_start_in_view() {
        let wide = snap(Frame::new(300.0, 300.0, 1600.0, 300.0), AREA);
        assert_eq!(wide.x, GAP);
    }

    #[test]
    fn resizing_keeps_snapped_edges() {
        // Snapped to the right edge and the bottom: both stay.
        let right = AREA.x + AREA.w - GAP;
        let bottom = AREA.y + AREA.h - GAP;
        let f = Frame::new(right - 960.0, bottom - 200.0, 960.0, 200.0);
        let r = resized(f, 480.0, 100.0, AREA);
        assert_eq!((r.x + r.w, r.y + r.h), (right, bottom));
        // Snapped to the left only: the left edge stays, the centre stays vertically.
        let f = Frame::new(GAP, 400.0, 400.0, 400.0);
        let r = resized(f, 200.0, 200.0, AREA);
        assert_eq!((r.x, r.y), (GAP, 500.0));
        // Growing past an edge is held inside.
        let f = Frame::new(1000.0, 400.0, 200.0, 200.0);
        let r = resized(f, 960.0, 200.0, AREA);
        assert_eq!(r.x + r.w, right);
    }
}
