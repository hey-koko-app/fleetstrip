//! The gallery on macOS: a panel beside the layout being edited, above other
//! windows as that is and without taking the focus. Each preview is a view of
//! its own, which carries a picture of the widget under the mouse, nearly as
//! large as it will be, when it is dragged; the app is told where that is all
//! along.

use super::floating::{at_once, bring_up, frame, image, screen_at};
use crate::floating::Frame;
use crate::gallery::{self, Event, Shown};
use crate::layout::Kind;
use crate::snapshot::Sample;
use crate::theme::{Mode, Theme};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSColorSpace, NSControlSize,
    NSEvent, NSFont, NSLineBreakMode, NSPanel, NSPopUpButton, NSPopUpMenuWindowLevel, NSResponder, NSScreen, NSScrollView,
    NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindowAnimationBehavior, NSWindowButton, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_graphics::{CGColor, CGColorSpace, kCGColorSpaceSRGB};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, kCAGravityResize};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How far the mouse goes with a preview held, in points, before it carries the widget instead of clicking it.
const CLICK: f64 = 4.0;
/// How large the widget carried is, of its size on the layout, and how opaque:
/// where it would land shows round it, and what is under it through it.
const CARRIED: f64 = 0.9;
const OPAQUE: f64 = 0.8;
/// How much narrower the choice of sizes is than it would be, for its arrows to be by the size, in points.
const TIGHTER: f64 = 12.0;
/// How high the line at the window's foot is, in points.
const FOOT: f64 = 32.0;
/// The corner radius of a card with the unit of nothing round it, in units of the layout.
const CORNER: f64 = 23.0;

/// What the window's views share.
struct Shared {
    on_event: Box<dyn Fn(Event)>,
    shown: RefCell<Shown>,
    sample: RefCell<Sample>,
    space: Option<CFRetained<CGColorSpace>>,
}

impl Shared {
    /// Shows a widget in `layer`, drawn at `scale` pixels per unit.
    fn draw(&self, layer: &CALayer, kind: Kind, size: [u8; 2], scale: f64) {
        let shown = self.shown.borrow();
        let picture = match self.sample.borrow().widget(kind, size, shown.board, scale as f32, &shown.look) {
            Ok(p) => p,
            Err(e) => return eprintln!("FleetStrip: cannot draw {kind:?} for the gallery: {e}"),
        };
        let (w, h) = (picture.width(), picture.height());
        let Some(picture) = self.space.as_ref().and_then(|space| image(space, picture.take(), w, h, false)) else { return };
        let object: &AnyObject = AsRef::<CFType>::as_ref(&*picture).as_ref();
        // SAFETY: a CGImage is what a layer's contents take.
        at_once(|| unsafe { layer.setContents(Some(object)) });
    }
}

/// The widget being dragged: a window with its picture.
struct Carried {
    window: Retained<NSPanel>,
    size: NSSize,
    /// From the window's bottom left to the mouse.
    held: (f64, f64),
}

struct PreviewIvars {
    shared: Rc<Shared>,
    kind: Kind,
    size: Cell<[u8; 2]>,
    layer: Retained<CALayer>,
    /// Where the mouse went down on it, in screen points.
    pressed: Cell<Option<NSPoint>>,
    carried: RefCell<Option<Carried>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and Preview does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PreviewIvars]
    /// A widget as it would look, to be dragged onto the layout or clicked.
    struct Preview;

    impl Preview {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.ivars().pressed.set(Some(NSEvent::mouseLocation()));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            let Some(from) = self.ivars().pressed.get() else { return };
            let mouse = NSEvent::mouseLocation();
            if self.ivars().carried.borrow().is_none() {
                if (mouse.x - from.x).hypot(mouse.y - from.y) < CLICK {
                    return;
                }
                self.pick_up(from);
            }
            self.carry(mouse);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            let i = self.ivars();
            let pressed = i.pressed.take();
            if let Some(carried) = i.carried.take() {
                carried.window.orderOut(None);
                (i.shared.on_event)(Event::Drop);
            } else if pressed.is_some() {
                (i.shared.on_event)(Event::Add(i.kind, i.size.get()));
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

        /// Pressed by VoiceOver, as by a click.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            let i = self.ivars();
            (i.shared.on_event)(Event::Add(i.kind, i.size.get()));
            true
        }
    }
);

