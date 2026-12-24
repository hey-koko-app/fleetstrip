//! The settings window on macOS: a tab per subject in its toolbar, each a form
//! of AppKit's own controls. It is made when first opened, follows the
//! settings while it is open, and is made again in another language, or when
//! a desktop is added or removed.

use crate::config::{Appearance, BRIGHTNESS_MIN, Language, Orientation, ReplySettings, RotationSettings, WindowKind, WindowSettings};
use crate::engine::{self, Status};
use crate::i18n::{Lang, Strings};
use crate::platform::{self, LoginItem};
use crate::settings_window::{BRIGHTNESS_STEP, CHINESE_FONTS, Change, LATIN_FONTS, Script, snap};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDidResignActiveNotification, NSBackingStoreType, NSButton, NSColor, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSEventType, NSFont, NSGridCell, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSImage,
    NSBorderType, NSLayoutAttribute, NSLayoutConstraint, NSLayoutConstraintOrientation, NSLineBreakMode, NSMenuItem, NSPopUpButton,
    NSResponder, NSScrollView, NSSlider, NSStackView, NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSTextAlignment,
    NSText, NSTextField, NSTextFieldDelegate, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
    NSWindowToolbarStyle,
};
use objc2_foundation::{
    NSArray, NSEdgeInsets, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use std::cell::RefCell;
use std::rc::Rc;

/// Widths in points of the labels, of the controls beside them, and of a pop-up button or slider among these.
const LABELS: f64 = 190.0;
const CONTROLS: f64 = 290.0;
const CONTROL: f64 = 220.0;
/// In the list of desktops: the height of a row, the rows shown before it
/// scrolls, the room around the rows and between what is in a row, and the
/// width of the arrows that move a desktop.
const LIST_ROW: f64 = 26.0;
const LIST_ROWS: usize = 6;
const LIST_INSET: f64 = 4.0;
const LIST_GAP: f64 = 6.0;
const ARROW: f64 = 22.0;
/// Room around a form, between a label and its control, between rows, and above a new group of rows.
const MARGIN: f64 = 24.0;
const GAP: f64 = 8.0;
const ROWS: f64 = 10.0;
const GROUPS: f64 = 14.0;

type OnChange = Rc<dyn Fn(Change)>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Action does not implement Drop.
    /// What a control does when it is used. Controls do not keep theirs: the form does.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    struct Action;

    impl Action {
        #[unsafe(method(act:))]
        fn act(&self, _sender: Option<&AnyObject>) {
            (self.ivars())();
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Keys does not implement Drop.
    /// What a text field does with keys of its own, such as Escape: told the
    /// command a key stands for, it says whether it saw to it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn(Sel) -> bool>]
    struct Keys;

    unsafe impl NSObjectProtocol for Keys {}

    unsafe impl NSControlTextEditingDelegate for Keys {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _control: &NSControl, _editor: &AnyObject, command: Sel) -> bool {
            (self.ivars())(command)
        }
    }

    unsafe impl NSTextFieldDelegate for Keys {}
);

define_class!(
    // SAFETY: the superclass is initialized with its designated initializer; Window does not implement Drop.
    /// The window. A menu bar app has no main menu to give it ⌘W, so it answers
    /// that itself. A click outside a name being typed ends the typing. It
    /// also tells when it comes to the front, and when it is closed or another
    /// app takes over.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn(bool)>]
    struct Window;

    impl Window {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::LeftMouseDown {
                self.click_away(event);
            }
            // SAFETY: the superclass's own method, with the event it was given.
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let held = NSEventModifierFlags::Command | NSEventModifierFlags::Shift | NSEventModifierFlags::Option | NSEventModifierFlags::Control;
            let close = event.modifierFlags().intersection(held) == NSEventModifierFlags::Command
                && event.charactersIgnoringModifiers().is_some_and(|c| c.to_string().eq_ignore_ascii_case("w"));
            if close {
                self.performClose(None);
            }
            // SAFETY: the superclass's own method, with the event it was given.
            close || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        /// Comes to the front, also back from System Settings, where the login item may have changed.
        #[unsafe(method(becomeKeyWindow))]
        fn become_key_window(&self) {
            // SAFETY: the superclass's own method.
            let _: () = unsafe { msg_send![super(self), becomeKeyWindow] };
            (self.ivars())(true);
        }

        /// Another window of the app, such as a dialog, may take over without the app going
        /// to the back; `appResignedActive` hears of that, if the app was in front at all.
        #[unsafe(method(resignKeyWindow))]
        fn resign_key_window(&self) {
            // SAFETY: the superclass's own method.
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            if !NSApplication::sharedApplication(self.mtm()).isActive() {
                (self.ivars())(false);
            }
        }

        #[unsafe(method(close))]
        fn close(&self) {
            // A name being typed is taken, as when its field is left.
            self.makeFirstResponder(None);
            // SAFETY: the superclass's own method.
            let _: () = unsafe { msg_send![super(self), close] };
            (self.ivars())(false);
        }

        #[unsafe(method(appResignedActive:))]
        fn app_resigned_active(&self, _notification: &NSNotification) {
            (self.ivars())(false);
        }
    }
);

impl Window {
    /// Ends the typing in a text field, which takes what was typed, unless the
    /// click is in the text being typed.
    fn click_away(&self, event: &NSEvent) {
        let Some(editor) = self.firstResponder().and_then(|r| r.downcast::<NSText>().ok()) else { return };
        let hit = self.contentView().and_then(|v| v.hitTest(event.locationInWindow()));
        if !hit.is_some_and(|hit| hit.isDescendantOf(&editor)) {
            self.makeFirstResponder(None);
        }
    }
}

/// A pop-up button and the value of each of its items, which carry their
/// places in `values` as tags.
struct Choice<T> {
    button: Retained<NSPopUpButton>,
    values: Rc<RefCell<Vec<T>>>,
}

/// An item of a pop-up button: its value, its title and whether it can be chosen; None for a line between items.
type Item<T> = Option<(T, String, bool)>;

impl<T: PartialEq> Choice<T> {
    fn fill(&self, items: Vec<Item<T>>) {
        self.button.removeAllItems();
        let Some(menu) = self.button.menu() else { return };
        let mtm = self.button.mtm();
        let mut values = self.values.borrow_mut();
        values.clear();
        for item in items {
            let Some((value, title, enabled)) = item else {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            };
            let item = NSMenuItem::new(mtm);
            item.setTitle(&NSString::from_str(&title));
            item.setTag(values.len() as isize);
            item.setEnabled(enabled);
            menu.addItem(&item);
            values.push(value);
        }
    }

    /// Shows `value` as chosen; false if there is no item for it.
    fn select(&self, value: &T) -> bool {
        let at = self.values.borrow().iter().position(|v| v == value);
        at.is_some_and(|i| self.button.selectItemWithTag(i as isize))
    }
}

/// A form being made: rows of a label on the left and a control on the right.
struct Form {
    grid: Retained<NSGridView>,
    mtm: MainThreadMarker,
}

impl Form {
    fn new(mtm: MainThreadMarker) -> Self {
        let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
        grid.setTranslatesAutoresizingMaskIntoConstraints(false);
        grid.setRowSpacing(ROWS);
        grid.setColumnSpacing(GAP);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        Self { grid, mtm }
    }

    fn row(&self, label: &str, control: &NSView) {
        let label = NSTextField::labelWithString(&NSString::from_str(label), self.mtm);
        self.grid.addRowWithViews(&NSArray::from_slice(&[&*label as &NSView, control]));
    }

    /// A control under the one before, without a label.
    fn under(&self, control: &NSView) {
        let empty = NSGridCell::emptyContentView(self.mtm);
        self.grid.addRowWithViews(&NSArray::from_slice(&[&*empty, control]));
    }

    /// A row whose control is taller than a line, such as a list: its label
    /// sits by the control's first line, `first_line` points from its top.
    fn tall_row(&self, label: &str, control: &NSView, first_line: f64) {
        let label = NSTextField::labelWithString(&NSString::from_str(label), self.mtm);
        self.grid.addRowWithViews(&NSArray::from_slice(&[&*label as &NSView, control]));
        let row = self.grid.rowAtIndex(self.grid.numberOfRows() - 1);
        row.setRowAlignment(NSGridRowAlignment::None);
        row.setYPlacement(NSGridCellPlacement::Top);
        if let Some(cell) = self.grid.cellForView(&label) {
            cell.setYPlacement(NSGridCellPlacement::None);
        }
        label.centerYAnchor().constraintEqualToAnchor_constant(&control.topAnchor(), first_line).setActive(true);
    }

    /// Small grey text under a control.
    fn note(&self, text: &str) {
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(text), self.mtm);
        note.setFont(Some(&NSFont::systemFontOfSize(NSFont::smallSystemFontSize())));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setSelectable(false);
        note.setPreferredMaxLayoutWidth(CONTROLS);
        self.under(&note);
    }

    /// Sets the last row a little apart from the rows above it.
    fn new_group(&self) {
        self.grid.rowAtIndex(self.grid.numberOfRows() - 1).setTopPadding(GROUPS);
    }

    /// The form as a tab of the window.
    fn tab(self, title: &str, symbol: &str) -> Retained<NSTabViewItem> {
        let (labels, controls) = (self.grid.columnAtIndex(0), self.grid.columnAtIndex(1));
        labels.setXPlacement(NSGridCellPlacement::Trailing);
        labels.setWidth(LABELS);
        controls.setXPlacement(NSGridCellPlacement::Leading);
        controls.setWidth(CONTROLS);
        let view = NSView::initWithFrame(NSView::alloc(self.mtm), NSRect::ZERO);
        view.addSubview(&self.grid);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            self.grid.topAnchor().constraintEqualToAnchor_constant(&view.topAnchor(), MARGIN),
            view.bottomAnchor().constraintEqualToAnchor_constant(&self.grid.bottomAnchor(), MARGIN),
            self.grid.leadingAnchor().constraintEqualToAnchor_constant(&view.leadingAnchor(), MARGIN),
            view.trailingAnchor().constraintEqualToAnchor_constant(&self.grid.trailingAnchor(), MARGIN),
        ]));
        let title = NSString::from_str(title);
        let controller = NSViewController::new(self.mtm);
        controller.setView(&view);
        controller.setTitle(Some(&title));
        // The window takes this size when the tab is chosen.
        controller.setPreferredContentSize(view.fittingSize());
        let item = NSTabViewItem::tabViewItemWithViewController(&controller);
        item.setLabel(&title);
        item.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), Some(&title)).as_deref());
        item
    }
}

