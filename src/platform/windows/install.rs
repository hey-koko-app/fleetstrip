//! Installs FleetStrip for the user who asks, and takes it away again: the
//! program is its own installer. It goes into a folder of its own, into the
//! Start menu, and into the list of installed apps, whose Uninstall button
//! starts it once more. Nothing takes an administrator.

use super::media::Com;
use super::{START, START_ALLOWED, registry_text, set_start, starts, wide};
use std::ffi::{OsStr, c_void};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, SHGetKnownFolderPath};

/// Where Windows lists what is installed for a user.
const APPS: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\FleetStrip";
const PROGRAM: &str = "fleetstrip.exe";

/// Where everything goes. Tests have places of their own.
pub struct Places {
    /// Keys in the registry: the list of apps, those that start at login and
    /// which of them were turned off, and what notifications go by.
    apps: String,
    start: String,
    start_allowed: String,
    notifies: String,
    shortcut: PathBuf,
    /// The folder it goes to, if none is said.
    usual: PathBuf,
}

/// The user's folder of programs in the Start menu.
fn start_menu() -> Option<PathBuf> {
    let mut path = std::ptr::null_mut();
    // SAFETY: a place for a text, which is copied and then freed.
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_Programs, 0, std::ptr::null_mut(), &mut path) >= 0 && !path.is_null();
        let text = found.then(|| super::settings_window::windows_text(path));
        CoTaskMemFree(path as *const c_void);
        text.map(PathBuf::from)
    }
}

fn set_text(key: &str, name: &str, value: impl AsRef<OsStr>) -> Result<(), String> {
    let value = wide(value);
    // SAFETY: valid names, and a text as long as said.
    done(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) })
}

fn set_number(key: &str, name: &str, value: u32) -> Result<(), String> {
    // SAFETY: valid names, and a number as long as said.
    done(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, (&raw const value).cast(), 4) })
}

fn done(e: u32) -> Result<(), String> {
    if e == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(e as i32).to_string()) }
}

/// What went wrong with a file.
fn with(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Puts a shortcut to `program` at `at`.
fn make_shortcut(at: &Path, program: &Path) -> windows::core::Result<()> {
    let _com = Com::new();
    // SAFETY: the class and the interfaces belong together; the texts outlive the calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(wide(program).as_ptr()))?;
        link.cast::<IPersistFile>()?.Save(PCWSTR(wide(at).as_ptr()), true)
    }
}

/// Whether both are the same file, however they are written.
fn same(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl Places {
    pub fn real() -> Option<Self> {
        Some(Self {
            apps: APPS.into(),
            start: START.into(),
            start_allowed: START_ALLOWED.into(),
            notifies: super::alerts::key(),
            shortcut: start_menu()?.join("FleetStrip.lnk"),
            usual: PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\FleetStrip"),
        })
    }

    /// The folder it is installed in.
    pub fn installed(&self) -> Option<PathBuf> {
        registry_text(HKEY_CURRENT_USER, &self.apps, "InstallLocation").map(PathBuf::from)
    }

    /// The folder it goes to: `asked` for, or else the one it is in already, or the usual one.
    pub fn folder(&self, asked: Option<PathBuf>) -> PathBuf {
        let asked = asked.map(|d| std::path::absolute(&d).unwrap_or(d));
        asked.or_else(|| self.installed()).unwrap_or_else(|| self.usual.clone())
    }

    /// Installs the program `from` into `folder`, over an earlier version if there is one. Where it is then.
    pub fn install(&self, from: &Path, folder: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(folder).map_err(with(folder))?;
        let program = folder.join(PROGRAM);
        if !same(from, &program) {
            std::fs::copy(from, &program).map_err(with(&program))?;
            // That it came from the internet was asked about when this was started; not each time from now on.
            let _ = std::fs::remove_file(folder.join(format!("{PROGRAM}:Zone.Identifier")));
        }
        make_shortcut(&self.shortcut, &program).map_err(|e| format!("{}: {e}", self.shortcut.display()))?;
        let run = |what: &str| format!("\"{}\" {what}", program.display());
        let size = std::fs::metadata(&program).map_or(0, |m| m.len());
        for (name, value) in [
            ("DisplayName", "FleetStrip".to_string()),
            ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
            ("Publisher", "hey-koko-app".into()),
            ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY").into()),
            ("DisplayIcon", program.display().to_string()),
            ("InstallLocation", folder.display().to_string()),
            ("UninstallString", run("uninstall")),
            ("QuietUninstallString", run("uninstall")),
        ] {
            set_text(&self.apps, name, value)?;
        }
        for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", (size / 1024) as u32)] {
            set_number(&self.apps, name, value)?;
        }
        // Started at login before, it is from where it is now.
        if starts(&self.start, &self.start_allowed) {
            set_start(&self.start, &self.start_allowed, &program, true)?;
        }
        Ok(program)
    }

    /// Takes away what `install` made, and what the program noted in the
    /// registry since; the settings too, in `settings`, if it is told where
    /// they are. The folder goes only if nothing else is in it. The one it was in.
    pub fn uninstall(&self, settings: Option<&Path>) -> Result<PathBuf, String> {
        let folder = self.installed().ok_or("FleetStrip is not installed")?;
        let program = folder.join(PROGRAM);
        if program.is_file() {
            if std::env::current_exe().is_ok_and(|me| same(&me, &program)) {
                remove_later(&program, &folder);
            } else {
                std::fs::remove_file(&program).map_err(with(&program))?;
            }
        }
        let _ = std::fs::remove_dir(&folder);
        let _ = std::fs::remove_file(&self.shortcut);
        set_start(&self.start, &self.start_allowed, &program, false)?;
        for key in [&self.notifies, &self.apps] {
            // SAFETY: a valid name, of a key that is FleetStrip's alone.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
        }
        if let Some(settings) = settings.filter(|s| s.is_dir()) {
            std::fs::remove_dir_all(settings).map_err(with(settings))?;
        }
        Ok(folder)
    }
}

