//! A slider in a menu, such as the panel's brightness in the menu bar icon's
//! menu: a row with a title, the slider and its value, which AppKit draws in
//! place of a menu item. It answers while the menu stays open, so the panel
//! follows the knob as it is dragged, and it shows its own value: nothing else
//! in the menu changes while it moves, which would make the menu lay itself
//! out again.
//!
//! The slider draws itself and follows the mouse's own down, dragged and up
//! events. AppKit's NSSlider runs a loop of its own while dragged, which the
//! menus of macOS 26 interrupt when they take the focus back: it then answered
//! no more clicks until the app restarted.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSColor, NSEvent, NSFont, NSMenu, NSMenuItem, NSResponder, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;
use std::ffi::c_void;

/// The row's size in points; the menu is at least this wide and stretches it.
const WIDTH: f64 = 280.0;
const HEIGHT: f64 = 26.0;
/// Room left and right of the row's contents, about where the menu's text begins.
const INSET: f64 = 20.0;
/// Room between the title, the slider and the value.
const GAP: f64 = 8.0;
/// The knob's diameter and the track's thickness.
const KNOB: f64 = 16.0;
const TRACK: f64 = 4.0;

struct Ivars {
    range: (u32, u32),
    step: u32,
    value: Cell<u32>,
    show: fn(u32) -> String,
    value_label: Retained<NSTextField>,
    on_change: Box<dyn Fn(u32)>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and SliderView does not implement Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct SliderView;

    impl SliderView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.follow(event);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.follow(event);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.follow(event);
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }
    }
);

impl SliderView {
    /// Where the knob's centre goes, from the left end of its travel to the right.
    fn travel(&self) -> (f64, f64) {
        let b = self.bounds();
        (b.origin.x + KNOB / 2.0, b.origin.x + b.size.width - KNOB / 2.0)
    }

    /// Moves the knob under the mouse and reports the new value.
    fn follow(&self, event: &NSEvent) {
        let x = self.convertPoint_fromView(event.locationInWindow(), None).x;
        let (lo, hi) = self.travel();
        let ivars = self.ivars();
        let (min, max) = ivars.range;
        let along = ((x - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0);
        let value = snap(min as f64 + along * (max - min) as f64, ivars.range, ivars.step);
        if self.show_value(value) {
            (ivars.on_change)(value);
        }
    }

    /// Shows `value`; false if it already did.
    fn show_value(&self, value: u32) -> bool {
        let ivars = self.ivars();
        if ivars.value.replace(value) == value {
            return false;
        }
        ivars.value_label.setStringValue(&NSString::from_str(&(ivars.show)(value)));
        self.setNeedsDisplay(true);
        true
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let (min, max) = ivars.range;
        let along = (ivars.value.get().saturating_sub(min)) as f64 / (max - min).max(1) as f64;
        let (lo, hi) = self.travel();
        let b = self.bounds();
        let middle = (b.origin.y + b.size.height / 2.0).floor();
        let knob_x = lo + along * (hi - lo);
        let track = NSRect::new(NSPoint::new(lo - TRACK / 2.0, middle - TRACK / 2.0), NSSize::new(hi - lo + TRACK, TRACK));
        let rounded = |r: NSRect| NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, TRACK / 2.0, TRACK / 2.0);
        NSColor::tertiaryLabelColor().setFill();
        rounded(track).fill();
        // Drawn in the accent colour always: a menu's window is never the key window,
        // in which AppKit's own controls look disabled.
        NSColor::controlAccentColor().setFill();
        rounded(NSRect::new(track.origin, NSSize::new(knob_x - track.origin.x, TRACK))).fill();
        let knob = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
            NSPoint::new(knob_x - KNOB / 2.0 + 0.5, middle - KNOB / 2.0 + 0.5),
            NSSize::new(KNOB - 1.0, KNOB - 1.0),
        ));
        NSColor::whiteColor().setFill();
        knob.fill();
        NSColor::separatorColor().setStroke();
        knob.setLineWidth(1.0);
        knob.stroke();
    }
}

/// A slider put into a menu that muda made. It stays there for as long as this lives.
pub struct MenuSlider {
    row: Retained<NSView>,
    title: Retained<NSTextField>,
    slider: Retained<SliderView>,
    _item: Retained<NSMenuItem>,
}