/// Makes the controls, and keeps what they do.
struct Maker {
    mtm: MainThreadMarker,
    on_change: OnChange,
    /// The actions of the controls, and what text fields do with keys.
    actions: Vec<Retained<NSObject>>,
}

impl Maker {
    /// Has `control` do `act` when it is used.
    fn on(&mut self, control: &NSControl, act: impl Fn() + 'static) {
        let action = Action::alloc(self.mtm).set_ivars(Box::new(act));
        // SAFETY: NSObject's init; the action outlives the control, both kept by `Contents`.
        let action: Retained<Action> = unsafe { msg_send![super(action), init] };
        unsafe {
            control.setTarget(Some(&action));
            control.setAction(Some(sel!(act:)));
        }
        self.actions.push(Retained::into_super(action));
    }

    fn choice<T: Clone + PartialEq + 'static>(&mut self, items: Vec<Item<T>>, change: impl Fn(T) -> Change + 'static) -> Choice<T> {
        let button = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(self.mtm), NSRect::ZERO, false);
        button.setAutoenablesItems(false);
        button.widthAnchor().constraintEqualToConstant(CONTROL).setActive(true);
        let choice = Choice { button, values: Rc::default() };
        choice.fill(items);
        let (button, values, on_change) = (choice.button.clone(), choice.values.clone(), self.on_change.clone());
        self.on(&choice.button, move || {
            let chosen = values.borrow().get(button.selectedTag() as usize).cloned();
            if let Some(value) = chosen {
                on_change(change(value));
            }
        });
        choice
    }

    fn checkbox(&mut self, title: &str) -> Retained<NSButton> {
        // SAFETY: neither target nor action; `on` sets them.
        let button = unsafe { NSButton::checkboxWithTitle_target_action(&NSString::from_str(title), None, None, self.mtm) };
        // A title too long, as a desktop's name may be, is cut rather than widening the window.
        button.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        button.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
        button
    }

    /// A checkbox which says whether it is on.
    fn toggle(&mut self, title: &str, change: impl Fn(bool) -> Change + 'static) -> Retained<NSButton> {
        let button = self.checkbox(title);
        let (b, on_change) = (button.clone(), self.on_change.clone());
        self.on(&button, move || on_change(change(is_on(&b))));
        button
    }

    /// The two checkboxes for what happens when a session replies.
    fn replies(&mut self, notify: &str, sound: &str, change: fn(ReplySettings) -> Change) -> Replies {
        let r = Replies { notify: self.checkbox(notify), sound: self.checkbox(sound) };
        for button in [&r.notify, &r.sound] {
            let (n, s, on_change) = (r.notify.clone(), r.sound.clone(), self.on_change.clone());
            self.on(button, move || on_change(change(ReplySettings { notify: is_on(&n), sound: is_on(&s) })));
        }
        r
    }

    fn button(&mut self, title: &str, change: Change) -> Retained<NSButton> {
        // SAFETY: neither target nor action; `on` sets them.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(title), None, None, self.mtm) };
        let on_change = self.on_change.clone();
        self.on(&button, move || on_change(change.clone()));
        button
    }

    /// A field with the name of the desktop at `index`, to type another over
    /// it. That is taken on Return, or when the field is left; none, or the
    /// same, puts back the name it had, as Escape does.
    fn name(&mut self, index: usize, name: &str) -> NameField {
        let field = NSTextField::textFieldWithString(&NSString::from_str(name), self.mtm);
        // Like a line of a list, until it is clicked.
        field.setBezeled(false);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
        field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
        if let Some(cell) = field.cell() {
            cell.setSendsActionOnEndEditing(true);
        }
        let n = NameField { field, name: Rc::new(RefCell::new(name.to_string())), settled: Rc::new(RefCell::new(name.to_string())) };
        let (f, old, settled, on_change) = (n.field.clone(), n.name.clone(), n.settled.clone(), self.on_change.clone());
        self.on(&n.field, move || {
            let typed = f.stringValue().to_string();
            let new = typed.trim();
            if new.is_empty() || new == old.borrow().as_str() {
                f.setStringValue(&NSString::from_str(&old.borrow()));
                *settled.borrow_mut() = old.borrow().clone();
                return;
            }
            *settled.borrow_mut() = typed.clone();
            on_change(Change::RenameDesktop(index, new.to_string()));
        });
        let (f, old, settled) = (n.field.clone(), n.name.clone(), n.settled.clone());
        let keys = Keys::alloc(self.mtm).set_ivars(Box::new(move |command| {
            let Some(window) = f.window() else { return false };
            if command == sel!(cancelOperation:) {
                f.abortEditing();
                let name = old.borrow().clone();
                f.setStringValue(&NSString::from_str(&name));
                *settled.borrow_mut() = name;
            } else if command != sel!(insertNewline:) {
                return false;
            }
            // The field is left: what is in it is taken, which after Escape is the name it had.
            window.makeFirstResponder(None);
            true
        }));
        // SAFETY: NSObject's init.
        let keys: Retained<Keys> = unsafe { msg_send![super(keys), init] };
        // SAFETY: the field does not keep its delegate; `Contents` keeps it as long as the field.
        unsafe { n.field.setDelegate(Some(ProtocolObject::from_ref(&*keys))) };
        self.actions.push(Retained::into_super(keys));
        n
    }

    /// An arrow that moves the desktop at `index` one place up (`by` < 0) or
    /// down. A name being typed is taken first, for the desktop it was typed for.
    fn arrow(&mut self, index: usize, by: i32, tip: &str, enabled: bool, rows: &Rows) -> Retained<NSButton> {
        let button = if by < 0 { self.symbol("chevron.up", "↑", tip) } else { self.symbol("chevron.down", "↓", tip) };
        button.setEnabled(enabled);
        let (b, on_change, rows) = (button.clone(), self.on_change.clone(), rows.clone());
        self.on(&button, move || {
            if let Some(window) = b.window() {
                window.makeFirstResponder(None);
            }
            on_change(Change::MoveDesktop(index, by));
            // The desktop stays in sight in a list that scrolls.
            let to = (index as i64 + by.signum() as i64).max(0) as usize;
            if let Some(row) = rows.borrow().get(to) {
                row.scrollRectToVisible(row.bounds());
            }
        });
        button
    }

    /// A bin that deletes the desktop at `index`, once the user says so. A name being typed is taken first.
    fn bin(&mut self, index: usize, t: &Strings) -> Retained<NSButton> {
        let button = self.symbol("trash", "×", t.delete);
        let (b, on_change) = (button.clone(), self.on_change.clone());
        self.on(&button, move || {
            if let Some(window) = b.window() {
                window.makeFirstResponder(None);
            }
            on_change(Change::DeleteDesktop(index));
        });
        button
    }

    /// A small button in a list's row, showing a symbol, or `text` where there is none.
    fn symbol(&self, symbol: &str, text: &str, tip: &str) -> Retained<NSButton> {
        let tip = NSString::from_str(tip);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), Some(&tip));
        // SAFETY: neither target nor action; `on` sets them.
        let button = unsafe {
            match image {
                Some(image) => NSButton::buttonWithImage_target_action(&image, None, None, self.mtm),
                None => NSButton::buttonWithTitle_target_action(&NSString::from_str(text), None, None, self.mtm),
            }
        };
        button.setToolTip(Some(&tip));
        button.setBordered(false);
        button.widthAnchor().constraintEqualToConstant(ARROW).setActive(true);
        button
    }

    /// The brightness slider with its value beside it, told all along while it is dragged.
    fn brightness(&mut self) -> Brightness {
        let slider = NSSlider::new(self.mtm);
        slider.setMinValue(BRIGHTNESS_MIN as f64);
        slider.setMaxValue(100.0);
        slider.setContinuous(true);
        slider.widthAnchor().constraintEqualToConstant(CONTROL).setActive(true);
        let value = NSTextField::labelWithString(&NSString::from_str("100%"), self.mtm);
        value.setTextColor(Some(&NSColor::secondaryLabelColor()));
        value.setAlignment(NSTextAlignment::Right);
        // As wide as the widest value, so that nothing moves as it changes.
        value.widthAnchor().constraintEqualToConstant(value.fittingSize().width.ceil()).setActive(true);
        let row = NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*slider as &NSView, &value]), self.mtm);
        row.setSpacing(GAP);
        let b = Brightness { slider, value, row };
        let (slider, value, on_change) = (b.slider.clone(), b.value.clone(), self.on_change.clone());
        self.on(&b.slider, move || {
            let percent = snap(slider.doubleValue(), (BRIGHTNESS_MIN, 100), BRIGHTNESS_STEP);
            slider.setDoubleValue(percent as f64);
            value.setStringValue(&percent_text(percent));
            on_change(Change::Brightness(percent));
        });
        b
    }
}

