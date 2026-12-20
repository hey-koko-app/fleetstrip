//! macOS: system fonts, language and appearance, App Nap, the login item,
//! opening the settings file, the floating window.

pub mod cf;
pub mod floating;
pub mod iokit;
pub mod menu_slider;
pub mod video;

use super::{FaceSource, FontSet, LoginItem, collection_index};
use cf::Cf;
use core_foundation_sys::base::CFTypeRef;
use core_foundation_sys::string::CFStringRef;
use core_foundation_sys::url::{CFURLGetFileSystemRepresentation, CFURLRef};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSActivityOptions, NSError, NSProcessInfo, NSString};
use std::ffi::c_void;
use std::path::{Path, PathBuf};

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontURLAttribute: CFStringRef;
    fn CTFontCreateWithName(name: CFStringRef, size: f64, matrix: *const c_void) -> CFTypeRef;
    fn CTFontCopyPostScriptName(font: CFTypeRef) -> CFStringRef;
    fn CTFontCopyAttribute(font: CFTypeRef, attribute: CFStringRef) -> CFTypeRef;
}

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// Where an installed font lives. None if CoreText would substitute another font.
fn font_file(postscript_name: &str) -> Option<PathBuf> {
    let name = cf::string(postscript_name);
    // SAFETY: CoreText calls with valid arguments; results are owned by Cf.
    unsafe {
        let font = Cf::owned(CTFontCreateWithName(name.ptr() as CFStringRef, 12.0, std::ptr::null()))?;
        let actual = Cf::owned(CTFontCopyPostScriptName(font.ptr()) as CFTypeRef)?;
        if cf::to_string(actual.ptr()).as_deref() != Some(postscript_name) {
            return None;
        }
        let url = Cf::owned(CTFontCopyAttribute(font.ptr(), kCTFontURLAttribute))?;
        let mut buf = [0u8; 1024];
        if CFURLGetFileSystemRepresentation(url.ptr() as CFURLRef, 1, buf.as_mut_ptr(), buf.len() as _) == 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0)?;
        Some(PathBuf::from(String::from_utf8_lossy(&buf[..end]).into_owned()))
    }
}

fn named(postscript_names: [&str; 3]) -> [Option<FaceSource>; 3] {
    postscript_names.map(|n| {
        let path = font_file(n)?;
        let index = collection_index(&path, n)?;
        Some(FaceSource { path, index, weight: None })
    })
}

/// SF Pro Rounded for Latin text and digits (the look of the system's rounded
/// design), PingFang SC for Chinese, Yuanti SC for rounded Chinese. All come
/// with macOS; nothing is bundled. Yuanti is one of the fonts the system
/// downloads, so it may be missing; then PingFang stands in for it.
pub fn font_set() -> FontSet {
    let rounded = ["/System/Library/Fonts/SFNSRounded.ttf", "/System/Library/Fonts/SFNS.ttf"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists());
    // Medium, Semibold and Bold as named in the font.
    let latin = [508.0, 590.8, 700.0].map(|w| rounded.clone().map(|path| FaceSource { path, index: 0, weight: Some(w) }));
    let mut cjk = named(["PingFangSC-Medium", "PingFangSC-Semibold", "PingFangSC-Semibold"]);
    if cjk.iter().all(Option::is_none) {
        cjk = named(["HiraginoSansGB-W3", "HiraginoSansGB-W6", "HiraginoSansGB-W6"]);
    }
    let rounded_cjk = named(["STYuanti-SC-Regular", "STYuanti-SC-Bold", "STYuanti-SC-Bold"]);
    FontSet { latin, cjk, rounded_cjk }
}

/// The user's languages in order of preference, such as ["zh-Hans-CN", "en-US"].
pub fn preferred_languages() -> Vec<String> {
    objc2::rc::autoreleasepool(|_| {
        objc2_foundation::NSLocale::preferredLanguages().iter().map(|s| s.to_string()).collect()
    })
}

/// A text value of the global preferences, which System Settings writes.
fn global_preference(key: &str) -> Option<String> {
    use core_foundation_sys::preferences::{
        CFPreferencesAppSynchronize, CFPreferencesCopyAppValue, kCFPreferencesAnyApplication,
    };
    let key = cf::string(key);
    // SAFETY: plain preference reads; the value is owned by Cf.
    unsafe {
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication);
        Cf::owned(CFPreferencesCopyAppValue(key.ptr() as CFStringRef, kCFPreferencesAnyApplication))
            .and_then(|v| cf::to_string(v.ptr()))
    }
}

