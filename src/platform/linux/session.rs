//! One FleetStrip at a time, wherever it was started from. Started again on a
//! desktop, it hands that desktop over to the one running, such as the service
//! that has driven the panel since the machine started, which then shows its
//! menu and windows there; or it has that one open its settings.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// What tells a program which desktop it is on, and how text is typed there.
const DESKTOP: [&str; 9] =
    ["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "XDG_SESSION_ID", "GTK_IM_MODULE", "XMODIFIERS", "DESKTOP_STARTUP_ID"];
/// Set for the service, which goes on without a desktop once that is gone.
const SERVICE: &str = "FLEETSTRIP_SERVICE";
const NAME: &str = "fleetstrip";
/// How many times it is looked whether another FleetStrip runs, 20 ms apart.
const PATIENCE: u32 = 15;

/// What another FleetStrip asks of the one running.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// To move to the desktop these variables tell of, unless it is on one.
    Move(Vec<(String, String)>),
    /// The same, or to open its settings where it is: the user started it again.
    Show(Vec<(String, String)>),
    /// To stop.
    Quit,
}

impl Asked {
    /// One thing on each line, ended by an empty one.
    fn written(&self) -> String {
        match self {
            Self::Move(desktop) | Self::Show(desktop) => {
                let lines = desktop.iter().filter(|(_, v)| !v.contains('\n')).map(|(k, v)| format!("{k}={v}\n"));
                format!("{}\n{}\n", if matches!(self, Self::Show(_)) { "show" } else { "move" }, lines.collect::<String>())
            }
            Self::Quit => "quit\n\n".into(),
        }
    }

    fn read(lines: impl Iterator<Item = String>) -> Option<Self> {
        let mut lines = lines.take_while(|l| !l.is_empty());
        let what = lines.next()?;
        let desktop = || lines.filter_map(|l| l.split_once('=').filter(|(k, _)| DESKTOP.contains(k)).map(|(k, v)| (k.into(), v.into()))).collect();
        match what.as_str() {
            "move" => Some(Self::Move(desktop())),
            "show" => Some(Self::Show(desktop())),
            "quit" => Some(Self::Quit),
            _ => None,
        }
    }
}

/// The user's folder for what lasts as long as they are logged in.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_absolute() && d.is_dir())
}

fn socket(folder: &Path) -> PathBuf {
    folder.join("fleetstrip.sock")
}

/// The FleetStrip that runs, one at a time.
pub struct Running {
    /// Locked for as long as the program runs; none where there is no folder for it.
    lock: Option<File>,
    listener: Option<UnixListener>,
}

impl Running {
    /// Marks FleetStrip as running. None if another one is already.
    pub fn first() -> Option<Self> {
        match folder() {
            Some(folder) => Self::first_in(&folder),
            None => Some(Self { lock: None, listener: None }),
        }
    }

    fn first_in(folder: &Path) -> Option<Self> {
        let Ok(lock) = File::options().create(true).truncate(false).write(true).open(folder.join("fleetstrip.lock")) else {
            return Some(Self { lock: None, listener: None });
        };
        // SAFETY: a file that is open. The system lets go of the lock when the program ends, however it does.
        let locks = || unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        // A program just started by the one that has gone holds the lock for a moment, too.
        let free = (0..PATIENCE).any(|i| {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            locks()
        });
        if !free {
            return None;
        }
        // Left by one that did not get to its end.
        let _ = std::fs::remove_file(socket(folder));
        let listener = UnixListener::bind(socket(folder)).map_err(|e| eprintln!("FleetStrip: no other FleetStrip can speak to this one: {e}")).ok();
        Some(Self { lock: Some(lock), listener })
    }

    /// Calls `on_ask` with what other FleetStrips ask, on a thread of its own.
    pub fn listen(&mut self, on_ask: impl Fn(Asked) + Send + 'static) {
        let Some(listener) = self.listener.take() else { return };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let asked = Asked::read(BufReader::new(&stream).lines().map_while(Result::ok));
                if let Some(asked) = asked {
                    let _ = (&stream).write_all(b"ok\n");
                    on_ask(asked);
                }
            }
        });
    }

    /// Lets another FleetStrip take its place.
    fn give_up(self) {
        drop(self.lock);
    }
}

/// Asks the FleetStrip running. False if it does not answer.
pub fn ask(what: &Asked) -> bool {
    folder().is_some_and(|f| ask_in(&f, what))
}

