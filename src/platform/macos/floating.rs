//! The floating window on macOS: a borderless panel above other windows and on
//! every Space, which does not take the focus from the app in front. It shows
//! the engine's pictures as the contents of its layer, and moves itself when
//! dragged, snapping to the edges of the screen; while a layout is edited,
//! only when dragged where there is no widget. With the mouse over it, and all
//! the while a layout is edited, a close button shows on its top-right corner
//! and a button on its bottom-right one, which resizes it from one allowed
//! size to the next. A sideways swipe on it, or a turn of the mouse's wheel,
//! goes to another desktop. Only the settings window goes above it, while that
//! is in front. While a layout is edited, a button on its top-left corner opens
//! the gallery of widgets.

use crate::config::{WindowKind, WindowSettings};
use crate::floating::{self, Badge, Event, Frame, Pointer};
use crate::i18n::Strings;
use crate::theme::{DARK, Theme};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSColor, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventPhase, NSFloatingWindowLevel, NSNormalWindowLevel,
    NSPanel, NSResponder, NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_graphics::{
    CGBitmapInfo, CGColor, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, CATransaction, kCACornerCurveContinuous, kCAGravityResize};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far two fingers go sideways on a trackpad, in points, to switch desktops.
const SWIPE: f64 = 60.0;
/// The least time between two switches by a mouse's wheel, which sends many
/// small turns for one movement of the finger.
const WHEEL_PAUSE: Duration = Duration::from_millis(350);
/// How far the mouse goes with the resize button held, in points, before it
/// drags the corner instead of clicking the button.
const CLICK: f64 = 4.0;

type OnEvent = Rc<dyn Fn(Event)>;

#[derive(Clone, Copy)]
struct Drag {
    /// Where the mouse went down and where the window was, in screen points.
    mouse: NSPoint,
    origin: NSPoint,
    moved: bool,
}

struct Ivars {
    drag: Cell<Option<Drag>>,
    /// While a layout is edited: where the mouse went down and the window
    /// was, to move it from there if the press was on no widget.
    pressed: Cell<Option<Drag>>,
    /// The trackpad gesture going on: how far the fingers went sideways, and
    /// whether it already switched (once per gesture).
    swipe: Cell<(f64, bool)>,
    /// When the mouse's wheel last switched.
    wheel: Cell<Option<Instant>>,
    /// A layout is being edited: the mouse works on it, and moves the window
    /// only when it goes down on no widget.
    editing: Cell<bool>,
    on_event: OnEvent,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and FloatView does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct FloatView;

    impl FloatView {
        /// The first click on an inactive app's window already starts a drag.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        /// Or a click would bring the window above the settings window it is kept under;
        /// `mouse_down` then says that it stays where it is.
        #[unsafe(method(shouldDelayWindowOrderingForEvent:))]
        fn should_delay_window_ordering(&self, _event: &NSEvent) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            NSApplication::sharedApplication(self.mtm()).preventWindowOrdering();
            if event.modifierFlags().contains(NSEventModifierFlags::Control) {
                (self.ivars().on_event)(Event::Menu(self.point(event)));
                return;
            }
            if self.ivars().editing.get() {
                let origin = self.window().map(|w| w.frame().origin);
                self.ivars().pressed.set(origin.map(|origin| Drag { mouse: NSEvent::mouseLocation(), origin, moved: false }));
                (self.ivars().on_event)(Event::Pointer(Pointer::Down, self.point(event)));
                return;
            }
            let Some(window) = self.window() else { return };
            let origin = window.frame().origin;
            self.ivars().drag.set(Some(Drag { mouse: NSEvent::mouseLocation(), origin, moved: false }));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.ivars().editing.get() {
                // Held on no widget: the window moves, leaving room for the buttons on its corners.
                if self.ivars().drag.get().is_some() {
                    self.drag_window(floating::edit_area);
                } else {
                    (self.ivars().on_event)(Event::Pointer(Pointer::Drag, self.point(event)));
                }
                return;
            }
            self.drag_window(|area| area);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.ivars().editing.get() {
                // A window moved while editing stays only until editing ends: nothing to keep.
                self.ivars().pressed.set(None);
                self.ivars().drag.set(None);
                (self.ivars().on_event)(Event::Pointer(Pointer::Up, self.point(event)));
                return;
            }
            let (Some(drag), Some(window)) = (self.ivars().drag.take(), self.window()) else { return };
            if drag.moved {
                (self.ivars().on_event)(Event::Moved(saved_position(self.mtm(), frame(window.frame()))));
            } else {
                (self.ivars().on_event)(Event::Click(self.point(event)));
            }
        }

        /// Over the window without a button down; heard only while a layout is edited.
        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            if self.ivars().editing.get() {
                (self.ivars().on_event)(Event::Pointer(Pointer::Move, self.point(event)));
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            (self.ivars().on_event)(Event::Hover(self.over()));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if self.ivars().editing.get() {
                (self.ivars().on_event)(Event::Pointer(Pointer::Leave, (0.0, 0.0)));
            }
            (self.ivars().on_event)(Event::Hover(self.over()));
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            if self.ivars().editing.get() {
                return;
            }
            if let Some(by) = self.swiped(event) {
                (self.ivars().on_event)(Event::Swipe(by));
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            (self.ivars().on_event)(Event::Menu(self.point(event)));
        }

        /// Dragged onto a screen with another pixel density.
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            if let Some(window) = self.window() {
                (self.ivars().on_event)(Event::Backing(window.backingScaleFactor()));
            }
        }
    }
);

