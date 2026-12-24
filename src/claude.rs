//! Claude Code sessions running on this Mac, as Claude Code itself lists them
//! in ~/.claude/sessions: one small JSON file per session with its name, its
//! folder, where it runs and whether it is working. Only those files are read,
//! never a conversation. Their format is Claude Code's own and not documented,
//! so a file that is not understood is left out rather than guessed at.
//!
//! A session that goes from working to idle has replied: it is marked as
//! waiting for the user until they write to it again or dismiss it, or for
//! half an hour, after which the reply is no longer new; for five minutes at
//! most while another session of the same folder works, as when the user
//! took up one of two that replied there.

use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a session runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    VsCode,
    Terminal,
    Desktop,
    JetBrains,
    /// The Codex app.
    CodexApp,
    /// Something else, by the name its agent gives it.
    Other(String),
}

impl Source {
    fn from_entrypoint(e: &str) -> Source {
        match e {
            "cli" => Source::Terminal,
            e if e.contains("vscode") => Source::VsCode,
            e if e.contains("desktop") => Source::Desktop,
            e if e.contains("jetbrains") => Source::JetBrains,
            e => Source::Other(e.to_string()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Replied, and not looked at since.
    Replied,
    Working,
    Idle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub pid: i32,
    pub name: String,
    pub cwd: String,
    pub source: Source,
    pub state: State,
    /// When the session started working or went idle, in Unix milliseconds.
    pub since: i64,
}

impl Session {
    /// The last part of its folder.
    pub fn folder(&self) -> &str {
        self.cwd.trim_end_matches('/').rsplit('/').next().unwrap_or(&self.cwd)
    }
}

/// One of Claude Code's session files, as far as it is used here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    pid: i32,
    session_id: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    entrypoint: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    status_updated_at: Option<i64>,
    #[serde(default)]
    started_at: Option<i64>,
}

impl Entry {
    fn seen(&self) -> Seen {
        let name = self.name.clone().filter(|n| !n.trim().is_empty());
        Seen {
            id: self.session_id.clone(),
            pid: self.pid,
            name,
            cwd: self.cwd.clone(),
            source: Source::from_entrypoint(self.entrypoint.as_deref().unwrap_or("")),
            busy: self.status.as_deref() == Some("busy"),
            changed: self.status_updated_at,
            started: self.started_at,
        }
    }
}

/// A session as one reading finds it, whichever agent it is of.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: String,
    /// Its process, or 0 if it has none of its own.
    pub pid: i32,
    /// Its name, if it has one; else it goes by its folder.
    pub name: Option<String>,
    pub cwd: String,
    pub source: Source,
    pub busy: bool,
    /// When it started or stopped working last, and when it started, in Unix milliseconds.
    pub changed: Option<i64>,
    pub started: Option<i64>,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    #[cfg(unix)]
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe {
        libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    crate::platform::process_runs(pid)
}

/// Where Claude Code keeps its session files: in CLAUDE_CONFIG_DIR if that is
/// set, else in ~/.claude.
fn sessions_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => crate::config::home()?.join(".claude"),
    };
    Some(base.join("sessions"))
}

/// Brings the app a session runs in to the front: for an editor, the window
/// with the session's folder.
pub fn bring_forward(s: &Session) {
    let Some(app) = crate::platform::host_app(s.pid) else { return };
    let mut open = std::process::Command::new("/usr/bin/open");
    open.arg("-a").arg(&app);
    if matches!(s.source, Source::VsCode | Source::JetBrains) && !s.cwd.is_empty() {
        open.arg(&s.cwd);
    }
    std::thread::spawn(move || {
        if let Err(e) = open.status() {
            eprintln!("FleetStrip: cannot bring {} forward: {e}", app.display());
        }
    });
}

/// How long a reply stays new, in milliseconds.
const NEW_FOR: i64 = 30 * 60 * 1000;
/// How long while another session of the same folder works: the user is at
/// work there, and has likely seen it.
const NEW_BESIDE_WORK: i64 = 5 * 60 * 1000;

/// A session's folder, to tell those of the same project.
fn project(cwd: &str) -> &str {
    cwd.trim_end_matches('/')
}