/// Removes a program that still runs, which Windows does not let go of before
/// it has ended: a moment later, and its folder if nothing else is in it.
fn remove_later(program: &Path, folder: &Path) {
    use std::os::windows::process::CommandExt;
    let line = format!("/d /c \"ping -n 3 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"\"", program.display(), folder.display());
    // Not in the folder that is to go.
    let _ = crate::platform::command("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).spawn();
}

/// Whether this file is to be the installer, by its name, as it is offered for download.
pub fn is_setup() -> bool {
    std::env::current_exe().is_ok_and(|p| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")))
}

/// Has a FleetStrip that runs stop, and installs this one into `folder`. Where it is then.
pub fn install(folder: Option<PathBuf>) -> Result<PathBuf, String> {
    let places = Places::real().ok_or("cannot find your folders")?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    super::quit::ask()?;
    places.install(&me, &places.folder(folder))
}

/// Has it stop, and takes it away; with its settings, if `purge`. The folder it was in.
pub fn uninstall(purge: bool) -> Result<PathBuf, String> {
    let places = Places::real().ok_or("cannot find your folders")?;
    if places.installed().is_none() {
        return Err("FleetStrip is not installed".into());
    }
    super::quit::ask()?;
    places.uninstall(crate::config::dir().filter(|_| purge).as_deref())
}

/// The installer as one meets it on the desktop: asks, installs, and starts FleetStrip.
pub fn set_up() {
    let t = crate::config::Store::open().current.language.resolve().strings();
    let Some(places) = Places::real() else { return };
    let folder = places.folder(None);
    if !super::confirm(t.setup_title, &(t.setup_message)(&folder.display().to_string()), t.setup_install, t.cancel) {
        return;
    }
    match install(None) {
        Ok(program) => super::open_address(&program.display().to_string()),
        Err(e) => super::tell(&e),
    }
}

/// Whether there is a desktop here to start a program on, unlike over SSH.
pub fn has_desktop() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session = 0;
    // SAFETY: a place for a number.
    (unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }) != 0 && session != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_installed_goes_again_without_a_trace() {
        let id = format!("FleetStrip test install {}", std::process::id());
        let root = std::env::temp_dir().join(&id);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("settings")).unwrap();
        let key = |name: &str| format!(r"Software\{id}\{name}");
        let places = Places {
            apps: key("Apps"),
            start: key("Run"),
            start_allowed: key("Allowed"),
            notifies: key("Notifies"),
            shortcut: root.join("FleetStrip.lnk"),
            usual: root.join("usual"),
        };
        let from = root.join("FleetStrip-Setup.exe");
        std::fs::write(&from, "the program").unwrap();
        assert!(places.uninstall(None).is_err());
        assert_eq!(places.folder(None), places.usual);
        let elsewhere = root.join("else where");
        let program = places.install(&from, &elsewhere).unwrap();
        assert_eq!((program.as_path(), std::fs::read_to_string(&program).unwrap().as_str()), (elsewhere.join(PROGRAM).as_path(), "the program"));
        let of = |name: &str| registry_text(HKEY_CURRENT_USER, &places.apps, name).unwrap();
        assert_eq!((of("DisplayName"), of("UninstallString")), ("FleetStrip".into(), format!("\"{}\" uninstall", program.display())));
        assert!(places.shortcut.is_file() && !starts(&places.start, &places.start_allowed));
        // An update goes to the same folder, and starts from there at login if it did.
        set_start(&places.start, &places.start_allowed, Path::new(r"C:\before\fleetstrip.exe"), true).unwrap();
        std::fs::write(&from, "a later one").unwrap();
        let folder = places.folder(None);
        assert_eq!(folder, elsewhere);
        places.install(&from, &folder).unwrap();
        // Over itself, too.
        places.install(&program, &folder).unwrap();
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "a later one");
        assert_eq!(registry_text(HKEY_CURRENT_USER, &places.start, "FleetStrip"), Some(format!("\"{}\"", program.display())));
        // Gone, but for what is not its own.
        std::fs::write(folder.join("mine.txt"), "x").unwrap();
        places.uninstall(None).unwrap();
        assert!(!program.exists() && folder.join("mine.txt").is_file() && !places.shortcut.exists() && root.join("settings").is_dir());
        assert!(!starts(&places.start, &places.start_allowed) && places.installed().is_none());
        // The settings as well, when asked to.
        std::fs::remove_file(folder.join("mine.txt")).unwrap();
        places.install(&from, &folder).unwrap();
        places.uninstall(Some(&root.join("settings"))).unwrap();
        assert!(!folder.exists() && !root.join("settings").exists());
        std::fs::remove_dir_all(&root).unwrap();
        // SAFETY: a valid name, of the test's own key.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(format!(r"Software\{id}")).as_ptr()) };
    }
}
