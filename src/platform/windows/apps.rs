//! The windows of other programs: brings the one forward that a Claude Code
//! session runs in.

use super::{Handle, text, wide};
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SW_SHOWNORMAL,
    SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW, WS_VISIBLE,
};

/// How far up a process's parents its window is looked for.
const PARENTS: usize = 16;
/// The desktop itself, which starts most programs: its windows are nobody's session.
const DESKTOP: &str = "explorer.exe";

/// Each process, with the one that started it and the name of its program.
fn processes() -> HashMap<u32, (u32, String)> {
    let mut found = HashMap::new();
    // SAFETY: a list of our own, closed when it goes, and room for one entry at a time.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return found;
        }
        let list = Handle(list);
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut p) != 0;
        while more {
            found.insert(p.th32ProcessID, (p.th32ParentProcessID, text(&p.szExeFile)));
            more = Process32NextW(list.0, &mut p) != 0;
        }
    }
    found
}

/// The process `pid` and those above it, up to the desktop.
fn chain(pid: u32, all: &HashMap<u32, (u32, String)>) -> Vec<u32> {
    let mut chain = Vec::new();
    let mut next = pid;
    while let Some((parent, program)) = all.get(&next).filter(|_| chain.len() < PARENTS && !chain.contains(&next)) {
        if program.eq_ignore_ascii_case(DESKTOP) {
            break;
        }
        chain.push(next);
        next = *parent;
    }
    chain
}

/// The windows one can switch to, the front one first: each with its process and its title.
fn windows() -> Vec<(HWND, u32, String)> {
    extern "system" fn add(window: HWND, list: LPARAM) -> i32 {
        // SAFETY: the list below, which waits for this; the window may be gone, and then has no title.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            if style & WS_VISIBLE != 0 && ex & WS_EX_TOOLWINDOW == 0 && GetWindow(window, GW_OWNER).is_null() {
                let (mut title, mut pid) = ([0u16; 512], 0);
                GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
                GetWindowThreadProcessId(window, &mut pid);
                let title = text(&title);
                if !title.is_empty() {
                    (*(list as *mut Vec<(HWND, u32, String)>)).push((window, pid, title));
                }
            }
        }
        1
    }
    let mut list = Vec::new();
    // SAFETY: the callback only adds to the list, which outlives the call.
    unsafe { EnumWindows(Some(add), &raw mut list as LPARAM) };
    list
}

/// The window a process runs in: of the nearest above it that has any, the one
/// with `folder` in its title, as editors have it there, or else the front one.
fn window_of(chain: &[u32], windows: &[(HWND, u32, String)], folder: Option<&str>) -> Option<HWND> {
    chain.iter().find_map(|pid| {
        let own: Vec<_> = windows.iter().filter(|w| w.1 == *pid).collect();
        let named = folder.filter(|f| !f.is_empty()).and_then(|f| own.iter().find(|w| w.2.contains(f)));
        named.or(own.first()).map(|w| w.0)
    })
}

/// The terminal's window whose console a process has, where the terminal did
/// not start it but took it over, as Windows Terminal does.
fn terminal_of(pid: u32) -> Option<HWND> {
    // SAFETY: takes the console for a moment, unless FleetStrip has one itself; only asks for windows.
    unsafe {
        if !GetConsoleWindow().is_null() || AttachConsole(pid) == 0 {
            return None;
        }
        let window = GetAncestor(GetConsoleWindow(), GA_ROOTOWNER);
        FreeConsole();
        (!window.is_null() && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_VISIBLE != 0).then_some(window)
    }
}

/// Brings the window forward that the process `pid` runs in; of an editor's, the one with `folder`.
pub fn bring_forward(pid: i32, folder: Option<&str>) {
    let chain = chain(pid as u32, &processes());
    let folder = folder.map(crate::claude::last_folder);
    let Some(window) = window_of(&chain, &windows(), folder).or_else(|| terminal_of(pid as u32)) else { return };
    // SAFETY: a window that was there a moment ago; if it is gone, nothing happens.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

/// Opens an address with the app that is for it.
pub fn open_address(address: &str) {
    // SAFETY: valid texts that outlive the call.
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(address).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_followed_up_to_the_desktop() {
        let all: HashMap<u32, (u32, String)> =
            [(10, 1, "explorer.exe"), (20, 10, "Code.exe"), (30, 20, "Code.exe"), (40, 30, "claude.exe"), (50, 50, "odd.exe")].map(|(p, up, name)| (p, (up, name.to_string()))).into();
        assert_eq!(chain(40, &all), [40, 30, 20]);
        assert_eq!((chain(50, &all), chain(99, &all)), (vec![50], vec![]));
        let w = |n: usize| n as HWND;
        let windows = [(w(1), 10, "Documents".to_string()), (w(2), 20, "main.rs - website - Visual Studio Code".into()), (w(3), 20, "lib.rs - fleetstrip - Visual Studio Code".into())];
        assert_eq!(window_of(&[40, 30, 20], &windows, Some("fleetstrip")), Some(w(3)));
        // Without a window of that name, the front one; without any, none.
        assert_eq!(window_of(&[40, 30, 20], &windows, Some("other")), Some(w(2)));
        assert_eq!(window_of(&[40, 30], &windows, None), None);
        // This process is there, below the one that started it.
        let me = std::process::id();
        assert_eq!(chain(me, &processes()).first(), Some(&me));
    }
}
