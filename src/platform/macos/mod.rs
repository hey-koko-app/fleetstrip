//! macOS: system fonts, language and appearance, App Nap, the login item,
//! opening the settings file, the floating window, the settings window.

pub mod cf;
pub mod floating;
pub mod gallery;
pub mod hid;
pub mod iokit;
pub mod settings_window;
pub mod shortcuts;
pub mod video;

use super::{FaceSource, Faces, FontSet, LoginItem, collection_index, collection_index_where};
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
    static kCTFontNameAttribute: CFStringRef;
    static kCTFontFamilyNameAttribute: CFStringRef;
    static kCTFontTraitsAttribute: CFStringRef;
    fn CTFontManagerCopyAvailableFontFamilyNames() -> CFTypeRef;
    fn CTFontDescriptorCreateWithAttributes(attributes: CFTypeRef) -> CFTypeRef;
    fn CTFontDescriptorCreateMatchingFontDescriptors(descriptor: CFTypeRef, mandatory: CFTypeRef) -> CFTypeRef;
    fn CTFontDescriptorCopyAttribute(descriptor: CFTypeRef, attribute: CFStringRef) -> CFTypeRef;
    static kCTFontWeightTrait: CFStringRef;
    fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: CFStringRef) -> CFTypeRef;
    fn CTFontCreateCopyWithAttributes(font: CFTypeRef, size: f64, matrix: *const c_void, attributes: CFTypeRef) -> CFTypeRef;
    fn CTFontCreateForString(font: CFTypeRef, string: CFStringRef, range: core_foundation_sys::base::CFRange) -> CFTypeRef;
    fn CTFontCopyPostScriptName(font: CFTypeRef) -> CFStringRef;
    fn CTFontCopyAttribute(font: CFTypeRef, attribute: CFStringRef) -> CFTypeRef;
}

/// The system font, in CTFontUIFontType.
const SYSTEM_FONT: u32 = 2;

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
}

/// The file a CFURL points to.
fn url_path(url: CFTypeRef) -> Option<PathBuf> {
    let mut buf = [0u8; 1024];
    // SAFETY: url is a CFURL; the buffer is as long as said.
    if unsafe { CFURLGetFileSystemRepresentation(url as CFURLRef, 1, buf.as_mut_ptr(), buf.len() as _) } == 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0)?;
    Some(PathBuf::from(String::from_utf8_lossy(&buf[..end]).into_owned()))
}

/// The fonts of the system's own design, which it keeps out of its list of
/// families: their file, and the weights to set on it for medium, semibold and
/// bold. SF Pro itself is not among them: its letters are made in a form the
/// text drawing here cannot read.
const SYSTEM_FAMILIES: [(&str, &str, [f32; 3]); 3] = [
    ("SF Pro Rounded", "/System/Library/Fonts/SFNSRounded.ttf", [508.0, 590.8, 700.0]),
    ("New York", "/System/Library/Fonts/NewYork.ttf", [500.0, 600.0, 700.0]),
    ("SF Mono", "/System/Library/Fonts/SFNSMono.ttf", [500.0, 600.0, 700.0]),
];

/// The installed font families, as the system names them; read again when `fresh`.
fn families(fresh: bool) -> Vec<String> {
    use std::sync::Mutex;
    static LIST: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let Ok(mut list) = LIST.lock() else { return Vec::new() };
    if fresh || list.is_empty() {
        // SAFETY: the array returned is owned by Cf; its items are borrowed from it.
        if let Some(names) = Cf::owned(unsafe { CTFontManagerCopyAvailableFontFamilyNames() }) {
            *list = cf::items(names.ptr()).into_iter().filter_map(cf::to_string).collect();
        }
    }
    list.clone()
}

