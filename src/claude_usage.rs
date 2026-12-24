//! How much of the Claude plan's limits is used, as Claude Code's own /usage
//! shows it: the 5-hour window, the week, and the week of single models.
//!
//! Claude Code keeps what it last heard from Anthropic in ~/.claude.json, under
//! "cachedUsageUtilization", and hears again each time /usage runs. FleetStrip
//! reads only that entry, and keeps it fresh by running `claude -p /usage` now
//! and then: Claude Code asks with its own sign-in, no model is called, and it
//! costs nothing against the limits. FleetStrip never reads the sign-in itself.
//! The entry's format is Claude Code's own and not documented, so what is not
//! understood is left out rather than guessed at.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// Which limit.
#[derive(Clone, Debug, PartialEq)]
pub enum Window {
    /// The 5-hour window.
    Session,
    /// The week, all models together.
    Week,
    /// The week of one model, by the name Claude Code gives it.
    WeekOf(String),
    /// A window of another length, in minutes, such as Codex's 30 days.
    Span(u32),
}

impl Window {
    pub fn seconds(&self) -> i64 {
        match self {
            Window::Session => 5 * 3600,
            Window::Span(minutes) => *minutes as i64 * 60,
            _ => 7 * 86_400,
        }
    }

    /// The window of this many minutes: the 5-hour window or the week if it is one of them.
    pub fn of_minutes(minutes: u32) -> Window {
        match minutes {
            300 => Window::Session,
            10_080 => Window::Week,
            m => Window::Span(m),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub window: Window,
    /// Percent used: 0 to 100, or more once past the limit.
    pub percent: f64,
    /// When the window starts again, in Unix seconds.
    pub resets_at: Option<i64>,
}

impl Limit {
    /// Whether the window has started again since it was read: nothing of it is used then.
    pub fn reset(&self, now: i64) -> bool {
        self.resets_at.is_some_and(|t| now >= t)
    }

    /// Percent used at `now`.
    pub fn used(&self, now: i64) -> f64 {
        if self.reset(now) { 0.0 } else { self.percent }
    }

    /// How much of the window has gone by at `now`, from 0 to 1.
    pub fn elapsed(&self, now: i64) -> Option<f64> {
        let end = self.resets_at.filter(|&t| now < t)?;
        let length = self.window.seconds();
        Some(((now - (end - length)) as f64 / length as f64).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Normal,
    Warning,
    Critical,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    /// The 5-hour window first, then the week, then the weeks of single models.
    pub limits: Vec<Limit>,
    /// When Claude Code heard it, in Unix milliseconds.
    pub fetched: i64,
    /// From these percents a limit is near, and nearly reached: Claude Code's own marks.
    pub warning: f64,
    pub critical: f64,
}

impl Usage {
    pub fn level(&self, percent: f64) -> Level {
        if percent >= self.critical {
            Level::Critical
        } else if percent >= self.warning {
            Level::Warning
        } else {
            Level::Normal
        }
    }

    /// The level of the limit nearest to being reached.
    pub fn worst(&self, now: i64) -> Level {
        self.limits.iter().map(|l| self.level(l.used(now))).max().unwrap_or(Level::Normal)
    }

    /// Reads Claude Code's settings file, as text.
    pub fn parse(json: &str) -> Option<Usage> {
        #[derive(serde::Deserialize)]
        struct Settings {
            #[serde(rename = "cachedUsageUtilization")]
            cached: Option<Value>,
        }
        let cached = serde_json::from_str::<Settings>(json).ok()?.cached?;
        let fetched = cached.get("fetchedAtMs")?.as_i64()?;
        let utilization = cached.get("utilization")?;
        let mut limits: Vec<Limit> =
            utilization.get("limits").and_then(Value::as_array).map(|a| a.iter().filter_map(limit).collect()).unwrap_or_default();
        if limits.is_empty() {
            limits = older_limits(utilization);
        }
        if limits.is_empty() {
            return None;
        }
        limits.sort_by_key(|l| match l.window {
            Window::Session => 0,
            Window::Week => 1,
            _ => 2,
        });
        let meter = |k: &str, or: f64| utilization.get("meter").and_then(|m| m.get(k)).and_then(Value::as_f64).unwrap_or(or);
        Some(Usage { limits, fetched, warning: meter("warning", 75.0), critical: meter("critical", 90.0) })
    }
}

/// One of the "limits" Claude Code lists, by kind.
fn limit(v: &Value) -> Option<Limit> {
    let window = match v.get("kind")?.as_str()? {
        "session" => Window::Session,
        "weekly_all" => Window::Week,
        "weekly_scoped" => {
            let scope = v.get("scope");
            let named = |k: &str| scope.and_then(|s| s.get(k)).and_then(|m| m.get("display_name")).and_then(Value::as_str);
            let name = named("model").or_else(|| named("surface")).or_else(|| v.get("scope_key").and_then(Value::as_str))?;
            Window::WeekOf(name.to_string())
        }
        _ => return None,
    };
    let percent = v.get("percent_precise").and_then(Value::as_f64).or_else(|| v.get("percent").and_then(Value::as_f64))?;
    Some(Limit { window, percent, resets_at: v.get("resets_at").and_then(Value::as_str).and_then(parse_time) })
}

/// The windows of "utilization", for a Claude Code that lists no "limits".
fn older_limits(u: &Value) -> Vec<Limit> {
    let windows = [
        ("five_hour", Window::Session),
        ("seven_day", Window::Week),
        ("seven_day_opus", Window::WeekOf("Opus".into())),
        ("seven_day_sonnet", Window::WeekOf("Sonnet".into())),
    ];
    windows
        .into_iter()
        .filter_map(|(key, window)| {
            let w = u.get(key)?;
            let percent = w.get("utilization_precise").and_then(Value::as_f64).or_else(|| w.get("utilization").and_then(Value::as_f64))?;
            Some(Limit { window, percent, resets_at: w.get("resets_at").and_then(Value::as_str).and_then(parse_time) })
        })
        .collect()
}

/// An RFC 3339 time, such as 2026-12-19T04:30:00+00:00, in Unix seconds.
pub(crate) fn parse_time(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> { s.get(from..from + len)?.parse().ok() };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    // Fractions of a second, then the offset.
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    let offset = match b.get(i) {
        Some(b'Z' | b'z') => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let o = num(i + 1, 2)? * 3600 + num(i + 4, 2)? * 60;
            if sign == b'-' { -o } else { o }
        }
        _ => return None,
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss - offset)
}

/// Days from 1970-01-01 to a date of the Gregorian calendar.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Why there is no usage to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The agent's program was not found.
    NotFound,
    /// Claude Code is not signed in.
    SignedOut,
    /// Signed in another way than with a Claude plan, such as with an API key: there are no limits to show.
    NoPlan,
    /// It did not finish well.
    Failed,
}

/// What the widget shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub usage: Option<Usage>,
    pub problem: Option<Problem>,
}

/// Where Claude Code keeps its settings: in CLAUDE_CONFIG_DIR if that is set, else in the home folder.
pub(crate) fn settings_path() -> Option<PathBuf> {
    match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => Some(PathBuf::from(d).join(".claude.json")),
        None => Some(crate::config::home()?.join(".claude.json")),
    }
}