impl Preview {
    fn new(mtm: MainThreadMarker, shared: Rc<Shared>, kind: Kind, size: [u8; 2], name: &NSString) -> Retained<Self> {
        let layer = CALayer::new();
        // SAFETY: a plain property setter on a layer we own.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        let ivars = PreviewIvars { shared, kind, size: Cell::new(size), layer: layer.clone(), pressed: Cell::new(None), carried: RefCell::new(None) };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's designated initializer, on a freshly allocated view.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: the view owns the area and outlives it; no user info.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None)
        };
        view.addTrackingArea(&area);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        // SAFETY: NSView's own accessibility setters, with the types they take.
        unsafe {
            let _: () = msg_send![&view, setAccessibilityElement: true];
            let _: () = msg_send![&view, setAccessibilityRole: &*NSString::from_str("AXButton")];
            let _: () = msg_send![&view, setAccessibilityLabel: name];
        }
        view
    }

    fn scale(&self) -> f64 {
        self.window().map_or(2.0, |w| w.backingScaleFactor())
    }

    fn draw(&self) {
        let i = self.ivars();
        i.shared.draw(&i.layer, i.kind, i.size.get(), gallery::SCALE * self.scale());
    }

    /// An edge round the card under the mouse.
    fn light(&self, on: bool) {
        let i = self.ivars();
        let shown = i.shared.shown.borrow();
        let c = Theme::get(shown.look.mode).cpu;
        // The preview may be shown smaller than it is, to fit the window.
        let whole = gallery::preview_size(i.size.get(), shown.board, 1.0).0;
        at_once(|| {
            i.layer.setCornerRadius(CORNER * self.bounds().size.width / whole);
            i.layer.setBorderColor(Some(&CGColor::new_srgb(c.r as f64, c.g as f64, c.b as f64, 1.0)));
            i.layer.setBorderWidth(if on { 2.0 } else { 0.0 });
        });
    }

    /// The mouse, which went down at `from`, takes the widget along: a picture
    /// nearly as large as it is on the layout, held where the preview was.
    fn pick_up(&self, from: NSPoint) {
        let (i, mtm) = (self.ivars(), self.mtm());
        let Some(window) = self.window() else { return };
        let (board, fraction) = {
            let shown = i.shared.shown.borrow();
            (shown.board, shown.fraction)
        };
        let at = self.convertPoint_fromView(window.convertPointFromScreen(from), None);
        let b = self.bounds().size;
        let (w, h) = gallery::preview_size(i.size.get(), board, fraction * CARRIED);
        let size = NSSize::new(w, h);
        let layer = CALayer::new();
        // SAFETY: a plain property setter on a layer we own.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        i.shared.draw(&layer, i.kind, i.size.get(), fraction * CARRIED * self.scale());
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let rect = NSRect::new(NSPoint::ZERO, size);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), rect, style, NSBackingStoreType::Buffered, false);
        // SAFETY: the panel is kept in a Retained and never closed, only ordered out.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
        panel.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setAlphaValue(OPAQUE);
        panel.setHasShadow(true);
        panel.setIgnoresMouseEvents(true);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        let view = NSView::initWithFrame(NSView::alloc(mtm), rect);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));
        let held = (at.x / b.width.max(1.0) * w, at.y / b.height.max(1.0) * h);
        i.carried.replace(Some(Carried { window: panel, size, held }));
    }

    /// Forgets the drag, if there is one: the widget is not added.
    fn let_go(&self) {
        let i = self.ivars();
        i.pressed.set(None);
        if let Some(carried) = i.carried.take() {
            carried.window.orderOut(None);
            (i.shared.on_event)(Event::Carry(i.kind, i.size.get(), None));
            (i.shared.on_event)(Event::Drop);
        }
    }

    /// Takes the widget where the mouse is, and tells the app.
    fn carry(&self, mouse: NSPoint) {
        let i = self.ivars();
        {
            let carried = i.carried.borrow();
            let Some(c) = carried.as_ref() else { return };
            let origin = NSPoint::new(mouse.x - c.held.0, mouse.y - c.held.1);
            c.window.setFrameOrigin(origin);
            c.window.orderFrontRegardless();
            let middle = (origin.x + c.size.width / 2.0, origin.y + c.size.height / 2.0);
            // Over the gallery it goes nowhere, even where that lies over the layout.
            let home = self.window().is_some_and(|w| frame(w.frame()).contains(mouse.x, mouse.y));
            (i.shared.on_event)(Event::Carry(i.kind, i.size.get(), (!home).then_some(((mouse.x, mouse.y), middle))));
        }
    }
}