/// The family name of an installed font as the system writes it, for `name`
/// written in any case. None if there is no such font.
pub fn font_family(name: &str) -> Option<String> {
    let name = name.trim();
    if let Some((family, path, _)) = SYSTEM_FAMILIES.iter().find(|(f, _, _)| f.eq_ignore_ascii_case(name)) {
        return Path::new(path).exists().then(|| family.to_string());
    }
    let find = |list: Vec<String>| list.into_iter().find(|f| f.eq_ignore_ascii_case(name));
    // Asked of CoreText only for a family it lists: for a few other names it stalls.
    find(families(false)).or_else(|| find(families(true)))
}

/// A font family's faces for medium, semibold and bold: of the weights it has,
/// the nearest to each, a lighter one rather than a heavier. None if the
/// family is not installed.
fn family_faces(name: &str) -> Option<[Option<FaceSource>; 3]> {
    use core_foundation_sys::base::kCFAllocatorDefault;
    use core_foundation_sys::dictionary::{CFDictionaryCreate, kCFTypeDictionaryKeyCallBacks, kCFTypeDictionaryValueCallBacks};
    let family = font_family(name)?;
    if let Some((_, path, weights)) = SYSTEM_FAMILIES.iter().find(|(f, _, _)| *f == family) {
        return Some(weights.map(|w| Some(FaceSource { path: PathBuf::from(path), index: 0, weight: Some(w) })));
    }
    let value = cf::string(&family);
    // SAFETY: CoreText calls with valid arguments; results are owned by Cf, items borrowed from them.
    let faces: Vec<(String, PathBuf, f64)> = unsafe {
        let keys = [kCTFontFamilyNameAttribute as *const c_void];
        let values = [value.ptr()];
        let attributes = Cf::owned(CFDictionaryCreate(
            kCFAllocatorDefault,
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        ) as CFTypeRef)?;
        let descriptor = Cf::owned(CTFontDescriptorCreateWithAttributes(attributes.ptr()))?;
        let matches = Cf::owned(CTFontDescriptorCreateMatchingFontDescriptors(descriptor.ptr(), std::ptr::null()))?;
        cf::items(matches.ptr())
            .into_iter()
            .filter_map(|d| {
                let name = cf::to_string(Cf::owned(CTFontDescriptorCopyAttribute(d, kCTFontNameAttribute))?.ptr())?;
                let path = url_path(Cf::owned(CTFontDescriptorCopyAttribute(d, kCTFontURLAttribute))?.ptr())?;
                let traits = Cf::owned(CTFontDescriptorCopyAttribute(d, kCTFontTraitsAttribute))?;
                let weight = cf::to_f64(cf::get(traits.ptr(), "NSCTFontWeightTrait")).unwrap_or(0.0);
                // Italic, expanded and condensed faces left out.
                let symbolic = cf::to_i64(cf::get(traits.ptr(), "NSCTFontSymbolicTrait")).unwrap_or(0);
                (symbolic & (1 | 1 << 5 | 1 << 6) == 0).then_some((name, path, weight))
            })
            .collect()
    };
    // Medium, semibold and bold as CoreText weighs them, and as a variable font's axis does.
    let wanted = [(0.23, 500.0), (0.30, 600.0), (0.40, 700.0)];
    let off = |weight: f64, target: f64| if weight > target { (weight - target) * 1.5 } else { target - weight };
    let chosen = wanted.map(|(target, axis)| {
        let (name, path, _) = faces.iter().min_by(|a, b| off(a.2, target).total_cmp(&off(b.2, target)))?;
        let collection = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttc") || e.eq_ignore_ascii_case("otc"));
        let index = collection_index(path, name).or((!collection).then_some(0))?;
        Some(FaceSource { path: path.clone(), index, weight: Some(axis) })
    });
    chosen.iter().any(Option::is_some).then_some(chosen)
}

/// The fonts that stand in, in turn, for a language's font when it is
/// missing: its default first. Yuanti SC, the default for Simplified
/// Chinese, is one of the fonts the system downloads, so it may be missing at
/// first; PingFang stands in for it until then.
fn language_defaults(language: &str) -> &'static [&'static str] {
    match language {
        "zh-Hans" => &[crate::config::FontSettings::CHINESE, "PingFang SC", "Hiragino Sans GB"],
        _ => &[],
    }
}

