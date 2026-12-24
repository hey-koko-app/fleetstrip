//! Small dialogs, made of the system's own controls, so that text is typed as
//! anywhere else, with an input method for Chinese too.

use super::floating::Screen;
use super::{text, wide};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateFontIndirectW, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, DeleteObject, DrawTextW, FW_SEMIBOLD, GetDC, HFONT, LOGFONTW, ReleaseDC, SelectObject};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{ACTCTXW, ActivateActCtx, CreateActCtxW, DeactivateActCtx};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::{BFFM_INITIALIZED, BFFM_SETOKTEXT, BFFM_SETSELECTIONW, BIF_BROWSEINCLUDEFILES, BIF_NEWDIALOGSTYLE, BROWSEINFOW, GPFIDL_DEFAULT, SHBrowseForFolderW, SHGetPathFromIDListEx};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, CreateWindowExW, DLGTEMPLATE, DS_MODALFRAME, DialogBoxIndirectParamW, ES_AUTOHSCROLL, EndDialog, GWLP_USERDATA, GetCursorPos, GetDlgItem, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, HWND_TOPMOST, IDCANCEL, IDOK, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    WM_CLOSE, WM_COMMAND, WM_INITDIALOG, WM_SETFONT, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

/// The number of the field for text; the buttons have the system's own.
const FIELD: i32 = 100;
/// The dialog's measures, in points: its width inside, the room round and
/// between what is in it, how high the field is, and the buttons.
const WIDTH: f64 = 400.0;
const MARGIN: f64 = 20.0;
const GAP: f64 = 10.0;
const FIELD_HEIGHT: f64 = 26.0;
const BUTTON: (f64, f64) = (92.0, 28.0);
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32;
/// EM_SETSEL.
const SELECT: u32 = 0xB1;

struct Ask<'a> {
    title: &'a str,
    message: &'a str,
    /// What the field starts with; None for a dialog without one.
    initial: Option<&'a str>,
    ok: &'a str,
    cancel: &'a str,
    fonts: [HFONT; 2],
    answer: Option<String>,
}

/// Asks for a line of text in a small dialog. None if cancelled.
pub fn ask_text(title: &str, message: &str, initial: &str, ok: &str, cancel: &str) -> Option<String> {
    ask(title, message, Some(initial), ok, cancel)
}

/// Asks whether to go ahead, in a small dialog with `ok` as the button that does.
pub fn confirm(title: &str, message: &str, ok: &str, cancel: &str) -> bool {
    ask(title, message, None, ok, cancel).is_some()
}