/// A preview with its name under it and, if there are several, its sizes to choose from.
struct Tile {
    preview: Retained<Preview>,
    name: Retained<NSTextField>,
    choice: Option<Retained<NSPopUpButton>>,
    choice_width: f64,
    sizes: Vec<[u8; 2]>,
}

struct WallIvars {
    shared: Rc<Shared>,
    titles: Vec<Retained<NSTextField>>,
    /// The tiles of each group.
    tiles: Vec<Vec<Tile>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and Wall does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WallIvars]
    /// All the previews, in groups, which scroll in the window.
    struct Wall;

    impl Wall {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The window was made wider or narrower: the previews flow anew.
        #[unsafe(method(resizeWithOldSuperviewSize:))]
        fn resize_with_superview(&self, _old: NSSize) {
            self.lay_out();
        }

        /// Another size was chosen for a preview, by the button with its number.
        #[unsafe(method(sizeChosen:))]
        fn size_chosen(&self, button: &NSPopUpButton) {
            let Some(tile) = self.ivars().tiles.iter().flatten().nth(button.tag().max(0) as usize) else { return };
            let Some(&size) = tile.sizes.get(button.indexOfSelectedItem().max(0) as usize) else { return };
            tile.preview.ivars().size.set(size);
            tile.preview.draw();
            self.lay_out();
            // The name goes last, as the choice of sizes beside it is where the mouse is.
            self.scrollRectToVisible(tile.preview.frame());
            self.scrollRectToVisible(tile.name.frame());
        }

        /// Dragged onto a screen with another pixel density.
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            self.draw();
        }
    }
);

impl Wall {
    fn new(mtm: MainThreadMarker, shared: Rc<Shared>) -> Retained<Self> {
        let (board, t) = {
            let shown = shared.shown.borrow();
            (shown.board, shown.lang.strings())
        };
        let label = |text: &str, font: &NSFont| {
            let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            label.setFont(Some(font));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label
        };
        let bold = NSFont::boldSystemFontOfSize(14.0);
        let plain = NSFont::systemFontOfSize(12.0);
        let mut titles = Vec::new();
        let mut tiles: Vec<Vec<Tile>> = Vec::new();
        for (title, kinds) in gallery::groups(t) {
            titles.push(label(title, &bold));
            let mut group = Vec::new();
            for &kind in kinds {
                let Some(first) = gallery::first_size(kind, board) else { continue };
                let name = (t.widget_name)(kind);
                let preview = Preview::new(mtm, shared.clone(), kind, first, &NSString::from_str(name));
                let sizes = gallery::sizes(kind, board);
                let choice = (sizes.len() > 1).then(|| {
                    let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
                    for s in &sizes {
                        b.addItemWithTitle(&NSString::from_str(&format!("{} × {}", s[0], s[1])));
                    }
                    b.selectItemAtIndex(sizes.iter().position(|s| *s == first).unwrap_or(0) as isize);
                    b.setTag((tiles.iter().map(Vec::len).sum::<usize>() + group.len()) as isize);
                    b.setControlSize(NSControlSize::Small);
                    b.setFont(Some(&NSFont::systemFontOfSize(11.0)));
                    b.setBordered(false);
                    b.sizeToFit();
                    b
                });
                let choice_width = choice.as_ref().map_or(0.0, |b| b.frame().size.width - TIGHTER);
                group.push(Tile { preview, name: label(name, &plain), choice, choice_width, sizes });
            }
            tiles.push(group);
        }
        let this = Self::alloc(mtm).set_ivars(WallIvars { shared, titles, tiles });
        // SAFETY: NSView's designated initializer, on a freshly allocated view.
        let wall: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        wall.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        for title in &wall.ivars().titles {
            wall.addSubview(title);
        }
        for tile in wall.ivars().tiles.iter().flatten() {
            wall.addSubview(&tile.preview);
            wall.addSubview(&tile.name);
            if let Some(choice) = &tile.choice {
                // SAFETY: the wall has the method, and holds the button, which does not outlive it.
                unsafe {
                    choice.setTarget(Some(&wall));
                    choice.setAction(Some(sel!(sizeChosen:)));
                }
                wall.addSubview(choice);
            }
        }
        wall
    }