impl FloatView {
    fn new(mtm: MainThreadMarker, on_event: OnEvent) -> Retained<Self> {
        let ivars = Ivars {
            drag: Cell::new(None),
            pressed: Cell::new(None),
            swipe: Cell::new((0.0, false)),
            wheel: Cell::new(None),
            editing: Cell::new(false),
            on_event,
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
        // SAFETY: NSView's designated initializer, on a freshly allocated view.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect] };
        // Mouse movements over the view, also while another app is in front:
        // for the buttons on its corners, and for showing what the mouse is over
        // while a layout is edited.
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: the view owns the area and outlives it; no user info.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None)
        };
        view.addTrackingArea(&area);
        view
    }
}

impl FloatView {
    /// Whether a scroll event switches desktops: 1 to the next, -1 to the one
    /// before. Fingers to the left on a trackpad, or the wheel turned down or
    /// right, go to the next, whichever way the system scrolls pages.
    fn swiped(&self, event: &NSEvent) -> Option<i32> {
        let (dx, dy) = (event.scrollingDeltaX(), event.scrollingDeltaY());
        // Natural scrolling: the deltas follow the fingers and the wheel; otherwise they are turned round.
        let way = if event.isDirectionInvertedFromDevice() { 1.0 } else { -1.0 };
        if !event.hasPreciseScrollingDeltas() {
            let now = Instant::now();
            let d = if dx.abs() > dy.abs() { dx } else { dy };
            if d == 0.0 || self.ivars().wheel.get().is_some_and(|t| now - t < WHEEL_PAUSE) {
                return None;
            }
            self.ivars().wheel.set(Some(now));
            return Some(if d * way > 0.0 { 1 } else { -1 });
        }
        // A trackpad: once per gesture, ignoring the glide after the fingers leave.
        if event.momentumPhase() != NSEventPhase::None {
            return None;
        }
        let phase = event.phase();
        if phase.contains(NSEventPhase::Began) {
            self.ivars().swipe.set((0.0, false));
        }
        if phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled) {
            self.ivars().swipe.set((0.0, false));
            return None;
        }
        let (gone, done) = self.ivars().swipe.get();
        if done || dx.abs() <= dy.abs() {
            return None;
        }
        let gone = gone + dx * way;
        if gone.abs() < SWIPE {
            self.ivars().swipe.set((gone, false));
            return None;
        }
        self.ivars().swipe.set((0.0, true));
        // The fingers went left (the deltas turned to the fingers' way are negative): the next.
        Some(if gone < 0.0 { 1 } else { -1 })
    }

    /// Moves the window after the mouse, which is held down, snapping to the
    /// edges of the part of the screen that `room` leaves of its visible part.
    fn drag_window(&self, room: fn(Frame) -> Frame) {
        let (Some(mut drag), Some(window)) = (self.ivars().drag.get(), self.window()) else { return };
        // Screen coordinates, so the window moving under the mouse does not feed back.
        let mouse = NSEvent::mouseLocation();
        let size = window.frame().size;
        let wanted = Frame::new(drag.origin.x + mouse.x - drag.mouse.x, drag.origin.y + mouse.y - drag.mouse.y, size.width, size.height);
        let to = match screen_at(self.mtm(), mouse) {
            Some(screen) => floating::snap(wanted, room(frame(screen.visibleFrame()))),
            None => wanted,
        };
        window.setFrameOrigin(NSPoint::new(to.x, to.y));
        drag.moved = true;
        self.ivars().drag.set(Some(drag));
    }

    /// Whether the mouse is over the window or a button on it now. Asked of
    /// the mouse itself: an entered or exited event can carry where the mouse
    /// last was over the window, long after it left.
    fn over(&self) -> bool {
        self.window().is_some_and(|w| over_window(&w, NSEvent::mouseLocation()))
    }

    /// Where an event happened, as a fraction of the picture from its top left.
    fn point(&self, event: &NSEvent) -> (f64, f64) {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        let b = self.bounds();
        let (w, h) = (b.size.width.max(1.0), b.size.height.max(1.0));
        ((p.x / w).clamp(0.0, 1.0), (1.0 - p.y / h).clamp(0.0, 1.0))
    }
}

/// The resize button held down.
#[derive(Clone, Copy)]
struct Hold {
    /// Where the mouse went down, in screen points.
    mouse: NSPoint,
    /// The floating window's top-left corner, which stays, in screen points.
    left: f64,
    top: f64,
    /// From the mouse to the window's bottom-right corner when it went down.
    grab: (f64, f64),
    /// The size last asked for, in percent.
    asked: u32,
    /// It went far enough to drag the corner.
    moved: bool,
}