/// Says what went wrong.
pub fn tell(problem: &str) {
    // SAFETY: valid texts that outlive the dialog.
    unsafe { MessageBoxW(null_mut(), wide(problem).as_ptr(), wide("FleetStrip").as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}

fn ask(title: &str, message: &str, initial: Option<&str>, ok: &str, cancel: &str) -> Option<String> {
    #[repr(C, align(4))]
    struct Empty {
        template: DLGTEMPLATE,
        /// No menu, the usual class, no title: all of it is made in `fill`.
        rest: [u16; 3],
    }
    let empty = Empty { template: DLGTEMPLATE { style: STYLE, dwExtendedStyle: WS_EX_TOPMOST, cdit: 0, x: 0, y: 0, cx: 10, cy: 10 }, rest: [0; 3] };
    let mut ask = Ask { title, message, initial, ok, cancel, fonts: [null_mut(); 2], answer: None };
    with_themes(|| {
        // SAFETY: the template and `ask` outlive the dialog, which this waits for.
        unsafe { DialogBoxIndirectParamW(GetModuleHandleW(null()), (&raw const empty).cast(), null_mut(), Some(on_message), &raw mut ask as LPARAM) };
    });
    for font in ask.fonts.into_iter().filter(|f| !f.is_null()) {
        // SAFETY: fonts of our own, whose controls are gone.
        unsafe { DeleteObject(font) };
    }
    ask.answer
}

unsafe extern "system" fn on_message(dialog: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    // SAFETY: the dialog keeps the `Ask` it was made with, which outlives it.
    unsafe {
        match message {
            WM_INITDIALOG => {
                SetWindowLongPtrW(dialog, GWLP_USERDATA, l);
                fill(dialog, &mut *(l as *mut Ask));
                // The focus is set.
                0
            }
            WM_COMMAND if [IDOK, IDCANCEL].contains(&((w & 0xFFFF) as i32)) => {
                let ask = GetWindowLongPtrW(dialog, GWLP_USERDATA) as *mut Ask;
                if (w & 0xFFFF) as i32 == IDOK && !ask.is_null() {
                    let field = GetDlgItem(dialog, FIELD);
                    let mut typed = vec![0u16; GetWindowTextLengthW(field).max(0) as usize + 1];
                    GetWindowTextW(field, typed.as_mut_ptr(), typed.len() as i32);
                    (*ask).answer = Some(text(&typed));
                }
                EndDialog(dialog, 0);
                1
            }
            WM_CLOSE => {
                EndDialog(dialog, 0);
                1
            }
            _ => 0,
        }
    }
}

/// Puts everything into the dialog, sizes it to that, and puts it in the middle of the screen the mouse is on.
unsafe fn fill(dialog: HWND, ask: &mut Ask) {
    let mut mouse = POINT::default();
    // SAFETY: a dialog just made, and valid texts and places throughout.
    unsafe {
        GetCursorPos(&mut mouse);
        let screen = Screen::at((mouse.x as f64, mouse.y as f64)).or_else(Screen::main);
        let k = screen.map_or(1.0, |s| s.scale);
        let dpi = (k * 96.0).round() as u32;
        let px = |points: f64| (points * k).round() as i32;
        ask.fonts = fonts(dpi);
        let [plain, bold] = ask.fonts;
        let inside = px(WIDTH - 2.0 * MARGIN);
        let instance = GetModuleHandleW(null());
        let child = |class: &str, words: &str, style: u32, ex: u32, (x, y, w, h): (i32, i32, i32, i32), id: i32, font: HFONT| {
            let window = CreateWindowExW(ex, wide(class).as_ptr(), wide(words).as_ptr(), WS_CHILD | WS_VISIBLE | style, x, y, w, h, dialog, id as usize as *mut c_void, instance, null());
            SendMessageW(window, WM_SETFONT, font as WPARAM, 1);
            window
        };
        let mut y = px(MARGIN);
        for (words, font) in [(ask.title, bold), (ask.message, plain)] {
            if !words.is_empty() {
                let h = height(words, font, inside);
                // SS_NOPREFIX: an & is one.
                child("STATIC", words, 0x80, 0, (px(MARGIN), y, inside, h), -1, font);
                y += h + px(GAP);
            }
        }
        let field = ask.initial.map(|initial| {
            y += px(GAP / 2.0);
            let field = child("EDIT", initial, WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, (px(MARGIN), y, inside, px(FIELD_HEIGHT)), FIELD, plain);
            y += px(FIELD_HEIGHT + GAP);
            field
        });
        y += px(GAP / 2.0);
        let (bw, bh) = (px(BUTTON.0), px(BUTTON.1));
        let right = px(WIDTH - MARGIN);
        let go = child("BUTTON", ask.ok, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, (right - 2 * bw - px(GAP), y, bw, bh), IDOK, plain);
        child("BUTTON", ask.cancel, WS_TABSTOP, 0, (right - bw, y, bw, bh), IDCANCEL, plain);
        y += bh + px(MARGIN);

        SetWindowTextW(dialog, wide("FleetStrip").as_ptr());
        let mut frame = RECT { left: 0, top: 0, right: px(WIDTH), bottom: y };
        AdjustWindowRectExForDpi(&mut frame, STYLE, 0, WS_EX_TOPMOST, dpi);
        let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
        let (cx, cy) = screen.map_or((400.0, 300.0), |s| s.area().center());
        SetWindowPos(dialog, HWND_TOPMOST, px(cx) - w / 2, px(cy) - h / 2, w, h, 0);
        SetForegroundWindow(dialog);
        SetFocus(field.unwrap_or(go));
        if let Some(field) = field {
            SendMessageW(field, SELECT, 0, -1);
        }
    }
}

/// The system's font for messages, and a semibold one a little larger for titles.
pub(super) fn fonts(dpi: u32) -> [HFONT; 2] {
    let mut m = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    // SAFETY: as much room as said, and fonts of plain descriptions.
    unsafe {
        SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, m.cbSize, (&raw mut m).cast(), 0, dpi);
        let plain = m.lfMessageFont;
        let bold = LOGFONTW { lfWeight: FW_SEMIBOLD as i32, lfHeight: plain.lfHeight * 6 / 5, ..plain };
        [CreateFontIndirectW(&plain), CreateFontIndirectW(&bold)]
    }
}

/// How high `words` are, broken into lines `width` pixels wide.
fn height(words: &str, font: HFONT, width: i32) -> i32 {
    let mut r = RECT { left: 0, top: 0, right: width, bottom: 0 };
    // SAFETY: the screen's own context, given back with the font it had.
    unsafe {
        let dc = GetDC(null_mut());
        let old = SelectObject(dc, font);
        DrawTextW(dc, wide(words).as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(dc, old);
        ReleaseDC(null_mut(), dc);
    }
    r.bottom
}

/// Runs `f` with the system's current look for what it makes. A program that
/// does not ask for that in a manifest gets the controls of Windows 95; the
/// shell's own manifest asks as well.
pub(super) fn with_themes(f: impl FnOnce()) {
    /// ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID and ACTCTX_FLAG_RESOURCE_NAME_VALID.
    const GIVEN: u32 = 4 | 8;
    /// The shell's manifest, by its number.
    const MANIFEST: *const u16 = 124 as *const u16;
    static CONTEXT: OnceLock<usize> = OnceLock::new();
    let context = *CONTEXT.get_or_init(|| {
        let mut folder = [0u16; 260];
        // SAFETY: as much room as said; the texts outlive the call.
        unsafe {
            GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32);
            let shell = wide("shell32.dll");
            let ask = ACTCTXW {
                cbSize: size_of::<ACTCTXW>() as u32,
                dwFlags: GIVEN,
                lpSource: shell.as_ptr(),
                lpAssemblyDirectory: folder.as_ptr(),
                lpResourceName: MANIFEST,
                ..Default::default()
            };
            CreateActCtxW(&ask) as usize
        }
    });
    let mut cookie = 0;
    // SAFETY: a context that is never let go; taken back in the same function.
    let on = context != INVALID_HANDLE_VALUE as usize && unsafe { ActivateActCtx(context as _, &mut cookie) } != 0;
    f();
    if on {
        // SAFETY: as above.
        unsafe { DeactivateActCtx(0, cookie) };
    }
}

/// Asks for a folder of pictures and videos, or one file; `start` is what is chosen at first.
pub fn choose_media(message: &str, choose: &str, start: Option<&Path>) -> Option<PathBuf> {
    struct Start {
        path: Option<Vec<u16>>,
        choose: Vec<u16>,
    }
    unsafe extern "system" fn on_browse(window: HWND, message: u32, _: LPARAM, start: LPARAM) -> i32 {
        if message == BFFM_INITIALIZED {
            // SAFETY: the `Start` below, which outlives the dialog.
            unsafe {
                let start = &*(start as *const Start);
                SendMessageW(window, BFFM_SETOKTEXT, 0, start.choose.as_ptr() as LPARAM);
                if let Some(path) = &start.path {
                    SendMessageW(window, BFFM_SETSELECTIONW, 1, path.as_ptr() as LPARAM);
                }
                SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                SetForegroundWindow(window);
            }
        }
        0
    }
    let start = Start { path: start.map(wide), choose: wide(choose) };
    let title = wide(message);
    let mut path = vec![0u16; 4096];
    let mut chosen = false;
    with_themes(|| {
        // SAFETY: valid texts that outlive the dialog; what it gives is read and freed.
        unsafe {
            OleInitialize(null());
            let ask = BROWSEINFOW { lpszTitle: title.as_ptr(), ulFlags: BIF_NEWDIALOGSTYLE | BIF_BROWSEINCLUDEFILES, lpfn: Some(on_browse), lParam: &raw const start as LPARAM, ..Default::default() };
            let item = SHBrowseForFolderW(&ask);
            if !item.is_null() {
                chosen = SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, GPFIDL_DEFAULT) != 0;
                CoTaskMemFree(item as *const c_void);
            }
        }
    });
    let path = text(&path);
    (chosen && !path.is_empty()).then(|| path.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, PostMessageW};

    /// Waits for the dialog that thread `of` opens, and does `act` with it.
    fn meet(of: u32, act: impl FnOnce(HWND) + Send + 'static) -> std::thread::JoinHandle<()> {
        extern "system" fn found(window: HWND, to: LPARAM) -> i32 {
            // SAFETY: the place below. Only the dialog has the field or a button.
            unsafe {
                if !GetDlgItem(window, IDOK).is_null() {
                    *(to as *mut HWND) = window;
                }
            }
            1
        }
        std::thread::spawn(move || {
            for _ in 0..200 {
                let mut dialog: HWND = null_mut();
                // SAFETY: a place for a window, which outlives the call.
                unsafe { EnumThreadWindows(of, Some(found), &raw mut dialog as LPARAM) };
                if !dialog.is_null() {
                    // Until it is all there.
                    std::thread::sleep(Duration::from_millis(300));
                    return act(dialog);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    }

    #[test]
    fn a_dialog_gives_what_was_typed_or_nothing() {
        // SAFETY: only asks.
        let me = unsafe { GetCurrentThreadId() };
        let press = |dialog: HWND, id: i32| {
            // SAFETY: a dialog that is open.
            unsafe { PostMessageW(dialog, WM_COMMAND, id as WPARAM, 0) };
        };
        let typed = meet(me, move |d| {
            // SAFETY: as above; the text outlives the call.
            unsafe { SetWindowTextW(GetDlgItem(d, FIELD), wide("上海 & Tokyo").as_ptr()) };
            press(d, IDOK);
        });
        assert_eq!(ask_text("Cities", "Which?", "Chicago", "OK", "Cancel").as_deref(), Some("上海 & Tokyo"));
        typed.join().unwrap();
        let left = meet(me, move |d| press(d, IDOK));
        assert_eq!(ask_text("Cities", "", "Chicago", "OK", "Cancel").as_deref(), Some("Chicago"));
        left.join().unwrap();
        for (id, yes) in [(IDOK, true), (IDCANCEL, false)] {
            let pressed = meet(me, move |d| press(d, id));
            assert_eq!(confirm("Delete it?", "It does not come back.", "Delete", "Cancel"), yes);
            pressed.join().unwrap();
        }
    }
}