/// How often the file is looked at, and how often Claude Code is asked: while
/// sessions here work, and when none did since it was last asked.
const LOOK: Duration = Duration::from_secs(5);
const BUSY: Duration = Duration::from_secs(5 * 60);
const QUIET: Duration = Duration::from_secs(60 * 60);
/// Longer than this, the program is stopped.
const PATIENCE: Duration = Duration::from_secs(60);

/// Reads the usage when Claude Code's file changes, and asks Claude Code to
/// hear again when what it has is old.
pub struct Watcher {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    looked: Option<Instant>,
    reading: Reading,
    /// The `claude` running, what it was asked and when.
    child: Option<(Child, Instant, Asked)>,
    asked: Option<Instant>,
    claude: Option<PathBuf>,
    /// The process id of the last `claude` started here, so its session is not listed.
    pid: Option<i32>,
    /// Whether a session here worked since Claude Code was last asked.
    worked: bool,
}

impl Default for Watcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Watcher {
    pub fn new() -> Self {
        Self {
            path: settings_path(),
            modified: None,
            looked: None,
            reading: Reading::default(),
            child: None,
            asked: None,
            claude: None,
            pid: None,
            worked: false,
        }
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// The `claude` this started last, which is not one of the user's sessions.
    pub fn own_pid(&self) -> Option<i32> {
        self.pid
    }

    /// Reads the file again if it changed.
    pub fn look(&mut self) {
        let Some(path) = &self.path else { return };
        self.looked = Some(Instant::now());
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if modified.is_some() && modified == self.modified {
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            self.modified = None;
            return;
        };
        self.modified = modified;
        if let Some(usage) = Usage::parse(&text) {
            // Heard anew, by FleetStrip or by Claude Code itself: whatever was wrong is not any more.
            if self.reading.usage.as_ref().is_some_and(|u| usage.fetched > u.fetched) {
                self.reading.problem = None;
            }
            self.reading.usage = Some(usage);
        }
    }

    /// Called each second. `wanted`: a widget shows the usage. `working`: a
    /// session here works now. `sessions`: their process ids, to find `claude` by.
    pub fn tick(&mut self, wanted: bool, working: bool, sessions: &[i32]) {
        self.reap();
        if !wanted {
            return;
        }
        self.worked |= working;
        if self.looked.is_none_or(|t| t.elapsed() >= LOOK) {
            self.look();
        }
        if self.child.is_some() {
            return;
        }
        let every = if self.worked { BUSY } else { QUIET };
        let heard = self.reading.usage.as_ref().map(|u| crate::claude::now_ms() - u.fetched);
        let old = heard.is_none_or(|ms| ms >= every.as_millis() as i64);
        if old && self.asked.is_none_or(|t| t.elapsed() >= every) {
            self.ask(sessions);
        }
    }

    /// Runs `claude -p /usage`, which has Claude Code hear the usage again and
    /// write it to its file. It saves no session and runs none of the user's hooks.
    fn ask(&mut self, sessions: &[i32]) {
        self.asked = Some(Instant::now());
        self.worked = false;
        self.claude = find_claude(sessions);
        if self.claude.is_none() {
            self.reading.problem = Some(Problem::NotFound);
            return;
        }
        let args = ["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--settings", r#"{"disableAllHooks":true}"#];
        self.start(&args, Asked::Usage);
    }

    fn start(&mut self, args: &[&str], asked: Asked) {
        let Some(claude) = &self.claude else { return };
        // In a folder of FleetStrip's own: Claude Code reads a project's settings from where it runs.
        let dir = crate::config::dir().filter(|d| std::fs::create_dir_all(d).is_ok()).unwrap_or_else(std::env::temp_dir);
        let mut command = crate::platform::command(claude);
        // Claude Code finds its sign-in in the keychain by the user's name.
        if std::env::var_os("USER").is_none_or(|u| u.is_empty()) {
            if let Some(name) = user_name() {
                command.env("USER", &name).env("LOGNAME", &name);
            }
        }
        let out = if asked == Asked::SignIn { Stdio::piped() } else { Stdio::null() };
        match command.args(args).current_dir(dir).stdin(Stdio::null()).stdout(out).stderr(Stdio::null()).spawn() {
            Ok(child) => {
                self.pid = Some(child.id() as i32);
                self.child = Some((child, Instant::now(), asked));
            }
            Err(e) => {
                eprintln!("FleetStrip: cannot run {}: {e}", claude.display());
                self.reading.problem = Some(Problem::Failed);
            }
        }
    }

    /// Ends a finished or stuck `claude`, and reads what it wrote. When
    /// `/usage` brought nothing new, asks Claude Code whether it is signed in.
    fn reap(&mut self) {
        let Some((child, started, asked)) = &mut self.child else { return };
        let asked = *asked;
        let ok = match child.try_wait() {
            Ok(Some(status)) => status.success(),
            Ok(None) if started.elapsed() < PATIENCE => return,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                false
            }
        };
        let Some((mut child, _, _)) = self.child.take() else { return };
        match asked {
            Asked::Usage => {
                self.look();
                // Whether it heard anything shows in the file's time of hearing.
                let fresh = self.reading.usage.as_ref().is_some_and(|u| crate::claude::now_ms() - u.fetched < 2 * PATIENCE.as_millis() as i64);
                if fresh {
                    self.reading.problem = None;
                } else {
                    self.start(&["auth", "status", "--json"], Asked::SignIn);
                }
            }
            Asked::SignIn => {
                let mut text = String::new();
                if let Some(out) = child.stdout.as_mut() {
                    let _ = std::io::Read::read_to_string(out, &mut text);
                }
                self.reading.problem = Some(sign_in(ok, &text));
                eprintln!("FleetStrip: claude -p /usage did not bring the plan's usage ({:?})", self.reading.problem);
            }
        }
    }
}

/// What a `claude` started here was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// `-p /usage`: to hear the usage again.
    Usage,
    /// `auth status`: whether it is signed in, and how.
    SignIn,
}