impl MenuSlider {
    /// Puts a row into `menu`, an NSMenu as muda's `ns_menu` gives it, right
    /// after the item titled `after` (at the end if there is none): `title`,
    /// then a slider from `range.0` to `range.1` in steps of `step`, starting at
    /// `value`, then the value as `show` writes it. `on_change` hears each new
    /// value while the slider is dragged.
    #[allow(clippy::too_many_arguments)]
    pub fn insert(
        menu: *mut c_void,
        after: &str,
        title: &str,
        value: u32,
        range: (u32, u32),
        step: u32,
        show: fn(u32) -> String,
        on_change: impl Fn(u32) + 'static,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: muda's NSMenu lives as long as the muda menu it belongs to, which the caller keeps.
        let menu: &NSMenu = unsafe { menu.cast::<NSMenu>().as_ref() }?;
        let font = NSFont::menuFontOfSize(0.0);
        let title_label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
        title_label.setFont(Some(&font));
        let value = value.clamp(range.0, range.1);
        let value_label = NSTextField::labelWithString(&NSString::from_str(&show(value)), mtm);
        value_label.setFont(Some(&font));
        value_label.setAlignment(NSTextAlignment::Right);
        value_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let ivars = Ivars { range, step: step.max(1), value: Cell::new(value), show, value_label: value_label.clone(), on_change: Box::new(on_change) };
        let slider = SliderView::alloc(mtm).set_ivars(ivars);
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(100.0, HEIGHT));
        let slider: Retained<SliderView> = unsafe { msg_send![super(slider), initWithFrame: frame] };
        let row = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, HEIGHT)));
        row.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        row.addSubview(&title_label);
        row.addSubview(&slider);
        row.addSubview(&value_label);
        let item = NSMenuItem::new(mtm);
        item.setView(Some(&row));
        let at = menu.indexOfItemWithTitle(&NSString::from_str(after));
        menu.insertItem_atIndex(&item, if at >= 0 { at + 1 } else { menu.numberOfItems() });
        let this = Self { row, title: title_label, slider, _item: item };
        this.lay_out();
        Some(this)
    }

    /// Places the title on the left, the value on the right and the slider
    /// between them, stretching with the row.
    fn lay_out(&self) {
        let ivars = self.slider.ivars();
        let (title, value) = (&self.title, &ivars.value_label);
        title.sizeToFit();
        // As wide as the widest value, so the slider does not move as the value changes.
        let shown = value.stringValue();
        value.setStringValue(&NSString::from_str(&(ivars.show)(ivars.range.1)));
        value.sizeToFit();
        let value_w = value.frame().size.width.ceil();
        value.setStringValue(&shown);
        let width = self.row.frame().size.width;
        let centred = |h: f64| ((HEIGHT - h) / 2.0).floor();
        let t = title.frame().size;
        title.setFrame(NSRect::new(NSPoint::new(INSET, centred(t.height)), NSSize::new(t.width.ceil(), t.height)));
        let v_h = value.frame().size.height;
        value.setFrame(NSRect::new(NSPoint::new(width - INSET - value_w, centred(v_h)), NSSize::new(value_w, v_h)));
        value.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        let x = INSET + t.width.ceil() + GAP;
        let s_w = (width - INSET - value_w - GAP - x).max(40.0);
        self.slider.setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(s_w, HEIGHT)));
        self.slider.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    }

    /// The row's title, in another language.
    pub fn set_title(&self, title: &str) {
        self.title.setStringValue(&NSString::from_str(title));
        self.lay_out();
    }

    /// Moves the knob to `value`, set elsewhere, unless a mouse button is down:
    /// a knob being dragged is not pulled back.
    pub fn set(&self, value: u32) {
        if NSEvent::pressedMouseButtons() == 0 {
            let (min, max) = self.slider.ivars().range;
            self.slider.show_value(value.clamp(min, max));
        }
    }
}

/// The step nearest to `value`, within `range`.
fn snap(value: f64, (min, max): (u32, u32), step: u32) -> u32 {
    let stepped = (value / step as f64).round() * step as f64;
    (stepped.max(0.0) as u32).clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::snap;

    #[test]
    fn values_snap_to_steps_within_the_range() {
        assert_eq!(snap(62.4, (10, 100), 5), 60);
        assert_eq!(snap(62.6, (10, 100), 5), 65);
        assert_eq!(snap(3.0, (10, 100), 5), 10);
        assert_eq!(snap(100.0, (10, 100), 5), 100);
    }
}