struct BadgeIvars {
    kind: Badge,
    /// Under the mouse, or pressed with the mouse still on it: drawn in colour.
    lit: Cell<bool>,
    hold: Cell<Option<Hold>>,
    /// For the resize button: the picture's size in layout units, and the
    /// percent of it shown.
    picture: Cell<((u32, u32), u32)>,
    /// For the resize button: a layout is edited, which has sizes of its own.
    editing: Cell<bool>,
    /// The pictures' theme, which the button follows.
    theme: Cell<&'static Theme>,
    space: Option<CFRetained<CGColorSpace>>,
    layer: Retained<CALayer>,
    on_event: OnEvent,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and BadgeView does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BadgeIvars]
    /// A round button on a corner of the floating window: the one that turns
    /// the window off, or stops editing, the one that resizes it, or the one
    /// that opens the gallery of widgets.
    struct BadgeView;

    impl BadgeView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(shouldDelayWindowOrderingForEvent:))]
        fn should_delay_window_ordering(&self, _event: &NSEvent) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            NSApplication::sharedApplication(self.mtm()).preventWindowOrdering();
            let on = self.on_it(event);
            self.light(on);
            if self.ivars().kind == Badge::Resize && on {
                self.ivars().hold.set(self.hold());
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            match self.ivars().hold.get() {
                Some(hold) => self.stretch(hold),
                None => self.light(self.on_it(event)),
            }
        }

        /// Let go on the button, not after sliding off it or dragging it: clicked.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let on = self.on_it(event);
            self.light(on);
            match (self.ivars().kind, self.ivars().hold.take()) {
                (Badge::Close, _) if on => (self.ivars().on_event)(Event::Close),
                (Badge::Add, _) if on => (self.ivars().on_event)(Event::Add),
                (Badge::Resize, Some(hold)) if !hold.moved => (self.ivars().on_event)(Event::Sizes),
                // The mouse may have ended up outside the window it made smaller.
                (Badge::Resize, Some(_)) => (self.ivars().on_event)(Event::Hover(self.over())),
                _ => {}
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.light(true);
            (self.ivars().on_event)(Event::Hover(self.over()));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            // Held, it stays lit: the corner catches up with the mouse from one size to the next.
            self.light(self.ivars().hold.get().is_some());
            (self.ivars().on_event)(Event::Hover(self.over()));
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            self.draw();
        }
    }
);

impl BadgeView {
    fn new(mtm: MainThreadMarker, kind: Badge, on_event: OnEvent, space: Option<CFRetained<CGColorSpace>>) -> Retained<Self> {
        let layer = CALayer::new();
        // SAFETY: a plain property setter on a layer we own.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        let ivars = BadgeIvars {
            kind,
            lit: Cell::new(false),
            hold: Cell::new(None),
            picture: Cell::new(((crate::screens::WIDTH, crate::screens::HEIGHT), 50)),
            editing: Cell::new(false),
            theme: Cell::new(&DARK),
            space,
            layer: layer.clone(),
            on_event,
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(floating::BADGE, floating::BADGE));
        // SAFETY: NSView's designated initializer, on a freshly allocated view.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: the view owns the area and outlives it; no user info.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None)
        };
        view.addTrackingArea(&area);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        view
    }

    /// Whether the mouse is over the floating window or a button on it now.
    fn over(&self) -> bool {
        self.window().and_then(|w| w.parentWindow()).is_some_and(|main| over_window(&main, NSEvent::mouseLocation()))
    }

    /// Whether an event is on the round button, not in a corner beside it.
    fn on_it(&self, event: &NSEvent) -> bool {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        let b = self.bounds();
        let (dx, dy) = (p.x - b.size.width / 2.0, p.y - b.size.height / 2.0);
        (dx * dx + dy * dy).sqrt() <= floating::BADGE / 2.0
    }

    /// Takes hold of the floating window's bottom-right corner, where the mouse is now.
    fn hold(&self) -> Option<Hold> {
        let f = frame(self.window()?.parentWindow()?.frame());
        let mouse = NSEvent::mouseLocation();
        let grab = (f.x + f.w - mouse.x, f.y - mouse.y);
        Some(Hold { mouse, left: f.x, top: f.y + f.h, grab, asked: self.ivars().picture.get().1, moved: false })
    }

    /// The mouse went on with the corner held: asks for the size nearest to it,
    /// while a layout is edited of those the screen has room for.
    fn stretch(&self, mut hold: Hold) {
        // Where the mouse is on the screen, for the button moves with the corner.
        let p = NSEvent::mouseLocation();
        if !hold.moved && (p.x - hold.mouse.x).hypot(p.y - hold.mouse.y) < CLICK {
            return;
        }
        hold.moved = true;
        let (w, h) = (p.x + hold.grab.0 - hold.left, hold.top - (p.y + hold.grab.1));
        let picture = self.ivars().picture.get().0;
        let sizes = if self.ivars().editing.get() {
            let area = edit_area_at(self.mtm(), NSPoint::new(hold.left + 1.0, hold.top - 1.0));
            area.map(|area| floating::edit_sizes(picture, area)).unwrap_or_default()
        } else {
            WindowSettings::SIZES.to_vec()
        };
        let size = floating::size_for(picture, w, h, &sizes);
        let asked = std::mem::replace(&mut hold.asked, size);
        self.ivars().hold.set(Some(hold));
        if size != asked {
            (self.ivars().on_event)(Event::Resize(size));
        }
    }

    fn light(&self, on: bool) {
        if self.ivars().lit.replace(on) != on {
            self.draw();
        }
    }

    fn set_theme(&self, theme: &'static Theme) {
        if !std::ptr::eq(self.ivars().theme.replace(theme), theme) {
            self.draw();
        }
    }

    fn draw(&self) {
        let i = self.ivars();
        let scale = self.window().map_or(2.0, |w| w.backingScaleFactor());
        let Some(space) = &i.space else { return };
        let Some(p) = crate::screens::badge(i.kind, i.theme.get(), i.lit.get(), scale as f32) else { return };
        let (w, h) = (p.width(), p.height());
        let Some(picture) = image(space, p.take(), w, h, false) else { return };
        let object: &AnyObject = AsRef::<CFType>::as_ref(&*picture).as_ref();
        // SAFETY: a CGImage is what a layer's contents take.
        at_once(|| unsafe { i.layer.setContents(Some(object)) });
    }
}