/// The fonts `fonts` names, each as the default where it is missing. All come
/// with macOS, or are installed by the user: nothing is bundled.
pub fn font_set(fonts: &crate::config::FontSettings) -> FontSet {
    use crate::config::FontSettings;
    use std::collections::HashMap;
    use std::sync::Mutex;
    static FOUND: Mutex<Option<HashMap<FontSettings, FontSet>>> = Mutex::new(None);
    if let Some(set) = FOUND.lock().ok().and_then(|f| f.as_ref()?.get(fonts).cloned()) {
        return set;
    }
    let languages = fonts.languages().into_iter().filter_map(|(language, family)| {
        std::iter::once(family).chain(language_defaults(language).iter().copied()).find_map(family_faces)
    });
    let set = FontSet {
        latin: family_faces(&fonts.latin).or_else(|| family_faces(FontSettings::LATIN)).or_else(|| family_faces("Helvetica Neue")).unwrap_or_default(),
        languages: languages.collect(),
    };
    if let Ok(mut found) = FOUND.lock() {
        found.get_or_insert_with(HashMap::new).insert(fonts.clone(), set.clone());
    }
    set
}

/// The faces the system draws `c` with, at the three weights, when no font
/// chosen has it: as for Korean, Thai or Arabic, by the user's languages.
/// None if no font has it but the one that draws every character as a box.
pub fn fallback_faces(c: char) -> Option<Faces> {
    use core_foundation_sys::base::CFRange;
    let text = cf::string(c.encode_utf8(&mut [0; 4]));
    let range = CFRange { location: 0, length: c.len_utf16() as _ };
    // Medium, semibold and bold as CoreText weighs them, and as a variable font's axis does.
    let faces = [(0.23, 500.0), (0.30, 600.0), (0.40, 700.0)].map(|(weight, axis)| {
        // SAFETY: CoreText calls with valid arguments; each result is owned by a Cf.
        unsafe {
            let system = Cf::owned(CTFontCreateUIFontForLanguage(SYSTEM_FONT, 12.0, std::ptr::null()))?;
            let traits = cf::float_dict(&[(kCTFontWeightTrait, weight)]);
            let attributes = cf::dict(&[(kCTFontTraitsAttribute, traits.ptr())]);
            let descriptor = Cf::owned(CTFontDescriptorCreateWithAttributes(attributes.ptr()))?;
            let base = Cf::owned(CTFontCreateCopyWithAttributes(system.ptr(), 12.0, std::ptr::null(), descriptor.ptr()))?;
            let font = Cf::owned(CTFontCreateForString(base.ptr(), text.ptr() as CFStringRef, range))?;
            let name = cf::to_string(Cf::owned(CTFontCopyPostScriptName(font.ptr()) as CFTypeRef)?.ptr())?;
            if name == "LastResort" {
                return None;
            }
            let path = url_path(Cf::owned(CTFontCopyAttribute(font.ptr(), kCTFontURLAttribute))?.ptr())?;
            let collection = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttc") || e.eq_ignore_ascii_case("otc"));
            // A variable font names only one of its weights: any face of the same family will do.
            let family = name.split('-').next().unwrap_or(&name).to_string();
            let index = collection_index(&path, &name)
                .or_else(|| collection.then(|| collection_index_where(&path, |n| n.split('-').next() == Some(&family))).flatten())
                .or((!collection).then_some(0))?;
            Some(FaceSource { path, index, weight: Some(axis) })
        }
    });
    faces.iter().any(Option::is_some).then_some(faces)
}

