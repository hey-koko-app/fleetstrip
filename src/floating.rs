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
    /// While a layout is edited: its close button was clicked, to stop editing.
    Close,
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
/// How wide the close button is while a layout is edited, in points. It
/// sits on the window's top-right corner, half outside the window, so it
/// covers no widget's own close button.
pub const CLOSE: f64 = 28.0;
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

/// The fraction of a picture's size the window shows it at while its layout is
/// edited: large enough to work in, and inside `area`.
pub fn edit_fraction(picture: (u32, u32), area: Frame) -> f64 {
    let (w, h) = (picture.0 as f64, picture.1 as f64);
    let most: f64 = if w.max(h) <= 400.0 { 1.0 } else { 0.75 };
    most.min((area.w - 2.0 * GAP) / w).min((area.h - 2.0 * GAP) / h)
}

/// The part of `area` a window whose layout is edited may take: room for the
/// close button hanging over its corner is left at the far end of each axis,
/// the top and the right where y grows upward, as on macOS.
pub fn edit_area(area: Frame) -> Frame {
    Frame { w: area.w - CLOSE / 2.0, h: area.h - CLOSE / 2.0, ..area }
}

/// The window's corner radius at `fraction` of the picture's size.
pub fn corner_at(fraction: f64) -> f64 {
    CORNER * fraction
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
        assert_eq!(edit_fraction((1920, 400), AREA), 0.75);
        assert_eq!(edit_fraction((400, 400), AREA), 1.0);
        let standing = edit_fraction((400, 1920), AREA);
        assert!(1920.0 * standing <= AREA.h - 2.0 * GAP && standing > 0.4);
        // The close button on the corner leaves a 1470-point screen just room enough.
        assert_eq!(edit_fraction((1920, 400), edit_area(AREA)), 0.75);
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