/// A round button in a small window of its own, on a corner of the floating
/// window and half outside it.
struct Corner {
    window: Retained<NSPanel>,
    view: Retained<BadgeView>,
}

impl Corner {
    /// Hidden until shown on `main`, whose Spaces it shares.
    fn new(mtm: MainThreadMarker, kind: Badge, main: &NSPanel, on_event: OnEvent, space: Option<CFRetained<CGColorSpace>>) -> Self {
        let size = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(floating::BADGE, floating::BADGE));
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), size, style, NSBackingStoreType::Buffered, false);
        // SAFETY: as for the floating window, kept and only ordered out.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setFloatingPanel(true);
        window.setHidesOnDeactivate(false);
        window.setBecomesKeyOnlyIfNeeded(true);
        window.setCollectionBehavior(main.collectionBehavior());
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(true);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setAllowsToolTipsWhenApplicationIsInactive(true);
        let view = BadgeView::new(mtm, kind, on_event, space);
        window.setContentView(Some(&view));
        Self { window, view }
    }

    fn shown(&self) -> bool {
        self.window.parentWindow().is_some()
    }

    /// Puts the button on its corner of `main`, where that is now.
    fn show(&self, main: &NSPanel) {
        let (f, s) = (frame(main.frame()), floating::BADGE);
        let (x, y) = match self.view.ivars().kind {
            Badge::Close => (f.x + f.w, f.y + f.h),
            Badge::Resize => (f.x + f.w, f.y),
            Badge::Add => (f.x, f.y + f.h),
        };
        let at = Frame::new(x - s / 2.0, y - s / 2.0, s, s);
        self.window.setFrame_display(NSRect::new(NSPoint::new(at.x, at.y), NSSize::new(s, s)), false);
        if !self.shown() {
            // SAFETY: the panel keeps both windows, which are never closed, only ordered out.
            unsafe { main.addChildWindow_ordered(&self.window, NSWindowOrderingMode::Above) };
        }
        // Moved from under the mouse, or to it, no event says so.
        let ivars = self.view.ivars();
        let mouse = NSEvent::mouseLocation();
        ivars.lit.set(ivars.hold.get().is_some() || at.contains(mouse.x, mouse.y));
        self.view.draw();
    }

    fn hide(&self) {
        if let Some(main) = self.window.parentWindow() {
            main.removeChildWindow(&self.window);
        }
        self.window.orderOut(None);
        self.view.ivars().lit.set(false);
        self.view.ivars().hold.set(None);
    }
}