/// Why `/usage` brought nothing, from what `claude auth status --json` said
/// and whether it ended well. Only whether and how it is signed in is read.
fn sign_in(ok: bool, json: &str) -> Problem {
    let status: Option<Value> = serde_json::from_str(json).ok();
    let field = |k: &str| status.as_ref().and_then(|s| s.get(k));
    match (field("loggedIn").and_then(Value::as_bool), field("authMethod").and_then(Value::as_str)) {
        (Some(false), _) => Problem::SignedOut,
        (Some(true), Some(method)) if method != "claude.ai" => Problem::NoPlan,
        (None, _) if !ok => Problem::SignedOut,
        _ => Problem::Failed,
    }
}

/// What the program is called; by npm it is a script on Windows.
const PROGRAMS: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };

/// Claude Code's program: where its installers put it, then on the PATH, then
/// whatever a running session runs (such as the one inside the VS Code
/// extension). Only a program named claude: a session run by Node is not.
fn find_claude(sessions: &[i32]) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = crate::config::home() {
        candidates.push(home.join(".local/bin").join(PROGRAMS[0]));
        candidates.push(home.join(".claude/local/claude"));
    }
    candidates.push("/opt/homebrew/bin/claude".into());
    candidates.push("/usr/local/bin/claude".into());
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).flat_map(|d| PROGRAMS.iter().map(move |p| d.join(p)).collect::<Vec<_>>()));
    }
    if let Some(roaming) = std::env::var_os("APPDATA").filter(|_| cfg!(windows)) {
        candidates.push(PathBuf::from(roaming).join("npm").join("claude.cmd"));
    }
    candidates.extend(sessions.iter().filter_map(|&pid| crate::platform::program_path(pid)));
    candidates.into_iter().find(|p| p.file_name().is_some_and(|n| PROGRAMS.iter().any(|p| n.eq_ignore_ascii_case(p))) && runnable(p))
}