struct Replies {
    notify: Retained<NSButton>,
    sound: Retained<NSButton>,
}

impl Replies {
    fn show(&self, s: ReplySettings) {
        check(&self.notify, s.notify);
        check(&self.sound, s.sound);
    }
}

/// A desktop's name, which can be typed over.
struct NameField {
    field: Retained<NSTextField>,
    /// The desktop's name as last told.
    name: Rc<RefCell<String>>,
    /// What the field held when a name was last taken from it or put in it:
    /// while it holds something else, the user is typing.
    settled: Rc<RefCell<String>>,
}

impl NameField {
    /// Shows the desktop's name, unless another is being typed: it may be a
    /// little other than the one typed, such as with a number after it. The
    /// name of one of FleetStrip's own cannot be typed over.
    fn show(&self, name: &str, own: bool, t: &Strings) {
        if self.field.isEditable() == own {
            self.field.setEditable(!own);
            self.field.setToolTip(own.then(|| NSString::from_str(t.builtin_desktop)).as_deref());
        }
        let text = self.field.stringValue().to_string();
        let typing = self.field.currentEditor().is_some() && text != *self.settled.borrow();
        if text != name && !typing {
            self.field.setStringValue(&NSString::from_str(name));
            *self.settled.borrow_mut() = name.to_string();
        }
        *self.name.borrow_mut() = name.to_string();
    }
}