/// Whether the system appearance is dark right now. Reads the global preference
/// that System Settings writes, also when it switches by itself at dusk and dawn.
/// How many seconds clocks in the time zone called `zone` (Asia/Tokyo, UTC)
/// are ahead of UTC at `unix`. None for a name the system does not know.
pub fn utc_offset(zone: &str, unix: i64) -> Option<i32> {
    use core_foundation_sys::base::kCFAllocatorDefault;
    use core_foundation_sys::timezone::{CFTimeZoneCreateWithName, CFTimeZoneGetSecondsFromGMT};
    // CoreFoundation counts time from 2001-01-01.
    const SINCE_2001: f64 = 978_307_200.0;
    let name = cf::string(zone);
    // SAFETY: a valid string; the zone returned is owned by Cf.
    unsafe {
        let tz = Cf::owned(CFTimeZoneCreateWithName(kCFAllocatorDefault, name.ptr() as CFStringRef, 0) as CFTypeRef)?;
        Some(CFTimeZoneGetSecondsFromGMT(tz.ptr() as _, unix as f64 - SINCE_2001).round() as i32)
    }
}

pub fn system_dark() -> bool {
    global_preference("AppleInterfaceStyle").is_some_and(|v| v.eq_ignore_ascii_case("dark"))
}

/// Whether temperatures are shown in Fahrenheit: as chosen in Language & Region,
/// or as the region does when nothing is chosen there.
pub fn fahrenheit() -> bool {
    match global_preference("AppleTemperatureUnit").as_deref() {
        Some("Fahrenheit") => true,
        Some("Celsius") => false,
        _ => super::fahrenheit_region(&global_preference("AppleLocale").unwrap_or_default()),
    }
}

/// Without this macOS throttles the timers of an app that has no window, and the
/// panel falls back to its logo. Keep the returned token for as long as the app runs.
pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    let info = NSProcessInfo::processInfo();
    let token = info.beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Keeps the USB panel updated"),
    );
    Some(Box::new(token))
}

fn in_app_bundle() -> bool {
    std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
}

fn main_app_service() -> Option<(&'static AnyClass, Retained<AnyObject>)> {
    if !in_app_bundle() {
        return None;
    }
    let class = AnyClass::get(c"SMAppService")?;
    // SAFETY: +[SMAppService mainAppService] takes no arguments and returns an object.
    let service: Option<Retained<AnyObject>> = unsafe { msg_send![class, mainAppService] };
    Some((class, service?))
}

pub fn login_item() -> LoginItem {
    let Some((_, service)) = main_app_service() else { return LoginItem::Unavailable };
    // SAFETY: -[SMAppService status] returns an NSInteger.
    let status: isize = unsafe { msg_send![&*service, status] };
    match status {
        1 => LoginItem::On,
        2 => LoginItem::NeedsApproval,
        _ => LoginItem::Off,
    }
}

pub fn set_login_item(on: bool) -> Result<LoginItem, String> {
    let (class, service) = main_app_service().ok_or("run FleetStrip.app to change this")?;
    // SAFETY: both methods take an NSError out-parameter and return BOOL.
    let result: Result<(), Retained<NSError>> = unsafe {
        if on { msg_send![&*service, registerAndReturnError: _] } else { msg_send![&*service, unregisterAndReturnError: _] }
    };
    if let Err(e) = result {
        return Err(e.localizedDescription().to_string());
    }
    let state = login_item();
    if state == LoginItem::NeedsApproval {
        // SAFETY: class method without arguments.
        let _: () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
    }
    Ok(state)
}

/// Opens a text file in the user's default text editor.
pub fn open_for_editing(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-t").arg(path).spawn();
}

/// Asks for a folder of pictures and videos, or one file; `start` is where the dialog opens.
pub fn choose_media(message: &str, choose: &str, start: Option<&Path>) -> Option<PathBuf> {
    use objc2_app_kit::{NSApplication, NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::NSURL;
    let mtm = objc2::MainThreadMarker::new()?;
    // A menu bar app is not in front; the dialog would open behind the active app.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(message)));
    panel.setPrompt(Some(&NSString::from_str(choose)));
    if let Some(dir) = start.and_then(|p| if p.is_dir() { Some(p) } else { p.parent() }) {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()))));
    }
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(PathBuf::from(panel.URL()?.path()?.to_string()))
}

/// A picture file, read by ImageIO (JPEG, PNG, HEIC, GIF, TIFF, WebP and the
/// rest macOS knows), turned upright as its EXIF says and scaled so its longer
/// side is at most `max_side` pixels: premultiplied RGBA, its width and height.
pub fn decode_image(path: &Path, max_side: u32) -> Option<(Vec<u8>, u32, u32)> {
    let url = objc2_core_foundation::CFURL::from_file_path(path)?;
    // SAFETY: no options are passed.
    let source = unsafe { objc2_image_io::CGImageSource::with_url(&url, None) }?;
    thumbnail(&source, 0, max_side)
}