    /// Puts everything where it goes in the width there is.
    fn lay_out(&self) {
        // SAFETY: the superview, if any, is alive while this runs on the main thread.
        let Some(room) = (unsafe { self.superview() }).map(|v| v.bounds().size) else { return };
        let i = self.ivars();
        let board = i.shared.shown.borrow().board;
        let sizes = |group: &Vec<Tile>| group.iter().map(|t| gallery::preview_size(t.preview.ivars().size.get(), board, gallery::SCALE)).collect();
        let flow = gallery::flow(room.width, &i.tiles.iter().map(sizes).collect::<Vec<_>>());
        let rect = |f: &Frame| NSRect::new(NSPoint::new(f.x.round(), f.y.round()), NSSize::new(f.w, f.h));
        for (title, at) in i.titles.iter().zip(&flow.titles) {
            title.setFrame(rect(at));
        }
        for (tile, (preview, name)) in i.tiles.iter().flatten().zip(&flow.previews) {
            tile.preview.setFrame(rect(preview));
            let choice = tile.choice_width;
            // The label's line sits lower in its frame than the button's.
            tile.name.setFrame(rect(&Frame { y: name.y - 1.0, w: name.w - choice, h: name.h - 3.0, ..*name }));
            if let Some(b) = &tile.choice {
                b.setFrame(rect(&Frame { x: name.x + name.w - choice, y: name.y - 2.0, w: choice, ..*name }));
            }
        }
        self.setFrameSize(NSSize::new(room.width, flow.height.max(room.height)));
    }

    fn draw(&self) {
        for tile in self.ivars().tiles.iter().flatten() {
            tile.preview.draw();
        }
    }

    /// Forgets a drag, before the previews go away under the mouse.
    fn let_go(&self) {
        for tile in self.ivars().tiles.iter().flatten() {
            tile.preview.let_go();
        }
    }
}

struct Open {
    window: Retained<NSPanel>,
    scroll: Retained<NSScrollView>,
    wall: Retained<Wall>,
    /// The line at the window's foot: what to do, or what is wrong.
    foot: Retained<NSTextField>,
    shared: Rc<Shared>,
}