struct Brightness {
    slider: Retained<NSSlider>,
    value: Retained<NSTextField>,
    row: Retained<NSStackView>,
}

impl Brightness {
    /// Shows a value set elsewhere, unless a mouse button is down: a knob being dragged is not pulled back.
    fn show(&self, percent: u32) {
        if NSEvent::pressedMouseButtons() == 0 {
            self.slider.setDoubleValue(percent as f64);
            self.value.setStringValue(&percent_text(percent));
        }
    }
}

/// All there is to say about the panel, a line each: the menu may cut it short.
fn panel_text(s: &Status) -> Retained<NSString> {
    NSString::from_str(&engine::panel_info(s.lang.strings(), &s.panel, s.panel_identity.as_ref()).join("\n"))
}

/// Whether the bin of the desktop at `index` can delete it: not one of FleetStrip's own, nor the last one.
fn show_bin(bin: &NSButton, t: &Strings, s: &Status, index: usize) {
    let deletable = s.desktops.len() > 1 && s.builtin.get(index) == Some(&false);
    if bin.isEnabled() != deletable {
        bin.setEnabled(deletable);
        bin.setToolTip(Some(&NSString::from_str(if deletable { t.delete } else { t.builtin_desktop })));
    }
}

fn percent_text(percent: u32) -> Retained<NSString> {
    NSString::from_str(&format!("{percent}%"))
}