/// Frame `index` of an image, as `decode_image` gives it.
fn thumbnail(source: &objc2_image_io::CGImageSource, index: usize, max_side: u32) -> Option<(Vec<u8>, u32, u32)> {
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGInterpolationQuality,
        kCGColorSpaceSRGB,
    };
    use objc2_image_io::{
        kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
    };
    let (yes, side) = (CFBoolean::new(true), CFNumber::new_i32(max_side.clamp(16, 8192) as i32));
    // SAFETY: the keys are ImageIO's own constants.
    let keys: [&CFString; 3] = unsafe {
        [kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize]
    };
    let values: [&CFType; 3] = [yes.as_ref(), yes.as_ref(), side.as_ref()];
    let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // SAFETY: the options are the CFString keys and CFBoolean or CFNumber values ImageIO documents.
    let image = unsafe { source.thumbnail_at_index(index, Some(options.as_ref())) }?;
    let (w, h) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    if w == 0 || h == 0 {
        return None;
    }
    let mut data = vec![0u8; w * h * 4];
    // SAFETY: kCGColorSpaceSRGB is a CoreGraphics constant.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: `data` holds w x h pixels of 4 bytes, rows of w * 4 bytes, and outlives the context.
    let context = unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info) }?;
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    CGContext::draw_image(Some(&context), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(&image));
    drop(context);
    Some((data, w as u32, h as u32))
}

/// The program a process runs.
pub fn program_path(pid: i32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    if pid <= 0 {
        return None;
    }
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as the call is told.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

/// The app a process runs in: the bundle of the first process, from it up
/// through its parents, that lives inside one. A helper app inside another
/// app's bundle counts as that app.
pub fn host_app(pid: i32) -> Option<PathBuf> {
    let mut pid = pid;
    for _ in 0..16 {
        if pid <= 1 {
            return None;
        }
        if let Some(path) = program_path(pid).map(|p| p.to_string_lossy().into_owned()) {
            if let Some(i) = path.find(".app/") {
                return Some(PathBuf::from(&path[..i + 4]));
            }
        }
        // SAFETY: proc_bsdinfo is plain data, filled in by the call.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut c_void, size) };
        if got != size {
            return None;
        }
        pid = info.pbi_ppid as i32;
    }
    None
}

/// Notifications need the app's bundle; run as a bare command there is none.
fn can_notify() -> bool {
    in_app_bundle()
}

/// Asks the user, once, to allow notifications.
pub fn ask_to_notify() {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
    if !can_notify() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let done = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &done);
}

/// Shows a notification, if the user allows them.
pub fn notify(title: &str, body: &str) {
    use objc2_user_notifications::{UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter};
    if !can_notify() {
        return;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let id = format!("fleetstrip-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
    UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
}

/// Plays the system's "Glass" sound.
pub fn play_sound() {
    use objc2_app_kit::NSSound;
    if let Some(sound) = NSSound::soundNamed(&NSString::from_str("Glass")) {
        sound.play();
    }
}

/// `text` in the bold of the menu's font, for a menu item to stand out.
pub fn bold_menu_text(text: &str) -> Retained<objc2_foundation::NSAttributedString> {
    use objc2_app_kit::{NSFont, NSFontAttributeName};
    use objc2_foundation::{NSAttributedString, NSDictionary};
    let font = NSFont::boldSystemFontOfSize(NSFont::menuFontOfSize(0.0).pointSize());
    let value: &AnyObject = &font;
    // SAFETY: reading an immutable AppKit constant.
    let key = unsafe { NSFontAttributeName };
    let attributes = NSDictionary::from_slices(&[key], &[value]);
    // SAFETY: a font is what the font attribute takes.
    unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(text), &attributes) }
}

/// Asks whether to go ahead, in a small dialog with `ok` as the button that does.
pub fn confirm(title: &str, message: &str, ok: &str, cancel: &str) -> bool {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return false };
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    alert.addButtonWithTitle(&NSString::from_str(ok));
    alert.addButtonWithTitle(&NSString::from_str(cancel));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Asks for a line of text in a small dialog. None if cancelled.
pub fn ask_text(title: &str, message: &str, initial: &str, ok: &str, cancel: &str) -> Option<String> {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSTextField};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let mtm = objc2::MainThreadMarker::new()?;
    // A menu bar app is not in front; the dialog would open behind the active app.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    alert.addButtonWithTitle(&NSString::from_str(ok));
    alert.addButtonWithTitle(&NSString::from_str(cancel));
    let field = NSTextField::textFieldWithString(&NSString::from_str(initial), mtm);
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(340.0, 24.0)));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    let answer = alert.runModal();
    (answer == NSAlertFirstButtonReturn).then(|| field.stringValue().to_string())
}