/// Follows the sessions from one reading of their files to the next.
pub struct Tracker {
    dir: Option<PathBuf>,
    /// Each file's modification time and what it said, so unchanged files are not read again.
    files: HashMap<PathBuf, (Option<SystemTime>, Option<Entry>)>,
    /// By session id: whether it was working at the last reading, and when
    /// its unread reply came, in Unix milliseconds, if it has one.
    known: HashMap<String, (bool, Option<i64>)>,
    sessions: Vec<Session>,
    /// A `claude` FleetStrip runs itself, which is not one of the user's sessions.
    own: Option<i32>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self::at(sessions_dir())
    }

    pub(crate) fn at(dir: Option<PathBuf>) -> Self {
        Self { dir, files: HashMap::new(), known: HashMap::new(), sessions: Vec::new(), own: None }
    }

    /// Leaves out the session of this process: one FleetStrip runs itself.
    pub fn leave_out(&mut self, pid: Option<i32>) {
        self.own = pid;
    }

    /// The sessions now: replies first, newest first; then those working; then the rest.
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    /// Reads the session files again. Returns the sessions that replied since the last reading.
    pub fn poll(&mut self) -> Vec<Session> {
        let Some(dir) = &self.dir else { return Vec::new() };
        let mut seen = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let path = e.path();
                // Only the session descriptions; the other files there are not ours to read.
                if path.extension().and_then(|x| x.to_str()) != Some("json") {
                    continue;
                }
                let modified = e.metadata().and_then(|m| m.modified()).ok();
                let fresh = !matches!(self.files.get(&path), Some((m, _)) if *m == modified && modified.is_some());
                if fresh {
                    let entry = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Entry>(&b).ok());
                    self.files.insert(path.clone(), (modified, entry));
                }
                seen.push(path);
            }
        }
        self.files.retain(|p, _| seen.contains(p));
        let files = std::mem::take(&mut self.files);
        let seen: Vec<Seen> = files
            .values()
            .filter_map(|(_, e)| e.as_ref())
            .filter(|e| e.kind.as_deref().is_none_or(|k| k == "interactive") && Some(e.pid) != self.own && alive(e.pid))
            .map(Entry::seen)
            .collect();
        let replied = self.update(now_ms(), seen);
        self.files = files;
        replied
    }

    /// Takes the sessions as a reading at `now` found them. Returns those that replied since the last.
    pub(crate) fn update(&mut self, now: i64, seen: Vec<Seen>) -> Vec<Session> {
        let mut replied = Vec::new();
        let mut known = HashMap::new();
        let mut sessions = Vec::new();
        let working: Vec<String> = seen.iter().filter(|e| e.busy).map(|e| project(&e.cwd).to_string()).collect();
        for e in seen {
            let busy = e.busy;
            let new_for = if working.iter().any(|w| w == project(&e.cwd)) { NEW_BESIDE_WORK } else { NEW_FOR };
            let unread = match self.known.get(&e.id) {
                _ if busy => None,
                Some(&(_, Some(at))) => Some(at),
                // A reply: it was working and now is not.
                Some(&(true, None)) => Some(e.changed.unwrap_or(now)),
                // Not seen working: whatever it said before is not new.
                _ => None,
            }
            .filter(|at| now - at < new_for);
            known.insert(e.id.clone(), (busy, unread));
            let unread = unread.is_some();
            let folder = e.cwd.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
            let was_unread = self.known.get(&e.id).is_some_and(|k| k.1.is_some());
            let session = Session {
                id: e.id,
                pid: e.pid,
                name: e.name.unwrap_or(folder),
                cwd: e.cwd,
                source: e.source,
                state: if busy {
                    State::Working
                } else if unread {
                    State::Replied
                } else {
                    State::Idle
                },
                since: e.changed.or(e.started).unwrap_or(0),
            };
            if unread && !was_unread {
                replied.push(session.clone());
            }
            sessions.push(session);
        }
        sessions.sort_by(|a, b| {
            a.state.cmp(&b.state).then_with(|| match a.state {
                // Those working longest first; replies and the rest, newest first.
                State::Working => a.since.cmp(&b.since),
                _ => b.since.cmp(&a.since),
            })
        });
        self.known = known;
        self.sessions = sessions;
        replied
    }

    /// The user has seen this session's reply.
    pub fn dismiss(&mut self, id: &str) {
        if let Some(k) = self.known.get_mut(id) {
            k.1 = None;
        }
        for s in &mut self.sessions {
            if s.id == id && s.state == State::Replied {
                s.state = State::Idle;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time of the readings, a little after the entries' own times.
    const NOW: i64 = 10;

    fn entry(id: &str, status: &str, at: i64) -> Entry {
        Entry {
            pid: std::process::id() as i32,
            session_id: id.into(),
            cwd: format!("/Users/me/{id}"),
            name: Some(format!("Session {id}")),
            entrypoint: Some("claude-vscode".into()),
            kind: Some("interactive".into()),
            status: Some(status.into()),
            status_updated_at: Some(at),
            started_at: Some(0),
        }
    }

    #[test]
    fn a_reply_stays_new_five_minutes_at_most_while_its_folder_is_at_work() {
        let minute = 60_000;
        let at = |id: &str, folder: &str, status: &str| Entry { cwd: format!("/Users/me/{folder}/"), ..entry(id, status, 1) }.seen();
        let mut t = Tracker::at(None);
        t.update(NOW, vec![at("a", "app", "busy"), at("b", "app", "busy"), at("c", "site", "busy")]);
        // All three reply.
        t.update(2 * minute, vec![at("a", "app", "idle"), at("b", "app", "idle"), at("c", "site", "idle")]);
        let state = |t: &Tracker, id: &str| t.sessions().iter().find(|s| s.id == id).map(|s| s.state);
        // The user takes up a, three minutes on: b's reply, in the same folder, stays new for now…
        let readings = || vec![at("a", "app", "busy"), at("b", "app", "idle"), at("c", "site", "idle")];
        t.update(3 * minute, readings());
        assert_eq!(state(&t, "b"), Some(State::Replied));
        // …but not five minutes after it came, while a works; c's, in another folder, does.
        t.update(6 * minute, readings());
        assert_eq!((state(&t, "b"), state(&t, "c")), (Some(State::Idle), Some(State::Replied)));
        // Nor once a is done again.
        t.update(7 * minute, vec![at("a", "app", "idle"), at("b", "app", "idle"), at("c", "site", "idle")]);
        assert_eq!(state(&t, "b"), Some(State::Idle));
    }

    #[test]
    fn a_session_that_stops_working_has_replied() {
        let mut t = Tracker::at(None);
        // Idle when first seen: nothing new.
        assert!(t.update(NOW, vec![entry("a", "idle", 1).seen(), entry("b", "busy", 2).seen()]).is_empty());
        assert_eq!(t.sessions()[0].state, State::Working);
        // b finishes: one reply, shown first.
        let replied = t.update(NOW, vec![entry("a", "idle", 1).seen(), entry("b", "idle", 5).seen()]);
        assert_eq!(replied.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!((t.sessions()[0].id.as_str(), t.sessions()[0].state), ("b", State::Replied));
        // Still unread at the next reading, but not a new reply.
        assert!(t.update(NOW, vec![entry("a", "idle", 1).seen(), entry("b", "idle", 5).seen()]).is_empty());
        assert_eq!(t.sessions()[0].state, State::Replied);
        // Writing to it again clears it.
        t.update(NOW, vec![entry("a", "idle", 1).seen(), entry("b", "busy", 9).seen()]);
        assert_eq!(t.sessions()[0].state, State::Working);
    }

    #[test]
    fn a_dismissed_reply_is_read() {
        let mut t = Tracker::at(None);
        t.update(NOW, vec![entry("a", "busy", 1).seen()]);
        t.update(NOW, vec![entry("a", "idle", 2).seen()]);
        t.dismiss("a");
        assert_eq!(t.sessions()[0].state, State::Idle);
        assert!(t.update(NOW, vec![entry("a", "idle", 2).seen()]).is_empty());
        assert_eq!(t.sessions()[0].state, State::Idle);
    }

    #[test]
    fn a_reply_is_new_for_half_an_hour() {
        let mut t = Tracker::at(None);
        let at = 1_000_000;
        t.update(at, vec![entry("a", "busy", at - 60_000).seen()]);
        assert_eq!(t.update(at + 1, vec![entry("a", "idle", at).seen()]).len(), 1);
        assert_eq!(t.update(at + NEW_FOR - 1, vec![entry("a", "idle", at).seen()]).len(), 0);
        assert_eq!(t.sessions()[0].state, State::Replied);
        // Half an hour after it came, it is no longer new.
        t.update(at + NEW_FOR, vec![entry("a", "idle", at).seen()]);
        assert_eq!(t.sessions()[0].state, State::Idle);
        // A reply that came that long ago when first seen is not new at all.
        t.update(at, vec![entry("b", "busy", at - 60_000).seen()]);
        assert!(t.update(at + NEW_FOR + 5, vec![entry("b", "idle", at).seen()]).is_empty());
        assert_eq!(t.sessions()[0].state, State::Idle);
    }

    #[test]
    fn sources_and_folders() {
        assert_eq!(Source::from_entrypoint("cli"), Source::Terminal);
        assert_eq!(Source::from_entrypoint("claude-vscode"), Source::VsCode);
        assert_eq!(Source::from_entrypoint("claude-desktop"), Source::Desktop);
        assert_eq!(Source::from_entrypoint("sdk-py"), Source::Other("sdk-py".into()));
        let mut t = Tracker::at(None);
        let mut e = entry("x", "idle", 1);
        e.name = None;
        e.cwd = "/Users/me/api-server/".into();
        t.update(NOW, vec![e.seen()]);
        assert_eq!((t.sessions()[0].name.as_str(), t.sessions()[0].folder()), ("api-server", "api-server"));
    }

    #[test]
    fn session_files_are_read_from_their_folder() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pid = std::process::id();
        let file = |status: &str| {
            format!(r#"{{"pid":{pid},"sessionId":"s1","cwd":"/tmp/p","kind":"interactive","entrypoint":"cli","name":"n","status":"{status}","statusUpdatedAt":1}}"#)
        };
        std::fs::write(dir.join(format!("{pid}.json")), file("busy")).unwrap();
        std::fs::write(dir.join(format!("{pid}.abc.key")), "not ours").unwrap();
        // A session whose process is gone is left out.
        std::fs::write(dir.join("1.json"), r#"{"pid":999999,"sessionId":"gone","status":"busy"}"#).unwrap();
        let mut t = Tracker::at(Some(dir.clone()));
        t.poll();
        assert_eq!(t.sessions().len(), 1);
        assert_eq!((t.sessions()[0].source.clone(), t.sessions()[0].state), (Source::Terminal, State::Working));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