fn is_on(button: &NSButton) -> bool {
    button.state() == NSControlStateValueOn
}

fn check(button: &NSButton, on: bool) {
    button.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
}

/// The items for a script's fonts: those offered, greyed out where this Mac
/// lacks them, one more for `chosen` if it is another, and one to ask for others.
fn font_items(t: &Strings, script: Script, chosen: &str) -> Vec<Item<Option<String>>> {
    let offered: Vec<(&str, &str)> = match script {
        Script::Chinese => CHINESE_FONTS.map(|(family, chinese)| (family, (t.named)(family, chinese))).to_vec(),
        Script::Latin => LATIN_FONTS.map(|family| (family, family)).to_vec(),
    };
    let mut items: Vec<_> = offered
        .iter()
        .map(|&(family, title)| Some((Some(family.to_string()), title.to_string(), platform::font_family(family).is_some())))
        .collect();
    if !offered.iter().any(|(family, _)| *family == chosen) {
        items.push(Some((Some(chosen.to_string()), chosen.to_string(), true)));
    }
    items.push(None);
    items.push(Some((None, t.font_other.to_string(), true)));
    items
}

/// A font as the items have it: one offered may be written in any case in the settings file.
fn font_as_offered(chosen: &str) -> String {
    let mut offered = CHINESE_FONTS.iter().map(|(family, _)| *family).chain(LATIN_FONTS);
    offered.find(|family| family.eq_ignore_ascii_case(chosen)).unwrap_or(chosen).to_string()
}

/// The items for the panels plugged in, or one that says there is none.
fn panel_items(t: &Strings, panels: &[(String, String)]) -> Vec<Item<String>> {
    if panels.is_empty() {
        return vec![Some((String::new(), t.panel_none.to_string(), false))];
    }
    panels.iter().map(|(id, name)| Some((id.clone(), name.clone(), true))).collect()
}

/// The items for how often desktops take turns: the choices, and `now` if the settings file has another.
fn rotation_items(t: &Strings, now: u32) -> Vec<Item<u32>> {
    let mut minutes = RotationSettings::CHOICES.to_vec();
    if !minutes.contains(&now) {
        minutes.push(now);
        minutes.sort_unstable();
    }
    minutes.into_iter().map(|m| Some((m, (t.rotation_every)(m), true))).collect()
}

/// The rows of a list, a desktop's each, for its arrows to keep the desktop they move in sight.
type Rows = Rc<RefCell<Vec<Retained<NSStackView>>>>;

/// A list of rows with a border, which scrolls once it holds more than `LIST_ROWS`.
fn list(mtm: MainThreadMarker, rows: &[Retained<NSStackView>]) -> Retained<NSScrollView> {
    let views: Vec<&NSView> = rows.iter().map(|r| &**r as &NSView).collect();
    let column = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(0.0);
    // Where it scrolls, room on the right for the scroller, which would otherwise come over the arrows.
    let right = if rows.len() > LIST_ROWS { 3.0 * LIST_INSET } else { LIST_INSET };
    column.setEdgeInsets(NSEdgeInsets { top: LIST_INSET, left: 2.0 * LIST_INSET, bottom: LIST_INSET, right });
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    for row in rows {
        row.heightAnchor().constraintEqualToConstant(LIST_ROW).setActive(true);
        column.trailingAnchor().constraintEqualToAnchor_constant(&row.trailingAnchor(), right).setActive(true);
    }
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBackgroundColor(&NSColor::controlBackgroundColor());
    scroll.setDocumentView(Some(&column));
    let clip = scroll.contentView();
    let shown = if rows.len() > LIST_ROWS { LIST_ROWS as f64 + 0.5 } else { rows.len().max(1) as f64 };
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        column.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        column.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        column.trailingAnchor().constraintEqualToAnchor(&clip.trailingAnchor()),
        scroll.widthAnchor().constraintEqualToConstant(CONTROLS),
        // Room for the rows shown and the border; half a row more says there are more.
        scroll.heightAnchor().constraintEqualToConstant(shown * LIST_ROW + 2.0 * LIST_INSET + 2.0),
    ]));
    scroll
}

