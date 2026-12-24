//! The keyboard shortcuts that switch desktops whichever program is in front:
//! Ctrl, Alt and the Windows key with the left or right arrow.

use super::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_LEFT, VK_RIGHT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_MESSAGE, RegisterClassW, SetWindowLongPtrW, WM_HOTKEY, WNDCLASSW,
};

/// The arrow keys and how many desktops on each goes; a shortcut's number is its place here.
const KEYS: [(u16, i32); 2] = [(VK_LEFT, -1), (VK_RIGHT, 1)];

type OnPress = Box<dyn Fn(i32)>;

/// The shortcuts, which work for as long as this lives.
pub struct DesktopShortcuts {
    window: HWND,
    on_press: *mut OnPress,
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: what the window keeps is null, or `on_press`, which goes after the window.
    unsafe {
        let on_press = GetWindowLongPtrW(window, GWLP_USERDATA) as *const OnPress;
        if message == WM_HOTKEY && !on_press.is_null() {
            if let Some((_, by)) = KEYS.get(w) {
                (*on_press)(*by);
            }
            return 0;
        }
        DefWindowProcW(window, message, w, l)
    }
}

impl DesktopShortcuts {
    /// `on_press` hears each press, on this thread: 1 for the next desktop, -1 for the one before.
    pub fn new(on_press: impl Fn(i32) + 'static) -> Self {
        let on_press: *mut OnPress = Box::into_raw(Box::new(Box::new(on_press)));
        let class = wide("FleetStrip shortcuts");
        // SAFETY: the class lives as long as the program; the window only hears messages.
        let window = unsafe {
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class.as_ptr(), ..Default::default() });
            let window = CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), instance, null());
            SetWindowLongPtrW(window, GWLP_USERDATA, on_press as isize);
            window
        };
        for (i, (key, _)) in KEYS.iter().enumerate() {
            // SAFETY: a window of our own.
            if unsafe { RegisterHotKey(window, i as i32, MOD_CONTROL | MOD_ALT | MOD_WIN | MOD_NOREPEAT, *key as u32) } == 0 {
                eprintln!("FleetStrip: a keyboard shortcut for desktops is taken: {}", std::io::Error::last_os_error());
            }
        }
        Self { window, on_press }
    }
}

impl Drop for DesktopShortcuts {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and each let go of once, the window before what it calls.
        unsafe {
            for i in 0..KEYS.len() {
                UnregisterHotKey(self.window, i as i32);
            }
            DestroyWindow(self.window);
            drop(Box::from_raw(self.on_press));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

    #[test]
    fn a_press_goes_one_desktop_on_or_back() {
        let pressed: Rc<RefCell<Vec<i32>>> = Rc::default();
        let heard = pressed.clone();
        let s = DesktopShortcuts::new(move |by| heard.borrow_mut().push(by));
        for i in [1, 0, 7] {
            // SAFETY: a window of our own.
            unsafe { SendMessageW(s.window, WM_HOTKEY, i, 0) };
        }
        assert_eq!(*pressed.borrow(), [1, -1]);
    }
}
