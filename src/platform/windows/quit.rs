//! What asks FleetStrip to stop on Windows, so that none of it ends the
//! program in the middle of a picture sent to the panel: `fleetstrip quit`,
//! which works from another session too, such as SSH's, and the user logging
//! out.

use super::{Handle, wide};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, WM_CLOSE, WM_ENDSESSION, WNDCLASSW, WS_OVERLAPPED};

/// Set to ask the FleetStrip running to stop. In every session's sight.
const EVENT: &str = r"Global\io.github.hey-koko-app.fleetstrip.quit";
/// How long the end of a session waits for the picture on its way.
const LAST_PICTURE: Duration = Duration::from_secs(4);
/// How long `fleetstrip quit` waits for the other to go.
const PATIENCE: Duration = Duration::from_secs(10);

/// The FleetStrip that runs, one at a time.
pub struct Running(Option<Handle>);

/// Marks FleetStrip as running. None if another one is already.
pub fn only_one() -> Option<Running> {
    // SAFETY: a valid name; the last error is of this call.
    unsafe {
        let name = wide(EVENT);
        let event = CreateEventW(null(), 1, 0, name.as_ptr());
        let there = GetLastError() == ERROR_ALREADY_EXISTS;
        let event = (!event.is_null()).then_some(Handle(event));
        (!there).then_some(Running(event))
    }
}

static ASKED: OnceLock<Sender<()>> = OnceLock::new();

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ask = || ASKED.get().is_some_and(|a| a.send(()).is_ok());
    match message {
        // Closed by another program. The window goes with this one.
        WM_CLOSE => {
            ask();
            0
        }
        // Once this returns, Windows may end the program: by then it has ended itself.
        WM_ENDSESSION if w != 0 => {
            if ask() {
                std::thread::sleep(LAST_PICTURE);
            }
            0
        }
        // SAFETY: what Windows passed on.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// Calls `stop` once FleetStrip is asked to stop.
pub fn when_asked(running: Running, stop: impl FnOnce() + Send + 'static) {
    let (asked, wait) = channel();
    let _ = ASKED.set(asked.clone());
    std::thread::spawn(move || {
        if wait.recv().is_ok() {
            stop();
        }
    });
    if let Some(event) = running.0 {
        let handle = event.0 as usize;
        // Never closed: its being there tells that FleetStrip runs.
        std::mem::forget(event);
        std::thread::spawn(move || {
            // SAFETY: the event stays open for as long as the program runs.
            if unsafe { WaitForSingleObject(handle as _, INFINITE) } == WAIT_OBJECT_0 {
                let _ = asked.send(());
            }
        });
    }
    std::thread::spawn(|| {
        // SAFETY: a window of our own class, never shown, whose messages this thread reads.
        unsafe {
            let class = wide("FleetStrip");
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class.as_ptr(), ..Default::default() });
            CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}

/// Asks the FleetStrip running to stop, and waits until it has. False if there is none.
pub fn ask() -> Result<bool, String> {
    // SAFETY: a valid name, and a handle closed when it goes.
    let open = || unsafe { OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE, 0, wide(EVENT).as_ptr()) };
    let event = open();
    if event.is_null() {
        let e = std::io::Error::last_os_error();
        return if e.kind() == std::io::ErrorKind::NotFound { Ok(false) } else { Err(e.to_string()) };
    }
    // SAFETY: an open event.
    let set = unsafe { SetEvent(event) } != 0;
    drop(Handle(event));
    if !set {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // The event goes with the last program that has it open.
    let until = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < until {
        let event = open();
        if event.is_null() {
            return Ok(true);
        }
        drop(Handle(event));
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("FleetStrip was asked to stop, but still runs".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_runs_at_a_time_until_it_is_asked_to_stop() {
        // Left alone where the user's own FleetStrip runs.
        let Some(running) = only_one() else {
            eprintln!("skipped: FleetStrip runs");
            return;
        };
        assert!(only_one().is_none());
        let (stopped, wait) = channel();
        when_asked(running, move || {
            let _ = stopped.send(());
        });
        // Still there once `when_asked` has returned.
        assert!(only_one().is_none());
        std::thread::spawn(ask);
        assert!(wait.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