/// The tabs and their controls, in one language and for one list of desktops.
struct Contents {
    lang: Lang,
    /// How many desktops it lists.
    desktops: usize,
    tabs: Retained<NSTabViewController>,
    /// What the panel says about itself, a line each, on the first tab, whose form this is.
    panel: Retained<NSTextField>,
    general: Retained<NSGridView>,
    language: Choice<Language>,
    appearance: Choice<Appearance>,
    chinese: Choice<Option<String>>,
    latin: Choice<Option<String>>,
    login: Retained<NSButton>,
    panels: Choice<String>,
    /// The panels `panels` offers, by ID and name.
    panels_made: RefCell<Vec<(String, String)>>,
    brightness: Brightness,
    orientation: Choice<Orientation>,
    rotate: Retained<NSButton>,
    window: Choice<WindowKind>,
    window_size: Choice<u32>,
    window_opacity: Choice<u32>,
    names: Vec<NameField>,
    rotation: Choice<u32>,
    rotating: Vec<Retained<NSButton>>,
    bins: Vec<Retained<NSButton>>,
    claude: Replies,
    codex: Replies,
    _actions: Vec<Retained<NSObject>>,
}

impl Contents {
    fn new(mtm: MainThreadMarker, s: &Status, on_change: OnChange) -> Self {
        let t = s.lang.strings();
        let mut make = Maker { mtm, on_change, actions: Vec::new() };
        let item = |title: &str| title.to_string();

        let general = Form::new(mtm);
        // Can be selected, to copy the serial number.
        let about_panel = NSTextField::wrappingLabelWithString(&panel_text(s), mtm);
        about_panel.setPreferredMaxLayoutWidth(CONTROLS);
        general.row(&(t.field)(t.settings_panel), &about_panel);
        let mut languages = vec![Some((Language::Auto, item(t.match_system), true)), None];
        languages.extend(Lang::ALL.map(|l| Some((Language::of(l), item(l.native_name()), true))));
        let language = make.choice(languages, Change::Language);
        general.row(&(t.field)(t.language), &language.button);
        general.new_group();
        let appearances = [(Appearance::Auto, t.match_system), (Appearance::Light, t.light), (Appearance::Dark, t.dark)];
        let appearance = make.choice(appearances.map(|(a, title)| Some((a, item(title), true))).to_vec(), Change::Appearance);
        general.row(&(t.field)(t.appearance), &appearance.button);
        // The font for letters and digits first: every language's text has them.
        let latin = make.choice(font_items(t, Script::Latin, &font_as_offered(&s.font.latin)), |f| Change::Font(Script::Latin, f));
        general.row(&(t.field)(t.font_latin_title), &latin.button);
        general.new_group();
        let chinese = make.choice(font_items(t, Script::Chinese, &font_as_offered(&s.font.chinese)), |f| Change::Font(Script::Chinese, f));
        general.row(&(t.field)(t.font_chinese_title), &chinese.button);
        let login = make.toggle(t.start_at_login, Change::StartAtLogin);
        general.under(&login);
        general.new_group();
        general.under(&make.button(t.edit_settings, Change::OpenFile));
        general.new_group();
        general.note(t.edit_settings_note);

        let panel = Form::new(mtm);
        let panels = make.choice(panel_items(t, &s.panels), Change::Panel);
        panel.row(&(t.field)(t.panel_used), &panels.button);
        let brightness = make.brightness();
        panel.row(&(t.field)(t.brightness_title), &brightness.row);
        let orientations = [(Orientation::Horizontal, t.horizontal), (Orientation::Vertical, t.vertical)];
        let orientation = make.choice(orientations.map(|(o, title)| Some((o, item(title), true))).to_vec(), Change::Orientation);
        panel.row(&(t.field)(t.orientation), &orientation.button);
        let rotate = make.toggle(t.rotate, Change::Rotate);
        panel.under(&rotate);
        panel.under(&make.button(t.show_calibration, Change::Calibrate));
        panel.new_group();

        let floating = Form::new(mtm);
        let kinds = [(WindowKind::Off, t.window_off), (WindowKind::Strip, t.window_strip), (WindowKind::Square, t.window_square)];
        let window = make.choice(kinds.map(|(k, title)| Some((k, item(title), true))).to_vec(), Change::Window);
        floating.row(&(t.field)(t.window_show), &window.button);
        let window_size = make.choice(WindowSettings::SIZES.map(|n| Some((n, format!("{n}%"), true))).to_vec(), Change::WindowSize);
        floating.row(&(t.field)(t.size), &window_size.button);
        let opacities = WindowSettings::OPACITIES.map(|n| Some((n, format!("{n}%"), true)));
        let window_opacity = make.choice(opacities.to_vec(), Change::WindowOpacity);
        floating.row(&(t.field)(t.window_opacity), &window_opacity.button);

        let desktops = Form::new(mtm);
        let rotation = make.choice(rotation_items(t, s.rotation), Change::Rotation);
        desktops.row(&(t.field)(t.rotation), &rotation.button);
        // A row for each desktop: whether it takes turns, its name, and arrows to move it.
        let (mut rotating, mut names, mut bins, mut rows) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let all_rows = Rows::default();
        for (i, name) in s.desktops.iter().enumerate() {
            let turns = make.toggle("", move |on| Change::Rotating(i, on));
            turns.setToolTip(Some(&NSString::from_str(t.takes_turns)));
            let name = make.name(i, name);
            let up = make.arrow(i, -1, t.move_up, i > 0, &all_rows);
            let down = make.arrow(i, 1, t.move_down, i + 1 < s.desktops.len(), &all_rows);
            let bin = make.bin(i, t);
            show_bin(&bin, t, s, i);
            let row = NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*turns as &NSView, &name.field, &up, &down, &bin]), mtm);
            row.setSpacing(0.0);
            row.setCustomSpacing_afterView(LIST_GAP, &turns);
            row.setCustomSpacing_afterView(LIST_GAP, &name.field);
            rotating.push(turns);
            names.push(name);
            bins.push(bin);
            rows.push(row);
        }
        desktops.tall_row(&(t.field)(t.settings_desktops), &list(mtm, &rows), 1.0 + LIST_INSET + LIST_ROW / 2.0);
        *all_rows.borrow_mut() = rows;
        desktops.new_group();
        desktops.note(t.desktops_note);

        let replies = Form::new(mtm);
        let claude = make.replies(t.claude_notify, t.claude_sound, Change::Claude);
        replies.row(&(t.field)(t.claude_code), &claude.notify);
        replies.under(&claude.sound);
        let codex = make.replies(t.codex_notify, t.codex_sound, Change::Codex);
        replies.row(&(t.field)(t.codex), &codex.notify);
        replies.new_group();
        replies.under(&codex.sound);

        let general_form = general.grid.clone();
        let tabs = NSTabViewController::new(mtm);
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        for tab in [
            general.tab(t.settings_general, "gearshape"),
            panel.tab(t.settings_panel, "display"),
            floating.tab(t.floating_window, "macwindow"),
            desktops.tab(t.settings_desktops, "rectangle.stack"),
            replies.tab(t.settings_notifications, "bell"),
        ] {
            tabs.addTabViewItem(&tab);
        }
        Self {
            lang: s.lang,
            desktops: s.desktops.len(),
            tabs,
            panel: about_panel,
            general: general_form,
            language,
            appearance,
            chinese,
            latin,
            login,
            panels,
            panels_made: RefCell::new(s.panels.clone()),
            brightness,
            orientation,
            rotate,
            window,
            window_size,
            window_opacity,
            names,
            rotation,
            rotating,
            bins,
            claude,
            codex,
            _actions: make.actions,
        }
    }

    fn show(&self, s: &Status) {
        let t = self.lang.strings();
        let panel = panel_text(s);
        if self.panel.stringValue() != panel {
            self.panel.setStringValue(&panel);
            self.fit_first_tab();
        }
        self.language.select(&s.language);
        self.appearance.select(&s.appearance);
        for (script, choice, font) in [(Script::Chinese, &self.chinese, &s.font.chinese), (Script::Latin, &self.latin, &s.font.latin)] {
            let font = font_as_offered(font);
            if !choice.select(&Some(font.clone())) {
                choice.fill(font_items(t, script, &font));
                choice.select(&Some(font));
            }
        }
        if *self.panels_made.borrow() != s.panels {
            self.panels.fill(panel_items(t, &s.panels));
            self.panels_made.borrow_mut().clone_from(&s.panels);
        }
        self.panels.select(&s.panel_id.clone().filter(|_| !s.panels.is_empty()).unwrap_or_default());
        self.brightness.show(s.brightness);
        self.orientation.select(&s.orientation);
        check(&self.rotate, s.rotate_180);
        self.window.select(&s.window.show);
        self.window_size.select(&((s.window.fraction() * 100.0).round() as u32));
        self.window_opacity.select(&s.window.opacity());
        if !self.rotation.select(&s.rotation) {
            self.rotation.fill(rotation_items(t, s.rotation));
            self.rotation.select(&s.rotation);
        }
        for (i, (field, name)) in self.names.iter().zip(&s.desktops).enumerate() {
            field.show(name, s.builtin.get(i) == Some(&true), t);
        }
        for (i, desktop) in self.rotating.iter().enumerate() {
            check(desktop, s.rotating.get(i).copied().unwrap_or(true));
        }
        for (i, bin) in self.bins.iter().enumerate() {
            show_bin(bin, t, s, i);
        }
        self.claude.show(s.claude);
        self.codex.show(s.codex);
    }
}

