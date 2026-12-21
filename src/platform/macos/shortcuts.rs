//! The keyboard shortcuts that switch desktops whichever app is in front:
//! Control-Option-Command with the left or right arrow. Carbon's hot keys,
//! unlike AppKit's key monitors, need no permission from the user.

use std::ffi::c_void;

type Ref = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = unsafe extern "C" fn(next: Ref, event: Ref, on_press: *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(target: Ref, handler: Handler, count: usize, types: *const EventTypeSpec, data: *mut c_void, out: *mut Ref) -> i32;
    fn RemoveEventHandler(handler: Ref) -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: HotKeyId, target: Ref, options: u32, out: *mut Ref) -> i32;
    fn UnregisterEventHotKey(hot_key: Ref) -> i32;
    fn GetEventParameter(event: Ref, name: u32, wanted: u32, actual: *mut u32, size: usize, actual_size: *mut usize, out: *mut c_void) -> i32;
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const SIGNATURE: u32 = u32::from_be_bytes(*b"flst");
const NOT_HANDLED: i32 = -9874;

/// Control, Option and Command together, as Carbon writes them.
const MODIFIERS: u32 = 0x1000 | 0x0800 | 0x0100;
/// The arrow keys and how many desktops on each goes; a hot key's id is its place here.
const KEYS: [(u32, i32); 2] = [(0x7B, -1), (0x7C, 1)];

type OnPress = Box<dyn Fn(i32)>;

/// The shortcuts, which work for as long as this lives.
pub struct DesktopShortcuts {
    handler: Ref,
    keys: Vec<Ref>,
    on_press: *mut OnPress,
}

impl DesktopShortcuts {
    /// `on_press` hears each press, on the main thread: 1 for the next desktop, -1 for the one before.
    pub fn new(on_press: impl Fn(i32) + 'static) -> Self {
        let mut this = Self { handler: std::ptr::null_mut(), keys: Vec::new(), on_press: Box::into_raw(Box::new(Box::new(on_press))) };
        let pressed_type = EventTypeSpec { class: KEYBOARD, kind: HOT_KEY_PRESSED };
        // SAFETY: called on the main thread; `on_press` is freed only after the handler is removed.
        unsafe {
            let target = GetApplicationEventTarget();
            let status = InstallEventHandler(target, pressed, 1, &pressed_type, this.on_press.cast(), &mut this.handler);
            if status != 0 {
                eprintln!("FleetStrip: no keyboard shortcuts for desktops: error {status}");
                return this;
            }
            for (i, (key, _)) in KEYS.iter().enumerate() {
                let mut hot_key = std::ptr::null_mut();
                let status = RegisterEventHotKey(*key, MODIFIERS, HotKeyId { signature: SIGNATURE, id: i as u32 }, target, 0, &mut hot_key);
                if status == 0 {
                    this.keys.push(hot_key);
                } else {
                    eprintln!("FleetStrip: a keyboard shortcut for desktops is taken: error {status}");
                }
            }
        }
        this
    }
}

impl Drop for DesktopShortcuts {
    fn drop(&mut self) {
        // SAFETY: each was made in `new` and is released once, the handler before what it calls.
        unsafe {
            for key in self.keys.drain(..) {
                UnregisterEventHotKey(key);
            }
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
            drop(Box::from_raw(self.on_press));
        }
    }
}

unsafe extern "C" fn pressed(_next: Ref, event: Ref, on_press: *mut c_void) -> i32 {
    let mut id = HotKeyId::default();
    let size = std::mem::size_of::<HotKeyId>();
    // SAFETY: a hot key's event carries its id, of the size asked for.
    let status = unsafe {
        GetEventParameter(event, DIRECT_OBJECT, HOT_KEY_ID, std::ptr::null_mut(), size, std::ptr::null_mut(), (&raw mut id).cast())
    };
    match KEYS.get(id.id as usize) {
        Some((_, by)) if status == 0 && id.signature == SIGNATURE => {
            // SAFETY: the box made in `new`, alive for as long as the handler is installed.
            unsafe { (*on_press.cast::<OnPress>())(*by) };
            0
        }
        _ => NOT_HANDLED,
    }
}