pub(super) fn frame(r: NSRect) -> Frame {
    Frame::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

/// Whether a point is over the floating window `main` or a window on it: a button on its corner.
fn over_window(main: &NSWindow, p: NSPoint) -> bool {
    let children = main.childWindows().map(|c| c.iter().map(|w| frame(w.frame())).collect()).unwrap_or_else(Vec::new);
    std::iter::once(frame(main.frame())).chain(children).any(|f| f.contains(p.x, p.y))
}

fn screens(mtm: MainThreadMarker) -> Vec<Retained<NSScreen>> {
    NSScreen::screens(mtm).iter().collect()
}

/// The screen under a point, in screen coordinates.
pub(super) fn screen_at(mtm: MainThreadMarker, p: NSPoint) -> Option<Retained<NSScreen>> {
    screens(mtm).into_iter().find(|s| frame(s.frame()).contains(p.x, p.y))
}

/// The part of the screen under a point that a window may take whose layout is edited.
fn edit_area_at(mtm: MainThreadMarker, p: NSPoint) -> Option<Frame> {
    screen_at(mtm, p).map(|s| floating::edit_area(frame(s.visibleFrame())))
}

/// Height of the screen with the menu bar, whose bottom left is the origin of
/// screen coordinates (y grows upward).
fn primary_height(mtm: MainThreadMarker) -> f64 {
    screens(mtm).first().map_or(0.0, |s| s.frame().size.height)
}

/// A frame's top-left corner as the settings keep it: from the top left of the main screen, y downward.
fn saved_position(mtm: MainThreadMarker, f: Frame) -> (i32, i32) {
    (f.x.round() as i32, (primary_height(mtm) - f.y - f.h).round() as i32)
}

/// Where a window of size `w` x `h` goes: where it was left if that is still on
/// a screen, otherwise the top right corner of the main screen.
fn placed(mtm: MainThreadMarker, saved: Option<(i32, i32)>, w: f64, h: f64) -> Frame {
    if let Some((x, top)) = saved {
        let f = Frame::new(x as f64, primary_height(mtm) - top as f64 - h, w, h);
        let (cx, cy) = f.center();
        if let Some(screen) = screen_at(mtm, NSPoint::new(cx, cy)) {
            return floating::snap(f, frame(screen.visibleFrame()));
        }
    }
    match screens(mtm).first() {
        Some(screen) => {
            let area = frame(screen.visibleFrame());
            let corner = Frame::new(area.x + area.w - w, area.y + area.h - h, w, h);
            floating::snap(corner, area)
        }
        None => Frame::new(0.0, 0.0, w, h),
    }
}

/// A premultiplied RGBA picture as a CGImage, without copying the pixels.
pub(super) fn image(space: &CGColorSpace, rgba: Vec<u8>, width: u32, height: u32, opaque: bool) -> Option<CFRetained<CGImage>> {
    let (w, h) = (width as usize, height as usize);
    if rgba.len() != w * h * 4 {
        return None;
    }
    unsafe extern "C-unwind" fn release(info: *mut c_void, _data: NonNull<c_void>, _size: usize) {
        // SAFETY: `info` is the box made below, released exactly once by CoreGraphics.
        drop(unsafe { Box::from_raw(info as *mut Vec<u8>) });
    }
    let len = rgba.len();
    let pixels = Box::new(rgba);
    let data = pixels.as_ptr() as *const c_void;
    let info = Box::into_raw(pixels) as *mut c_void;
    // SAFETY: the provider owns the box from here and frees it through `release`.
    // If it cannot be made the box is leaked, which only happens when memory runs out.
    let provider = unsafe { CGDataProvider::with_data(info, data, len, Some(release)) }?;
    // An opaque picture's alpha byte is ignored, which is cheaper to composite.
    let alpha = if opaque { CGImageAlphaInfo::NoneSkipLast } else { CGImageAlphaInfo::PremultipliedLast };
    let info = CGBitmapInfo(alpha.0);
    // SAFETY: the sizes describe the buffer exactly; no decode array.
    unsafe {
        CGImage::new(
            w,
            h,
            8,
            32,
            w * 4,
            Some(space),
            info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// Width of the window's border, in points at every size.
const OUTLINE: f64 = 1.0;

/// Runs `f` without Core Animation's implicit animations.
pub(super) fn at_once(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

/// Shows a window above all others, or right under the one numbered `under`.
pub(super) fn bring_up(window: &NSPanel, under: Option<isize>) {
    match under {
        // Among the ordinary windows, or it would be above that one whatever the order.
        Some(number) => {
            window.setLevel(NSNormalWindowLevel);
            window.orderWindow_relativeTo(NSWindowOrderingMode::Below, number);
        }
        None => {
            window.setLevel(NSFloatingWindowLevel);
            window.orderFrontRegardless();
        }
    }
}

struct Panel {
    window: Retained<NSPanel>,
    view: Retained<FloatView>,
    /// The picture, clipped to the round corners, with the border.
    layer: Retained<CALayer>,
    /// Kind and size it shows; `WindowKind::Off` while hidden.
    shown: (WindowKind, u32),
    /// The shadow follows the corners once the first picture is in.
    shadow_stale: bool,
    /// The pictures' theme, which the border follows.
    theme: Option<&'static Theme>,
    /// The buttons to close and to resize the window, there while a layout is
    /// edited or the mouse is over the window.
    close: Corner,
    resize: Corner,
    /// The button that opens the gallery of widgets, there while a layout is edited.
    add: Corner,
    /// The mouse is over the window, not editing: the buttons show.
    hover: bool,
}

impl Panel {
    /// Shows the window above all others, or right under the one numbered `under`.
    fn bring_up(&self, under: Option<isize>) {
        bring_up(&self.window, under);
        // The buttons on its corners stay with it, above it.
        for corner in [&self.close, &self.resize, &self.add] {
            corner.window.setLevel(self.window.level());
        }
    }

    /// Shows or hides the buttons to close and to resize the window.
    fn show_buttons(&self, on: bool) {
        for corner in [&self.close, &self.resize] {
            if on {
                corner.show(&self.window);
            } else {
                corner.hide();
            }
        }
    }

    /// Whether a layout is being edited, for what the mouse does in the views.
    fn set_editing(&self, on: bool) {
        self.view.ivars().editing.set(on);
        self.resize.view.ivars().editing.set(on);
    }

    /// Lays the picture and its corners out for a window of `size` points at
    /// `fraction` of the picture's size, and keeps the buttons on the corners.
    fn fit(&self, size: NSSize, fraction: f64) {
        at_once(|| {
            self.layer.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
            self.layer.setCornerRadius(floating::corner_at(fraction));
        });
        for corner in [&self.close, &self.resize, &self.add] {
            if corner.shown() {
                corner.show(&self.window);
            }
        }
    }
}

/// A layout being edited in the window.
#[derive(Clone, Copy)]
struct Edited {
    /// Where the window was before, to go back to, if it was shown.
    before: Option<NSRect>,
    /// The picture's size in layout units.
    picture: (u32, u32),
}

pub struct FloatingWindow {
    mtm: MainThreadMarker,
    on_event: OnEvent,
    space: Option<CFRetained<CGColorSpace>>,
    panel: Option<Panel>,
    editing: Option<Edited>,
    /// The settings last applied, for when editing ends.
    settings: Option<WindowSettings>,
    /// The size in layout units of the panel's picture lying down, which the strip has.
    strip: (u32, u32),
    /// The number of the window it stays under for now, instead of being above all.
    under: Option<isize>,
    /// What the resize button's tool tip says, for the sizes there are.
    tip: Option<fn(&[u32]) -> String>,
    /// The tool tip of the button that opens the gallery.
    add_tip: &'static str,
}

impl FloatingWindow {
    /// Must be made on the main thread, where AppKit runs.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        let mtm = MainThreadMarker::new().expect("the floating window lives on the main thread");
        // SAFETY: reading an immutable CoreGraphics constant.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        Self { mtm, on_event: Rc::new(on_event), space, panel: None, editing: None, settings: None, strip: (crate::screens::WIDTH, crate::screens::HEIGHT), under: None, tip: None, add_tip: "" }
    }

    /// Speaks the user's language in the buttons' tool tips.
    pub fn set_language(&mut self, t: &Strings) {
        self.tip = Some(t.window_resize_tip);
        self.add_tip = t.add_widget;
        self.tip_sizes();
    }

    /// Says in the resize button's tool tip which sizes there are.
    fn tip_sizes(&self) {
        if let (Some(p), Some(tip)) = (&self.panel, self.tip) {
            let sizes: Vec<u32> = self.sizes().into_iter().filter(|&(_, fits, _)| fits).map(|(size, ..)| size).collect();
            p.resize.view.setToolTip(Some(&NSString::from_str(&tip(&sizes))));
            p.add.view.setToolTip(Some(&NSString::from_str(self.add_tip)));
        }
    }

    fn create(&self) -> Panel {
        let mtm = self.mtm;
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: the panel is kept in a Retained and never closed, only ordered out.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setLevel(NSFloatingWindowLevel);
        window.setFloatingPanel(true);
        window.setHidesOnDeactivate(false);
        window.setBecomesKeyOnlyIfNeeded(true);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        // Pictures are sRGB; with the window in sRGB too, the window server matches
        // them to the display on the GPU instead of this process on the CPU.
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(true);
        // With the default open animation the window stayed at 98% of its size, slightly blurred.
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);

        let view = FloatView::new(mtm, self.on_event.clone());
        // A layer-hosting view, so AppKit leaves the contents to us. The picture
        // is in a sublayer: AppKit sets the view's own layer to clip as the view
        // does (not at all, since macOS 14), which would leave square corners.
        let root = CALayer::new();
        let layer = CALayer::new();
        // SAFETY: plain property setters on a layer we own.
        unsafe {
            layer.setContentsGravity(kCAGravityResize);
            layer.setCornerCurve(kCACornerCurveContinuous);
        }
        // Outside the round corners the window is transparent.
        layer.setMasksToBounds(true);
        root.addSublayer(&layer);
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        window.setContentView(Some(&view));

        let corner = |kind| Corner::new(mtm, kind, &window, self.on_event.clone(), self.space.clone());
        let (close, resize, add) = (corner(Badge::Close), corner(Badge::Resize), corner(Badge::Add));
        Panel {
            window,
            view,
            layer,
            shown: (WindowKind::Off, 0),
            shadow_stale: true,
            theme: None,
            close,
            resize,
            add,
            hover: false,
        }
    }

    /// Keeps the window right under the one with this number, or with None above all others again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        self.under = other;
        if let Some(p) = self.panel.as_ref().filter(|p| p.window.isVisible()) {
            p.bring_up(other);
        }
    }

    /// Shows, hides, resizes or places the window as the settings say. Where it
    /// was left is read only when it first appears; after that the window itself
    /// knows, also while hidden, so it comes back to the edges it was snapped to.
    /// `strip` is the size in layout units of the panel's picture lying down.
    pub fn apply(&mut self, s: &WindowSettings, strip: (u32, u32)) {
        self.settings = Some(s.clone());
        let same_strip = std::mem::replace(&mut self.strip, strip) == strip;
        if self.editing.is_some() {
            return;
        }
        if let Some(p) = &self.panel {
            p.window.setAlphaValue(s.opacity() as f64 / 100.0);
        }
        if s.show == WindowKind::Off {
            if let Some(p) = self.panel.as_mut().filter(|p| p.shown.0 != WindowKind::Off) {
                p.hover = false;
                p.show_buttons(false);
                p.window.orderOut(None);
                // SAFETY: clearing the contents lets the last picture go.
                at_once(|| unsafe { p.layer.setContents(None) });
                p.shown = (WindowKind::Off, 0);
            }
            return;
        }
        let (w, h) = floating::size(s, strip);
        let shown = (s.show, (s.fraction() * 100.0).round() as u32);
        if self.panel.as_ref().is_some_and(|p| p.shown == shown) && (same_strip || s.show == WindowKind::Square) {
            return;
        }
        let f = match &self.panel {
            None => placed(self.mtm, s.position, w, h),
            Some(p) => {
                let now = frame(p.window.frame());
                let (cx, cy) = now.center();
                let area = screen_at(self.mtm, NSPoint::new(cx, cy)).map_or(now, |sc| frame(sc.visibleFrame()));
                floating::resized(now, w, h, area)
            }
        };
        if self.panel.is_none() {
            let panel = self.create();
            panel.window.setAlphaValue(s.opacity() as f64 / 100.0);
            self.panel = Some(panel);
        }
        let Some(panel) = self.panel.as_mut() else { return };
        panel.shown = shown;
        panel.shadow_stale = true;
        panel.resize.view.ivars().picture.set((floating::layout(s.show, strip), shown.1));
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        at_once(|| panel.window.setFrame_display(rect, true));
        panel.fit(rect.size, s.fraction());
        panel.bring_up(self.under);
        let scale = panel.window.backingScaleFactor();
        let position = saved_position(self.mtm, f);
        self.tip_sizes();
        (self.on_event)(Event::Backing(scale));
        if s.position != Some(position) {
            (self.on_event)(Event::Moved(position));
        }
    }

    /// Shows a picture of `size` (in layout units) whose layout is being
    /// edited, at the size last chosen for that if the screen has room for it,
    /// and the mouse then edits it; None goes back to what the settings say.
    /// Returns the fraction of the picture's size it is shown at.
    pub fn edit(&mut self, size: Option<(u32, u32)>) -> f64 {
        let Some((w, h)) = size else {
            let Some(edited) = self.editing.take() else { return 1.0 };
            if let Some(p) = self.panel.as_mut() {
                p.set_editing(false);
                p.show_buttons(false);
                p.add.hide();
                p.window.orderOut(None);
                // SAFETY: clearing the contents lets the last picture go.
                at_once(|| unsafe { p.layer.setContents(None) });
                if let Some(rect) = edited.before {
                    p.window.setFrame_display(rect, false);
                }
                p.shown = (WindowKind::Off, 0);
            }
            if let Some(s) = self.settings.clone() {
                self.apply(&s, self.strip);
            }
            return 1.0;
        };
        if self.panel.is_none() {
            self.panel = Some(self.create());
        }
        let Some(panel) = self.panel.as_mut() else { return 1.0 };
        let before = match self.editing {
            Some(edited) => edited.before,
            None => (panel.shown.0 != WindowKind::Off).then(|| panel.window.frame()),
        };
        self.editing = Some(Edited { before, picture: (w, h) });
        let now = frame(panel.window.frame());
        let (cx, cy) = if panel.shown.0 != WindowKind::Off || before.is_some() {
            now.center()
        } else {
            screens(self.mtm).first().map_or((0.0, 0.0), |sc| frame(sc.visibleFrame()).center())
        };
        let area = screen_at(self.mtm, NSPoint::new(cx, cy))
            .or_else(|| screens(self.mtm).into_iter().next())
            .map_or(Frame::new(0.0, 0.0, w as f64, h as f64), |sc| frame(sc.visibleFrame()));
        let area = floating::edit_area(area);
        let percent = floating::edit_size((w, h), area, self.settings.as_ref().and_then(|s| s.edit_size));
        let fraction = floating::edit_fraction((w, h), area, percent);
        let (fw, fh) = (w as f64 * fraction, h as f64 * fraction);
        let f = floating::snap(Frame::new(cx - fw / 2.0, cy - fh / 2.0, fw, fh), area);
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        panel.set_editing(true);
        // To see what one is doing; `apply` makes it as opaque as it was when editing ends.
        panel.window.setAlphaValue(1.0);
        panel.shown = (WindowKind::Strip, 0);
        panel.shadow_stale = true;
        at_once(|| panel.window.setFrame_display(rect, true));
        panel.fit(rect.size, fraction);
        panel.bring_up(self.under);
        panel.resize.view.ivars().picture.set(((w, h), percent));
        // The buttons stay while editing, whatever the mouse does.
        panel.hover = false;
        panel.show_buttons(true);
        panel.add.show(&panel.window);
        (self.on_event)(Event::Backing(panel.window.backingScaleFactor()));
        self.tip_sizes();
        fraction
    }

    /// Where a window may be whose layout is edited, on the screen its top-left corner is on.
    fn edited_area(&self) -> Option<Frame> {
        let f = frame(self.panel.as_ref()?.window.frame());
        edit_area_at(self.mtm, NSPoint::new(f.x + 1.0, f.y + f.h - 1.0))
    }

    /// The sizes the window can have, in percent of the picture's, each with
    /// whether it is offered and whether it is the one shown. While a layout is
    /// edited, those the screen has no room for are not offered.
    pub fn sizes(&self) -> Vec<(u32, bool, bool)> {
        let Some(panel) = &self.panel else { return Vec::new() };
        let shown = panel.resize.view.ivars().picture.get().1;
        let Some(edited) = self.editing else { return WindowSettings::SIZES.map(|s| (s, true, s == shown)).to_vec() };
        let fit = self.edited_area().map(|area| floating::edit_sizes(edited.picture, area)).unwrap_or_default();
        WindowSettings::EDIT_SIZES.map(|s| (s, fit.contains(&s), s == shown)).to_vec()
    }

    /// While a layout is edited: shows it at `percent` of the picture's size,
    /// keeping the window's top-left corner where the screen has room. Returns
    /// the fraction it is shown at, or None if it is not being edited.
    pub fn resize_edited(&mut self, percent: u32) -> Option<f64> {
        let (edited, area) = (self.editing?, self.edited_area()?);
        let panel = self.panel.as_mut()?;
        let (w, h) = edited.picture;
        let percent = floating::edit_size(edited.picture, area, Some(percent));
        let fraction = floating::edit_fraction(edited.picture, area, percent);
        let (fw, fh) = (w as f64 * fraction, h as f64 * fraction);
        let now = frame(panel.window.frame());
        let f = floating::snap(Frame::new(now.x, now.y + now.h - fh, fw, fh), area);
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        panel.resize.view.ivars().picture.set((edited.picture, percent));
        panel.shadow_stale = true;
        at_once(|| panel.window.setFrame_display(rect, true));
        panel.fit(rect.size, fraction);
        // Until the settings say so too, for a switch to another picture.
        if let Some(s) = self.settings.as_mut() {
            s.edit_size = Some(percent);
        }
        Some(fraction)
    }

    pub fn show_picture(&mut self, rgba: Vec<u8>, width: u32, height: u32, theme: &'static Theme) {
        let (Some(panel), Some(space)) = (&mut self.panel, &self.space) else { return };
        // A picture still on its way when the window was hidden.
        if panel.shown.0 == WindowKind::Off {
            return;
        }
        let Some(picture) = image(space, rgba, width, height, true) else { return };
        let object: &AnyObject = AsRef::<CFType>::as_ref(&*picture).as_ref();
        let outline = theme.outline;
        let border = (!panel.theme.is_some_and(|t| std::ptr::eq(t, theme))).then(|| {
            CGColor::new_srgb(outline.r as f64, outline.g as f64, outline.b as f64, outline.a as f64)
        });
        at_once(|| {
            // SAFETY: a CGImage is what a layer's contents take.
            unsafe { panel.layer.setContents(Some(object)) };
            // A border over the picture's edge, round the same corners. It comes
            // with the first picture, so an empty window never shows one.
            if let Some(color) = &border {
                panel.layer.setBorderColor(Some(color));
                panel.layer.setBorderWidth(OUTLINE);
            }
        });
        panel.theme = Some(theme);
        for corner in [&panel.close, &panel.resize, &panel.add] {
            corner.view.set_theme(theme);
        }
        if panel.shadow_stale {
            panel.window.invalidateShadow();
            panel.shadow_stale = false;
        }
    }

    /// The mouse came over the window or a button on it, or left them all:
    /// shows or hides the buttons on the corners. They stay while a layout is
    /// edited, and while the resize button is held, for the corner only
    /// catches up with the mouse from one size to the next.
    pub fn hover(&mut self, over: bool) {
        if self.editing.is_some() {
            return;
        }
        let Some(p) = self.panel.as_mut() else { return };
        let over = (over || p.resize.view.ivars().hold.get().is_some()) && p.shown.0 != WindowKind::Off;
        if p.hover != over {
            p.hover = over;
            p.show_buttons(over);
        }
    }

    /// Shows or hides the buttons for where the mouse is now, when no event
    /// says so: the window changed under it, or a menu had the mouse.
    pub fn find_mouse(&mut self) {
        let over = self.panel.as_ref().is_some_and(|p| over_window(&p.window, NSEvent::mouseLocation()));
        self.hover(over);
    }

    /// While a layout is edited: the mouse went down on no widget, so the
    /// window moves with it from where it went down, until it comes up.
    pub fn move_with_mouse(&mut self) {
        if let Some(p) = self.panel.as_ref().filter(|_| self.editing.is_some()) {
            let ivars = p.view.ivars();
            ivars.drag.set(ivars.pressed.take());
        }
    }

    /// Resizes the window, by the button on its corner, to `percent` of the
    /// picture's size at once, keeping its top-left corner; the settings
    /// then follow. Returns whether it did (not while a layout is edited).
    pub fn resize(&mut self, percent: u32) -> bool {
        if self.editing.is_some() {
            return false;
        }
        let (Some(mut s), Some(panel)) = (self.settings.clone(), self.panel.as_mut()) else { return false };
        if panel.shown.0 == WindowKind::Off {
            return false;
        }
        s.size = percent;
        let (w, h) = floating::size(&s, self.strip);
        let now = frame(panel.window.frame());
        let f = Frame::new(now.x, now.y + now.h - h, w, h);
        let top_left = NSPoint::new(now.x + 1.0, now.y + now.h - 1.0);
        let area = screen_at(self.mtm, top_left).map_or(f, |sc| frame(sc.visibleFrame()));
        let f = floating::snap(f, area);
        panel.shown = (s.show, (s.fraction() * 100.0).round() as u32);
        panel.shadow_stale = true;
        panel.resize.view.ivars().picture.set((floating::layout(s.show, self.strip), panel.shown.1));
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        at_once(|| panel.window.setFrame_display(rect, true));
        panel.fit(rect.size, s.fraction());
        let position = saved_position(self.mtm, f);
        if s.position != Some(position) {
            s.position = Some(position);
            (self.on_event)(Event::Moved(position));
        }
        self.settings = Some(s);
        self.find_mouse();
        true
    }

    /// Where the window is on the screen, y growing upward.
    pub fn frame(&self) -> Option<Frame> {
        self.panel.as_ref().map(|p| frame(p.window.frame()))
    }

    /// Where the point `middle` of the screen is, as a fraction of the picture
    /// from its top left, if the mouse at `mouse` is over the window.
    pub fn picture_point(&self, mouse: (f64, f64), middle: (f64, f64)) -> Option<(f64, f64)> {
        let f = self.frame().filter(|f| f.contains(mouse.0, mouse.1))?;
        Some(((middle.0 - f.x) / f.w.max(1.0), (f.y + f.h - middle.1) / f.h.max(1.0)))
    }

    /// The view to anchor a context menu to.
    pub fn view(&self) -> Option<*const c_void> {
        self.panel.as_ref().map(|p| Retained::as_ptr(&p.view) as *const c_void)
    }
}
