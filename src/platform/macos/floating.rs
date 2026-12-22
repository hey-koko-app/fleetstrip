//! The floating window on macOS: a borderless panel above other windows and on
//! every Space, which does not take the focus from the app in front. It shows
//! the engine's pictures as the contents of its layer, and moves itself when
//! dragged, snapping to the edges of the screen. A sideways swipe on it, or a
//! turn of the mouse's wheel, goes to another desktop. Only the settings window
//! goes above it, while that is in front.

use crate::config::{WindowKind, WindowSettings};
use crate::floating::{self, Event, Frame, Pointer};
use crate::theme::{DARK, Theme};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSColor, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventPhase, NSFloatingWindowLevel, NSNormalWindowLevel,
    NSPanel, NSResponder, NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindowAnimationBehavior, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_graphics::{
    CGBitmapInfo, CGColor, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize};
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
    /// The trackpad gesture going on: how far the fingers went sideways, and
    /// whether it already switched (once per gesture).
    swipe: Cell<(f64, bool)>,
    /// When the mouse's wheel last switched.
    wheel: Cell<Option<Instant>>,
    /// A layout is being edited: the mouse works on it instead of moving the window.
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
                (self.ivars().on_event)(Event::Pointer(Pointer::Drag, self.point(event)));
                return;
            }
            let (Some(mut drag), Some(window)) = (self.ivars().drag.get(), self.window()) else { return };
            // Screen coordinates, so the window moving under the mouse does not feed back.
            let mouse = NSEvent::mouseLocation();
            let size = window.frame().size;
            let wanted = Frame::new(
                drag.origin.x + mouse.x - drag.mouse.x,
                drag.origin.y + mouse.y - drag.mouse.y,
                size.width,
                size.height,
            );
            let to = match screen_at(self.mtm(), mouse) {
                Some(screen) => floating::snap(wanted, frame(screen.visibleFrame())),
                None => wanted,
            };
            window.setFrameOrigin(NSPoint::new(to.x, to.y));
            drag.moved = true;
            self.ivars().drag.set(Some(drag));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.ivars().editing.get() {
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

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if self.ivars().editing.get() {
                (self.ivars().on_event)(Event::Pointer(Pointer::Leave, (0.0, 0.0)));
            }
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
            swipe: Cell::new((0.0, false)),
            wheel: Cell::new(None),
            editing: Cell::new(false),
            on_event,
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
        // SAFETY: NSView's designated initializer, on a freshly allocated view.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect] };
        // Mouse movements over the view, also while another app is in front,
        // for showing what the mouse is over while a layout is edited.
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

    /// Where an event happened, as a fraction of the picture from its top left.
    fn point(&self, event: &NSEvent) -> (f64, f64) {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        let b = self.bounds();
        let (w, h) = (b.size.width.max(1.0), b.size.height.max(1.0));
        ((p.x / w).clamp(0.0, 1.0), (1.0 - p.y / h).clamp(0.0, 1.0))
    }
}

struct CloseIvars {
    /// Under the mouse, or pressed with the mouse still on it: drawn red.
    lit: Cell<bool>,
    /// The pictures' theme, which the button follows.
    theme: Cell<&'static Theme>,
    space: Option<CFRetained<CGColorSpace>>,
    layer: Retained<CALayer>,
    on_event: OnEvent,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and CloseView does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CloseIvars]
    /// The button that stops editing, in a small window of its own on the
    /// floating window's top-right corner, half outside it.
    struct CloseView;

    impl CloseView {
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
            self.light(self.on_it(event));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.light(self.on_it(event));
        }

        /// Let go on the button, not after sliding off it: editing stops.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.on_it(event) {
                (self.ivars().on_event)(Event::Close);
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.light(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.light(false);
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            self.draw();
        }
    }
);