impl Open {
    fn new(mtm: MainThreadMarker, on_event: Rc<dyn Fn(Event)>, shown: &Shown, at: Frame) -> Self {
        // SAFETY: reading an immutable CoreGraphics constant.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        let sample = RefCell::new(Sample::new(shown.lang));
        let shared = Rc::new(Shared { on_event: Box::new(move |e| on_event(e)), shown: RefCell::new(shown.clone()), sample, space });
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable | NSWindowStyleMask::NonactivatingPanel;
        let rect = NSRect::new(NSPoint::new(at.x, at.y), NSSize::new(at.w, at.h));
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), rect, style, NSBackingStoreType::Buffered, false);
        // SAFETY: the panel is kept in a Retained, and only hidden when it is closed.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setFloatingPanel(true);
        window.setHidesOnDeactivate(false);
        window.setBecomesKeyOnlyIfNeeded(true);
        window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
        // It is resized by its edges, and goes away with the layout edited.
        for button in [NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
            if let Some(b) = window.standardWindowButton(button) {
                b.setHidden(true);
            }
        }
        window.setMinSize(NSSize::new(gallery::LEAST.0, gallery::LEAST.1));
        // The frame, title bar included, is what was placed.
        window.setFrame_display(rect, false);
        let content = NSView::initWithFrame(NSView::alloc(mtm), window.contentRectForFrameRect(rect));
        let size = content.frame().size;
        let scroll = NSScrollView::initWithFrame(
            NSScrollView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, FOOT), NSSize::new(size.width, size.height - FOOT)),
        );
        scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        content.addSubview(&scroll);
        let foot = NSTextField::labelWithString(&NSString::new(), mtm);
        foot.setFrame(NSRect::new(NSPoint::new(20.0, (FOOT - 16.0) / 2.0), NSSize::new(size.width - 40.0, 16.0)));
        foot.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        foot.setAlignment(NSTextAlignment::Center);
        foot.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        foot.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        content.addSubview(&foot);
        window.setContentView(Some(&content));
        let wall = Wall::new(mtm, shared.clone());
        let open = Self { window, scroll, wall, foot, shared };
        open.put_wall();
        open
    }

    /// Shows the previews, made anew, from the top.
    fn put_wall(&self) {
        let shown = self.shared.shown.borrow().clone();
        self.scroll.setDocumentView(Some(&self.wall));
        self.wall.lay_out();
        self.wall.draw();
        self.window.setTitle(&NSString::from_str(shown.lang.strings().add_widget));
        self.dress(&shown);
        self.say(None);
    }

    /// The window goes with its previews, light or dark, whatever the system is.
    fn dress(&self, shown: &Shown) {
        // SAFETY: reading immutable AppKit constants.
        let name = unsafe {
            match shown.look.mode {
                Mode::Dark => NSAppearanceNameDarkAqua,
                Mode::Light => NSAppearanceNameAqua,
            }
        };
        // SAFETY: the window's own setter, with the appearance it takes.
        let _: () = unsafe { msg_send![&self.window, setAppearance: &*NSAppearance::appearanceNamed(name).expect("a system appearance")] };
    }

    /// Says something at the window's foot, or what to do there (None).
    fn say(&self, problem: Option<&str>) {
        let hint = self.shared.shown.borrow().lang.strings().gallery_hint;
        self.foot.setStringValue(&NSString::from_str(problem.unwrap_or(hint)));
        let color = if problem.is_some() { NSColor::systemOrangeColor() } else { NSColor::secondaryLabelColor() };
        self.foot.setTextColor(Some(&color));
    }

    fn follow(&mut self, shown: &Shown) {
        let was = self.shared.shown.replace(shown.clone());
        if was.lang != shown.lang {
            self.shared.sample.replace(Sample::new(shown.lang));
        }
        if was.lang != shown.lang || was.board != shown.board {
            self.wall.let_go();
            self.wall = Wall::new(self.window.mtm(), self.shared.clone());
            self.put_wall();
        } else if was.look != shown.look {
            self.dress(shown);
            self.wall.draw();
        }
    }
}

pub struct GalleryWindow {
    on_event: Rc<dyn Fn(Event)>,
    open: Option<Open>,
    /// The number of the window it stays under for now, instead of being above all.
    under: Option<isize>,
}

impl GalleryWindow {
    /// The window, not open yet. `on_event` hears what is done in it.
    pub fn new(on_event: impl Fn(Event) + 'static) -> Self {
        Self { on_event: Rc::new(on_event), open: None, under: None }
    }

    pub fn is_open(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.window.isVisible())
    }

    /// Opens the window beside the layout edited at `beside`, or brings it to the front.
    pub fn open(&mut self, shown: &Shown, beside: Frame) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if !self.is_open() {
            let (x, y) = beside.center();
            let screen = screen_at(mtm, NSPoint::new(x, y)).or_else(|| NSScreen::mainScreen(mtm));
            let at = gallery::place(beside, screen.map_or(beside, |s| frame(s.visibleFrame())));
            self.open = Some(Open::new(mtm, self.on_event.clone(), shown, at));
        } else {
            self.follow(shown);
        }
        self.say(None);
        if let Some(o) = &self.open {
            bring_up(&o.window, self.under);
        }
    }

    /// Closes the window, and lets its pictures go.
    pub fn close(&mut self) {
        if let Some(o) = self.open.take() {
            o.wall.let_go();
            o.window.orderOut(None);
        }
    }

    /// Brings the window up to date while it is open.
    pub fn follow(&mut self, shown: &Shown) {
        if let Some(o) = self.open.as_mut().filter(|o| o.window.isVisible()) {
            o.follow(shown);
        }
    }

    /// Says what is wrong at the window's foot, or what to do there (None).
    pub fn say(&self, problem: Option<&str>) {
        if let Some(o) = &self.open {
            o.say(problem);
        }
    }

    /// Keeps the window right under the one with this number, or with None above all others again.
    pub fn stay_under(&mut self, other: Option<isize>) {
        self.under = other;
        if let Some(o) = self.open.as_ref().filter(|o| o.window.isVisible()) {
            bring_up(&o.window, other);
        }
    }
}
