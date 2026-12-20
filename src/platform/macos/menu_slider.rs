//! A slider in a menu, such as the panel's brightness in the menu bar icon's
//! menu. AppKit draws it in place of a menu item and it answers while the menu
//! stays open, so the panel follows the knob as it is dragged.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSMenu, NSMenuItem, NSSlider, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;
use std::ffi::c_void;

/// The row's size in points; the menu is at least this wide and stretches it.
const WIDTH: f64 = 240.0;
const HEIGHT: f64 = 26.0;
/// Room left and right of the slider, about where the menu's text begins.
const INSET: f64 = 20.0;

struct Ivars {
    range: (u32, u32),
    step: u32,
    /// The value last reported, so a drag within one step says nothing.
    last: Cell<u32>,
    on_change: Box<dyn Fn(u32)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and SliderTarget does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct SliderTarget;

    impl SliderTarget {
        #[unsafe(method(changed:))]
        fn changed(&self, sender: &NSSlider) {
            let ivars = self.ivars();
            let value = snap(sender.doubleValue(), ivars.range, ivars.step);
            if ivars.last.replace(value) != value {
                (ivars.on_change)(value);
            }
        }
    }
);

/// A slider put into a menu that muda made. It stays there for as long as this lives.
pub struct MenuSlider {
    slider: Retained<NSSlider>,
    /// The slider's action goes here; a control does not keep its target.
    target: Retained<SliderTarget>,
    _item: Retained<NSMenuItem>,
}

impl MenuSlider {
    /// Puts a slider into `menu`, an NSMenu as muda's `ns_menu` gives it, right
    /// after the item titled `after` (at the end if there is none). It goes from
    /// `range.0` to `range.1` in steps of `step`, starts at `value`, and calls
    /// `on_change` with each new value while it is dragged.
    pub fn insert(menu: *mut c_void, after: &str, value: u32, range: (u32, u32), step: u32, on_change: impl Fn(u32) + 'static) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: muda's NSMenu lives as long as the muda menu it belongs to, which the caller keeps.
        let menu: &NSMenu = unsafe { menu.cast::<NSMenu>().as_ref() }?;
        let ivars = Ivars { range, step: step.max(1), last: Cell::new(value), on_change: Box::new(on_change) };
        let target = SliderTarget::alloc(mtm).set_ivars(ivars);
        let target: Retained<SliderTarget> = unsafe { msg_send![super(target), init] };
        // SAFETY: the target answers `changed:`, and is kept alive with the slider.
        let slider = unsafe {
            NSSlider::sliderWithValue_minValue_maxValue_target_action(
                value as f64,
                range.0 as f64,
                range.1 as f64,
                Some(&target),
                Some(sel!(changed:)),
                mtm,
            )
        };
        slider.setContinuous(true);
        let h = slider.frame().size.height.min(HEIGHT);
        slider.setFrame(NSRect::new(NSPoint::new(INSET, ((HEIGHT - h) / 2.0).floor()), NSSize::new(WIDTH - 2.0 * INSET, h)));
        slider.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        let row = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, HEIGHT)));
        row.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        row.addSubview(&slider);
        let item = NSMenuItem::new(mtm);
        item.setView(Some(&row));
        let at = menu.indexOfItemWithTitle(&NSString::from_str(after));
        menu.insertItem_atIndex(&item, if at >= 0 { at + 1 } else { menu.numberOfItems() });
        Some(Self { slider, target, _item: item })
    }

    /// Moves the knob to `value`, unless it is already within that step, so a
    /// knob being dragged is not pulled back.
    pub fn set(&self, value: u32) {
        let ivars = self.target.ivars();
        if snap(self.slider.doubleValue(), ivars.range, ivars.step) != value {
            self.slider.setDoubleValue(value as f64);
        }
        ivars.last.set(value);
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