/// The name of the user this runs as, from the system's user database.
#[cfg(unix)]
pub(crate) fn user_name() -> Option<String> {
    // SAFETY: getpwuid returns a pointer into static storage, or null; it is read at once.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_name.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr((*pw).pw_name).to_str().ok().map(str::to_string)
    }
}

#[cfg(not(unix))]
pub(crate) fn user_name() -> Option<String> {
    None
}

pub(crate) fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    m.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"{
        "numStartups": 3,
        "oauthAccount": {"emailAddress": "not read"},
        "cachedUsageUtilization": {
            "fetchedAtMs": 1797644925481,
            "accountUuid": "not read",
            "utilization": {
                "five_hour": {"utilization": 11, "utilization_precise": 10.9, "resets_at": "2026-12-19T04:30:00+00:00"},
                "seven_day": {"utilization": 22, "utilization_precise": 22, "resets_at": "2026-12-23T05:00:00+00:00"},
                "seven_day_opus": null,
                "limits": [
                    {"kind": "weekly_all", "group": "weekly", "percent": 22, "resets_at": "2026-12-23T05:00:00+00:00", "percent_precise": 22},
                    {"kind": "session", "group": "session", "percent": 11, "resets_at": "2026-12-19T04:30:00+00:00", "percent_precise": 10.9},
                    {"kind": "weekly_scoped", "percent": 0, "resets_at": "2026-12-23T05:00:00+00:00",
                     "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}, "scope_key": "fable"},
                    {"kind": "something_new", "percent": 50}
                ],
                "meter": {"show_from": 70, "warning": 80, "critical": 90}
            }
        }
    }"#;

    #[test]
    fn reads_the_limits_claude_code_lists() {
        let u = Usage::parse(ENTRY).unwrap();
        assert_eq!(u.fetched, 1797644925481);
        let windows: Vec<_> = u.limits.iter().map(|l| l.window.clone()).collect();
        assert_eq!(windows, [Window::Session, Window::Week, Window::WeekOf("Fable".into())]);
        assert_eq!(u.limits[0].percent, 10.9);
        assert_eq!(u.limits[0].resets_at, Some(1797654600));
        assert_eq!((u.warning, u.critical), (80.0, 90.0));
    }

    #[test]
    fn reads_older_entries_without_a_list() {
        let older = ENTRY.replace(r#""limits""#, r#""limits_unused""#);
        let u = Usage::parse(&older).unwrap();
        assert_eq!(u.limits.len(), 2);
        assert_eq!((u.limits[1].window.clone(), u.limits[1].percent), (Window::Week, 22.0));
    }

    #[test]
    fn nothing_without_an_entry() {
        assert_eq!(Usage::parse(r#"{"numStartups": 3}"#), None);
        assert_eq!(Usage::parse("not json"), None);
    }

    #[test]
    fn a_window_that_ended_is_empty() {
        let l = Limit { window: Window::Session, percent: 40.0, resets_at: Some(10 * 3600) };
        assert_eq!(l.used(9 * 3600), 40.0);
        assert_eq!(l.elapsed(9 * 3600), Some(0.8));
        assert_eq!(l.used(10 * 3600), 0.0);
        assert_eq!(l.elapsed(10 * 3600), None);
    }

    #[test]
    fn levels_follow_claude_codes_marks() {
        let u = Usage::parse(ENTRY).unwrap();
        assert_eq!(u.level(79.0), Level::Normal);
        assert_eq!(u.level(80.0), Level::Warning);
        assert_eq!(u.level(95.0), Level::Critical);
        assert_eq!(u.worst(0), Level::Normal);
    }

    #[test]
    fn sign_in_says_why_there_is_nothing() {
        let out = r#"{"loggedIn": false, "authMethod": "none", "apiProvider": "firstParty"}"#;
        assert_eq!(sign_in(false, out), Problem::SignedOut);
        assert_eq!(sign_in(true, r#"{"loggedIn": true, "authMethod": "api_key"}"#), Problem::NoPlan);
        assert_eq!(sign_in(true, r#"{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "max"}"#), Problem::Failed);
        assert_eq!(sign_in(false, ""), Problem::SignedOut);
        assert_eq!(sign_in(true, "not json"), Problem::Failed);
    }

    #[test]
    fn times_are_read_with_their_offset() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-19T04:30:00+00:00"), Some(1797654600));
        assert_eq!(parse_time("2026-12-18T22:30:00-06:00"), Some(1797654600));
        assert_eq!(parse_time("2026-12-19T04:30:00.123456Z"), Some(1797654600));
        assert_eq!(parse_time("2024-02-29T12:00:00Z"), Some(1709208000));
        assert_eq!(parse_time("tomorrow"), None);
        assert_eq!(parse_time("2026-12-19T04:30:00"), None);
    }
}