impl Contents {
    /// Makes the first tab as tall as its form after a text in it changed, and
    /// the window with it while it shows that tab, its top edge staying where it is.
    fn fit_first_tab(&self) {
        let Some(tab) = self.tabs.tabViewItems().firstObject().and_then(|tab| tab.viewController(self.tabs.mtm())) else { return };
        let view = tab.view();
        // Of the form, not the view, which would say what it is now.
        let form = self.general.fittingSize();
        let (now, size) = (view.frame().size, NSSize::new(form.width + 2.0 * MARGIN, form.height + 2.0 * MARGIN));
        tab.setPreferredContentSize(size);
        match view.window() {
            Some(window) => {
                let mut frame = window.frame();
                let taller = size.height - now.height;
                frame.size.height += taller;
                frame.origin.y -= taller;
                window.setFrame_display(frame, true);
            }
            // Not shown now: the window takes this size when it is.
            None => view.setFrameSize(size),
        }
    }
}

/// Shows whether the app starts at login; greyed out where it cannot.
fn show_login(button: &NSButton) {
    let state = platform::login_item();
    button.setEnabled(state != LoginItem::Unavailable);
    check(button, state == LoginItem::On);
}

struct Open {
    window: Retained<Window>,
    contents: Contents,
}

pub struct SettingsWindow {
    on_change: OnChange,
    open: Option<Open>,
    /// The checkbox for starting at login, which the window brings up to date when it comes to the front.
    login: Rc<RefCell<Option<Retained<NSButton>>>>,
}