/// `text` with its Chinese characters as Traditional Chinese writes them, or
/// else as Simplified Chinese does, by the system's own tables: 这 as 這, or 這
/// as 这. Characters both write alike stay as they are.
pub fn chinese_as(text: &str, traditional: bool) -> Option<String> {
    use core_foundation_sys::base::kCFAllocatorDefault;
    use core_foundation_sys::string::{CFMutableStringRef, CFStringCreateMutableCopy, CFStringTransform};
    let source = cf::string(text);
    let transform = cf::string(if traditional { "Hans-Hant" } else { "Hant-Hans" });
    // SAFETY: CoreFoundation calls with valid arguments; the copy is owned by a Cf.
    unsafe {
        let copy = Cf::owned(CFStringCreateMutableCopy(kCFAllocatorDefault, 0, source.ptr() as CFStringRef) as CFTypeRef)?;
        if CFStringTransform(copy.ptr() as CFMutableStringRef, std::ptr::null_mut(), transform.ptr() as CFStringRef, 0) == 0 {
            return None;
        }
        cf::to_string(copy.ptr())
    }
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

/// The day weeks start on as the system's region has it: 0 for Sunday, 1 for Monday.
pub fn first_weekday() -> u32 {
    objc2::rc::autoreleasepool(|_| (objc2_foundation::NSCalendar::currentCalendar().firstWeekday() as u32 + 6) % 7)
}

pub fn system_dark() -> bool {
    global_preference("AppleInterfaceStyle").is_some_and(|v| v.eq_ignore_ascii_case("dark"))
}

/// Whether nobody can see this user's screen: it is locked, or another user's
/// session is in front.
pub fn screen_locked() -> bool {
    // SAFETY: returns a dictionary we own, or null outside a login session.
    let Some(session) = Cf::owned(unsafe { CGSessionCopyCurrentDictionary() }) else {
        return false;
    };
    let flag = |key| cf::to_f64(cf::get(session.ptr(), key));
    flag("CGSSessionScreenIsLocked") == Some(1.0) || flag("kCGSSessionOnConsoleKey") == Some(0.0)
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

/// Gives text fields the keys they have in other apps: ⌘X, ⌘C, ⌘V, ⌘A, ⌘Z
/// and ⇧⌘Z come from the Edit menu, and a menu bar app has no menu bar. This
/// one is never shown; its commands go to the text being typed.
pub fn edit_keys() {
    use objc2::MainThreadOnly;
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let item = |title: &str, action: objc2::runtime::Sel, key: &str| {
        // SAFETY: the selectors are the standard ones of the responder chain, which looks for whoever answers them.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::from_str(key))
        }
    };
    let edit = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Edit"));
    edit.addItem(&item("Undo", objc2::sel!(undo:), "z"));
    // An upper-case key is with ⇧.
    edit.addItem(&item("Redo", objc2::sel!(redo:), "Z"));
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    edit.addItem(&item("Cut", objc2::sel!(cut:), "x"));
    edit.addItem(&item("Copy", objc2::sel!(copy:), "c"));
    edit.addItem(&item("Paste", objc2::sel!(paste:), "v"));
    edit.addItem(&item("Select All", objc2::sel!(selectAll:), "a"));
    // The first menu is the app's own; the Edit menu comes after it.
    let bar = NSMenu::new(mtm);
    for (title, menu) in [("FleetStrip", NSMenu::new(mtm)), ("Edit", edit)] {
        let top = NSMenuItem::new(mtm);
        top.setTitle(&NSString::from_str(title));
        top.setSubmenu(Some(&menu));
        bar.addItem(&top);
    }
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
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
fn host_app(pid: i32) -> Option<PathBuf> {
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

/// Brings the app forward that the process `pid` runs in; an editor with its window for `folder`.
pub fn bring_forward(pid: i32, folder: Option<&str>) {
    let Some(app) = host_app(pid) else { return };
    let mut open = std::process::Command::new("/usr/bin/open");
    open.arg("-a").arg(&app).args(folder);
    std::thread::spawn(move || {
        if let Err(e) = open.status() {
            eprintln!("FleetStrip: cannot bring {} forward: {e}", app.display());
        }
    });
}

/// Opens an address with the app that is for it.
pub fn open_address(address: &str) {
    let address = address.to_string();
    std::thread::spawn(move || {
        if let Err(e) = std::process::Command::new("/usr/bin/open").arg(&address).status() {
            eprintln!("FleetStrip: cannot open {address}: {e}");
        }
    });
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