/// Waits for the FleetStrip running to end. False if it takes longer than `patience`.
pub fn wait_for_end(patience: Duration) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < patience {
        // Marked as running for this moment only.
        if Running::first().is_some_and(|r| r.lock.is_some()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn ask_in(folder: &Path, what: &Asked) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket(folder)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut answer = String::new();
    stream.write_all(what.written().as_bytes()).is_ok() && BufReader::new(stream).read_line(&mut answer).is_ok() && answer == "ok\n"
}

/// The desktop this program was started on; None without one.
pub fn desktop() -> Option<Vec<(String, String)>> {
    let of = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    of("DISPLAY")?;
    Some(DESKTOP.iter().filter_map(|k| Some((k.to_string(), of(k)?))).collect())
}

/// Starts this program again in its own place, on the desktop given. Returns only if that fails.
pub fn move_to(running: Running, desktop: &[(String, String)]) {
    use std::os::unix::process::CommandExt;
    let Ok(program) = std::env::current_exe() else { return };
    running.give_up();
    let mut again = Command::new(program);
    for k in DESKTOP {
        again.env_remove(k);
    }
    again.envs(desktop.iter().map(|(k, v)| (k, v)));
    let e = again.exec();
    eprintln!("FleetStrip: cannot start again on the desktop: {e}");
}

/// Whether this is the service.
pub fn is_service() -> bool {
    std::env::var_os(SERVICE).is_some()
}

/// Whether FleetStrip is installed as a service of the user that runs this very program.
fn has_service() -> bool {
    let (Some(dir), Ok(program)) = (crate::config::dir(), std::env::current_exe()) else { return false };
    // The settings are in a folder beside systemd's.
    let unit = dir.with_file_name("systemd/user/fleetstrip.service");
    std::fs::read_to_string(unit).is_ok_and(|text| runs(&text, &program))
}

fn runs(unit: &str, program: &Path) -> bool {
    unit.lines().filter_map(|l| l.strip_prefix("ExecStart=")).any(|l| Path::new(l.trim().trim_matches('"')) == program)
}

/// Starts the service, where there is one, for the desktop to be handed over
/// to: started so, FleetStrip goes on when the user logs out. False if it does not run then.
pub fn start_service() -> bool {
    if is_service() || !has_service() {
        return false;
    }
    let started = Command::new("systemctl").args(["--user", "start", NAME]).status().is_ok_and(|s| s.success());
    // It listens once it is there.
    started && folder().is_some_and(|f| (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        UnixStream::connect(socket(&f)).is_ok()
    }))
}

/// The file that has desktops start FleetStrip once the user is logged in.
pub fn login_file() -> Option<PathBuf> {
    Some(crate::config::dir()?.with_file_name("autostart").join("fleetstrip.desktop"))
}

/// What that file says, to start this program.
pub fn login_entry(program: &Path) -> String {
    // In quotes these four are written with a backslash, and that itself is doubled in the file; a % is two.
    let quoted: String = program.display().to_string().chars().map(|c| match c {
        '"' | '`' | '$' => format!("\\\\{c}"),
        '\\' => "\\\\\\\\".into(),
        '%' => "%%".into(),
        c => c.to_string(),
    }).collect();
    format!("[Desktop Entry]\nType=Application\nName=FleetStrip\nExec=\"{quoted}\"\nIcon=fleetstrip\nTerminal=false\nX-GNOME-Autostart-enabled=true\n")
}

/// Whether such a file has the program started: desktops turn it off in the file itself.
pub fn starts_at_login(entry: &str) -> bool {
    let says = |line: &str| entry.lines().any(|l| l.replace(' ', "").eq_ignore_ascii_case(line));
    !says("Hidden=true") && !says("X-GNOME-Autostart-enabled=false")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn one_runs_at_a_time_and_hears_the_others() {
        let folder = std::env::temp_dir().join(format!("fleetstrip-session-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(!ask_in(&folder, &Asked::Quit));
        let mut one = Running::first_in(&folder).unwrap();
        assert!(Running::first_in(&folder).is_none());
        let (tx, rx) = channel();
        one.listen(move |a| tx.send(a).unwrap());
        let desktop = vec![("DISPLAY".to_string(), ":1".to_string()), ("XAUTHORITY".into(), "/run/a=b".into())];
        assert!(ask_in(&folder, &Asked::Show(desktop.clone())) && ask_in(&folder, &Asked::Quit));
        assert_eq!((rx.recv().unwrap(), rx.recv().unwrap()), (Asked::Show(desktop), Asked::Quit));
        one.give_up();
        assert!(Running::first_in(&folder).is_some());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_what_tells_of_a_desktop_is_taken_over() {
        let read = |s: &str| Asked::read(s.lines().map(String::from));
        assert_eq!(read("show\nDISPLAY=:0\nLD_PRELOAD=/tmp/x.so\n\nPATH=/\n"), Some(Asked::Show(vec![("DISPLAY".into(), ":0".into())])));
        assert_eq!((read("quit\n\n"), read("dance\n\n"), read("")), (Some(Asked::Quit), None, None));
    }

    #[test]
    fn the_service_is_known_by_the_program_it_runs() {
        let unit = "[Service]\nExecStart=\"/home/me/tools/fleet strip/fleetstrip\"\nRestart=on-failure\n";
        assert!(runs(unit, Path::new("/home/me/tools/fleet strip/fleetstrip")));
        assert!(!runs(unit, Path::new("/home/me/src/target/release/fleetstrip")));
    }

    #[test]
    fn desktops_turn_starting_at_login_off_in_the_file() {
        let entry = login_entry(Path::new("/home/me/50% $new/fleetstrip"));
        assert!(entry.contains("Exec=\"/home/me/50%% \\\\$new/fleetstrip\"\n"), "{entry}");
        assert!(starts_at_login(&entry));
        assert!(!starts_at_login(&entry.replace("enabled=true", "enabled=false")));
        assert!(!starts_at_login(&format!("{entry}Hidden = true\n")));
    }
}