impl SettingsWindow {
    /// The window, not open yet. `on_change` hears what is changed in it.
    pub fn new(on_change: impl Fn(Change) + 'static) -> Self {
        Self { on_change: Rc::new(on_change), open: None, login: Rc::default() }
    }

    /// Opens the window, or brings it to the front.
    pub fn open(&mut self, s: &Status) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let first = self.open.is_none();
        if first {
            let contents = Contents::new(mtm, s, self.on_change.clone());
            let (login, on_change) = (self.login.clone(), self.on_change.clone());
            let window = Window::alloc(mtm).set_ivars(Box::new(move |front| {
                if let Some(button) = login.borrow().as_ref().filter(|_| front) {
                    show_login(button);
                }
                on_change(Change::Front(front));
            }));
            let rect = NSRect::new(NSPoint::ZERO, NSSize::new(LABELS + CONTROLS, 200.0));
            let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
            // SAFETY: NSWindow's designated initializer, on a freshly allocated window.
            let window: Retained<Window> = unsafe {
                msg_send![super(window), initWithContentRect: rect, styleMask: style, backing: NSBackingStoreType::Buffered, defer: true]
            };
            // SAFETY: the window is kept here, and only hidden when it is closed.
            unsafe { window.setReleasedWhenClosed(false) };
            window.setToolbarStyle(NSWindowToolbarStyle::Preference);
            // SAFETY: the method takes the notification; an observer that is gone is no longer told.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &window,
                    sel!(appResignedActive:),
                    Some(NSApplicationDidResignActiveNotification),
                    None,
                );
            }
            // Opened again on another Space, it comes there.
            window.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace);
            self.open = Some(Open { window, contents });
            self.put_contents(0);
        }
        self.follow(s);
        let Some(open) = &self.open else { return };
        if first {
            open.window.center();
        }
        // A menu bar app is not in front; the window would open behind the active app.
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        open.window.makeKeyAndOrderFront(None);
        // Not into a desktop's name, as the window would on its own.
        open.window.makeFirstResponder(None);
    }

    /// Brings the window up to date with `s` while it is open.
    pub fn show(&mut self, s: &Status) {
        if self.open.as_ref().is_some_and(|o| o.window.isVisible()) {
            self.follow(s);
        }
    }

    /// The window's number, for others to be put under it.
    pub fn number(&self) -> Option<isize> {
        self.open.as_ref().map(|o| o.window.windowNumber())
    }

    /// Shows whether the app starts at login, after that was changed.
    pub fn show_login(&self) {
        if let Some(button) = &*self.login.borrow() {
            show_login(button);
        }
    }

    fn follow(&mut self, s: &Status) {
        let Some(open) = &mut self.open else { return };
        if open.contents.lang != s.lang || open.contents.desktops != s.desktops.len() {
            let tab = open.contents.tabs.selectedTabViewItemIndex();
            open.contents = Contents::new(open.window.mtm(), s, self.on_change.clone());
            self.put_contents(tab);
        }
        if let Some(open) = &self.open {
            open.contents.show(s);
        }
    }

    /// Puts the contents, made anew, into the window, with this tab chosen.
    fn put_contents(&self, tab: isize) {
        let Some(open) = &self.open else { return };
        *self.login.borrow_mut() = Some(open.contents.login.clone());
        show_login(&open.contents.login);
        open.contents.tabs.setSelectedTabViewItemIndex(tab);
        open.window.setContentViewController(Some(&open.contents.tabs));
        open.window.makeFirstResponder(None);
        // The window is called what the tab shown is called.
        let title = NSString::from_str("title");
        let tabs: &AnyObject = &open.contents.tabs;
        // SAFETY: both have a "title" that can be observed; the tabs live as long as the window shows them.
        let _: () = unsafe { msg_send![&*open.window, bind: &*title, toObject: tabs, withKeyPath: &*title, options: None::<&AnyObject>] };
    }
}