impl CloseView {
    fn new(mtm: MainThreadMarker, on_event: OnEvent, space: Option<CFRetained<CGColorSpace>>) -> Retained<Self> {
        let layer = CALayer::new();
        // SAFETY: a plain property setter on a layer we own.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        let ivars = CloseIvars { lit: Cell::new(false), theme: Cell::new(&DARK), space, layer: layer.clone(), on_event };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(floating::CLOSE, floating::CLOSE));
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

    /// Whether an event is on the round button, not in a corner beside it.
    fn on_it(&self, event: &NSEvent) -> bool {
        let p = self.convertPoint_fromView(event.locationInWindow(), None);
        let b = self.bounds();
        let (dx, dy) = (p.x - b.size.width / 2.0, p.y - b.size.height / 2.0);
        (dx * dx + dy * dy).sqrt() <= floating::CLOSE / 2.0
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
        let Some(p) = crate::screens::close_badge(i.theme.get(), i.lit.get(), scale as f32) else { return };
        let (w, h) = (p.width(), p.height());
        let Some(picture) = image(space, p.take(), w, h, false) else { return };
        let object: &AnyObject = AsRef::<CFType>::as_ref(&*picture).as_ref();
        // SAFETY: a CGImage is what a layer's contents take.
        at_once(|| unsafe { i.layer.setContents(Some(object)) });
    }
}

fn frame(r: NSRect) -> Frame {
    Frame::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

fn screens(mtm: MainThreadMarker) -> Vec<Retained<NSScreen>> {
    NSScreen::screens(mtm).iter().collect()
}

/// The screen under a point, in screen coordinates.
fn screen_at(mtm: MainThreadMarker, p: NSPoint) -> Option<Retained<NSScreen>> {
    screens(mtm).into_iter().find(|s| frame(s.frame()).contains(p.x, p.y))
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
fn image(space: &CGColorSpace, rgba: Vec<u8>, width: u32, height: u32, opaque: bool) -> Option<CFRetained<CGImage>> {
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
fn at_once(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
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
    /// The close button's window, on the corner while a layout is edited.
    close: Retained<NSPanel>,
    close_view: Retained<CloseView>,
}

impl Panel {
    /// Shows the window above all others, or right under the one numbered `under`.
    fn bring_up(&self, under: Option<isize>) {
        match under {
            // Among the ordinary windows, or it would be above that one whatever the order.
            Some(number) => {
                self.window.setLevel(NSNormalWindowLevel);
                self.window.orderWindow_relativeTo(NSWindowOrderingMode::Below, number);
            }
            None => {
                self.window.setLevel(NSFloatingWindowLevel);
                self.window.orderFrontRegardless();
            }
        }
        // The close button stays with it, above it.
        self.close.setLevel(self.window.level());
    }

    /// Puts the close button on the window's top-right corner, half outside it.
    fn show_close(&self) {
        let (f, s) = (self.window.frame(), floating::CLOSE);
        let corner = NSPoint::new(f.origin.x + f.size.width - s / 2.0, f.origin.y + f.size.height - s / 2.0);
        self.close.setFrame_display(NSRect::new(corner, NSSize::new(s, s)), false);
        if self.close.parentWindow().is_none() {
            // SAFETY: the panel keeps both windows, which are never closed, only ordered out.
            unsafe { self.window.addChildWindow_ordered(&self.close, NSWindowOrderingMode::Above) };
        }
        self.close_view.draw();
    }

    fn hide_close(&self) {
        if self.close.parentWindow().is_some() {
            self.window.removeChildWindow(&self.close);
        }
        self.close.orderOut(None);
        self.close_view.ivars().lit.set(false);
    }
}

pub struct FloatingWindow {
    mtm: MainThreadMarker,
    on_event: OnEvent,
    space: Option<CFRetained<CGColorSpace>>,
    panel: Option<Panel>,
    /// While a layout is edited: where the window was before, to go back to.
    editing: Option<Option<NSRect>>,
    /// The settings last applied, for when editing ends.
    settings: Option<WindowSettings>,
    /// The number of the window it stays under for now, instead of being above all.
    under: Option<isize>,
}

impl FloatingWindow {
    /// Must be made on the main thread, where AppKit runs.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        let mtm = MainThreadMarker::new().expect("the floating window lives on the main thread");
        // SAFETY: reading an immutable CoreGraphics constant.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        Self { mtm, on_event: Rc::new(on_event), space, panel: None, editing: None, settings: None, under: None }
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

        let size = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(floating::CLOSE, floating::CLOSE));
        let close = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), size, style, NSBackingStoreType::Buffered, false);
        // SAFETY: as for the window, kept and only ordered out.
        unsafe { close.setReleasedWhenClosed(false) };
        close.setFloatingPanel(true);
        close.setHidesOnDeactivate(false);
        close.setBecomesKeyOnlyIfNeeded(true);
        close.setCollectionBehavior(window.collectionBehavior());
        close.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        close.setOpaque(false);
        close.setBackgroundColor(Some(&NSColor::clearColor()));
        close.setHasShadow(true);
        close.setAnimationBehavior(NSWindowAnimationBehavior::None);
        let close_view = CloseView::new(mtm, self.on_event.clone(), self.space.clone());
        close.setContentView(Some(&close_view));
        Panel { window, view, layer, shown: (WindowKind::Off, 0), shadow_stale: true, theme: None, close, close_view }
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
    pub fn apply(&mut self, s: &WindowSettings) {
        self.settings = Some(s.clone());
        if self.editing.is_some() {
            return;
        }
        if let Some(p) = &self.panel {
            p.window.setAlphaValue(s.opacity() as f64 / 100.0);
        }
        if s.show == WindowKind::Off {
            if let Some(p) = self.panel.as_mut().filter(|p| p.shown.0 != WindowKind::Off) {
                p.window.orderOut(None);
                // SAFETY: clearing the contents lets the last picture go.
                at_once(|| unsafe { p.layer.setContents(None) });
                p.shown = (WindowKind::Off, 0);
            }
            return;
        }
        let (w, h) = floating::size(s);
        let shown = (s.show, (s.fraction() * 100.0).round() as u32);
        if self.panel.as_ref().is_some_and(|p| p.shown == shown) {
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
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        at_once(|| {
            panel.window.setFrame_display(rect, true);
            panel.layer.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), rect.size));
            panel.layer.setCornerRadius(floating::corner_radius(s));
        });
        panel.bring_up(self.under);
        let scale = panel.window.backingScaleFactor();
        let position = saved_position(self.mtm, f);
        (self.on_event)(Event::Backing(scale));
        if s.position != Some(position) {
            (self.on_event)(Event::Moved(position));
        }
    }

    /// Shows a picture of `size` (in layout units) whose layout is being
    /// edited, as large as fits on the screen, and the mouse then edits it;
    /// None goes back to what the settings say. Returns the fraction of the
    /// picture's size it is shown at.
    pub fn edit(&mut self, size: Option<(u32, u32)>) -> f64 {
        let Some((w, h)) = size else {
            let Some(before) = self.editing.take() else { return 1.0 };
            if let Some(p) = self.panel.as_mut() {
                p.view.ivars().editing.set(false);
                p.hide_close();
                p.window.orderOut(None);
                // SAFETY: clearing the contents lets the last picture go.
                at_once(|| unsafe { p.layer.setContents(None) });
                if let Some(rect) = before {
                    p.window.setFrame_display(rect, false);
                }
                p.shown = (WindowKind::Off, 0);
            }
            if let Some(s) = self.settings.clone() {
                self.apply(&s);
            }
            return 1.0;
        };
        if self.panel.is_none() {
            self.panel = Some(self.create());
        }
        let Some(panel) = self.panel.as_mut() else { return 1.0 };
        if self.editing.is_none() {
            let shown = panel.shown.0 != WindowKind::Off;
            self.editing = Some(shown.then(|| panel.window.frame()));
        }
        let now = frame(panel.window.frame());
        let (cx, cy) = if panel.shown.0 != WindowKind::Off || self.editing.is_some_and(|b| b.is_some()) {
            now.center()
        } else {
            screens(self.mtm).first().map_or((0.0, 0.0), |sc| frame(sc.visibleFrame()).center())
        };
        let area = screen_at(self.mtm, NSPoint::new(cx, cy))
            .or_else(|| screens(self.mtm).into_iter().next())
            .map_or(Frame::new(0.0, 0.0, w as f64, h as f64), |sc| frame(sc.visibleFrame()));
        let area = floating::edit_area(area);
        let fraction = floating::edit_fraction((w, h), area);
        let (fw, fh) = (w as f64 * fraction, h as f64 * fraction);
        let f = floating::snap(Frame::new(cx - fw / 2.0, cy - fh / 2.0, fw, fh), area);
        let rect = NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.w, f.h));
        panel.view.ivars().editing.set(true);
        // To see what one is doing; `apply` makes it as opaque as it was when editing ends.
        panel.window.setAlphaValue(1.0);
        panel.shown = (WindowKind::Strip, 0);
        panel.shadow_stale = true;
        at_once(|| {
            panel.window.setFrame_display(rect, true);
            panel.layer.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), rect.size));
            panel.layer.setCornerRadius(floating::corner_at(fraction));
        });
        panel.bring_up(self.under);
        panel.show_close();
        (self.on_event)(Event::Backing(panel.window.backingScaleFactor()));
        fraction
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
        panel.close_view.set_theme(theme);
        if panel.shadow_stale {
            panel.window.invalidateShadow();
            panel.shadow_stale = false;
        }
    }

    /// The view to anchor a context menu to.
    pub fn view(&self) -> Option<*const c_void> {
        self.panel.as_ref().map(|p| Retained::as_ptr(&p.view) as *const c_void)
    }
}
