//! Codex threads on this Mac, as Codex itself keeps them: a row per thread in
//! its state database (~/.codex/state_5.sqlite) with the thread's name, folder
//! and where it runs, and a file per thread recording what happened in it.
//! The database is read with the system's sqlite3, read-only. Of a thread's
//! file only the lines that say a task started or ended are taken, and of
//! those only what kind they are and when; nothing of what was said is kept.
//! Both formats are Codex's own and not documented, so what is not understood
//! is left out rather than guessed at.
//!
//! A thread whose task ends has replied, as a Claude Code session does.

use crate::claude::{Seen, Session, Source, Tracker};
use memchr::memmem::Finder;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Threads used within this long are listed.
const RECENT_MS: i64 = 24 * 3600 * 1000;
/// A task with nothing written for this long has ended without saying so: Codex stopped.
const SILENT_MS: i64 = 30 * 60 * 1000;
/// How often the database is looked at, at most; and at least, so threads leave the list in time.
const LOOK: Duration = Duration::from_secs(2);
const LOOK_ANYWAY: Duration = Duration::from_secs(60);
/// Where Codex keeps its files: in CODEX_HOME if that is set, else in ~/.codex.
pub fn home() -> Option<PathBuf> {
    match std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()) {
        Some(d) => Some(PathBuf::from(d)),
        None => Some(crate::config::home()?.join(".codex")),
    }
}

/// The newest state database in `home`: state_5.sqlite, or one of a later Codex.
fn database(home: &Path) -> Option<PathBuf> {
    std::fs::read_dir(home)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let n: u32 = name.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((n, e.path()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

/// A thread's row, as far as it is used here.
#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Row {
    id: String,
    rollout_path: String,
    updated_at_ms: i64,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    source: String,
    #[serde(default)]
    originator: Option<String>,
}

impl Row {
    /// Whether the user works in it: not a subagent's, nor one run by a script.
    fn interactive(&self) -> bool {
        let s = self.source.to_ascii_lowercase();
        !matches!(s.as_str(), "exec" | "mcp" | "unknown") && !s.contains("subagent") && !s.contains("sub_agent")
    }

    fn where_it_runs(&self) -> Source {
        let originator = self.originator.as_deref().unwrap_or("").to_ascii_lowercase();
        match self.source.as_str() {
            "cli" => Source::Terminal,
            _ if originator.contains("desktop") => Source::CodexApp,
            "vscode" if originator.contains("vscode") => Source::VsCode,
            "vscode" => Source::CodexApp,
            s => match serde_json::from_str::<serde_json::Value>(s).ok().and_then(|v| v.get("custom")?.as_str().map(str::to_string)) {
                Some(custom) => Source::Other(custom),
                None => Source::Other(s.to_string()),
            },
        }
    }
}

/// The threads used since `since` (Unix milliseconds), newest first.
fn query(since: i64) -> String {
    format!(
        "select id, rollout_path, updated_at_ms, cwd, name, source, originator from threads \
         where archived = 0 and attached_thread_parent_id is null and preview <> '' and updated_at_ms >= {since} \
         order by updated_at_ms desc limit 40"
    )
}

/// Runs a query with the library that comes with Windows. None if it cannot.
#[cfg(windows)]
fn read_rows(db: &Path, since: i64) -> Option<Vec<Row>> {
    let rows = crate::platform::windows::sqlite::rows(db, &query(since))?;
    let row = |values: Vec<Option<String>>| {
        // As `query` names them.
        let [id, rollout_path, updated, cwd, name, source, originator] = <[Option<String>; 7]>::try_from(values).ok()?;
        Some(Row { id: id?, rollout_path: rollout_path?, updated_at_ms: updated?.parse().ok()?, cwd: cwd.unwrap_or_default(), name, source: source.unwrap_or_default(), originator })
    };
    Some(rows.into_iter().filter_map(row).collect())
}

/// Runs a query with the system's sqlite3, read-only. None if it cannot.
#[cfg(not(windows))]
fn read_rows(db: &Path, since: i64) -> Option<Vec<Row>> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    /// Longer than this, sqlite3 is stopped.
    const PATIENCE: Duration = Duration::from_secs(5);
    let mut child = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(db)
        .arg(query(since))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = Vec::new();
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let started = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = reader.join().ok()?;
    if !ok {
        return None;
    }
    // No rows: sqlite3 writes nothing at all.
    if out.iter().all(u8::is_ascii_whitespace) {
        return Some(Vec::new());
    }
    serde_json::from_slice(&out).ok()
}

/// What a thread's file says so far.
#[derive(Clone, Debug, Default, PartialEq)]
struct Story {
    /// Bytes read of it, and when it was last written, in Unix milliseconds.
    read: u64,
    written: i64,
    busy: bool,
    /// When its last task started or ended, and when its first started, in Unix milliseconds.
    changed: Option<i64>,
    started: Option<i64>,
}

// What is read of a line of a thread's file.
#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
}

/// The lines that may say a task started or ended; the rest are not looked at.
struct Marks {
    task: Finder<'static>,
    aborted: Finder<'static>,
}

impl Marks {
    fn new() -> Self {
        Self { task: Finder::new(br#""task_"#), aborted: Finder::new(br#""turn_aborted""#) }
    }

    fn may_say(&self, line: &[u8]) -> bool {
        self.task.find(line).is_some() || self.aborted.find(line).is_some()
    }
}

impl Story {
    /// Reads what was written to `path` since the last time.
    fn follow(&mut self, path: &Path, marks: &Marks) {
        let Ok(meta) = std::fs::metadata(path) else { return };
        self.written = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        if meta.len() < self.read {
            // Written anew: read again from the start.
            *self = Story { written: self.written, ..Story::default() };
        }
        if meta.len() == self.read {
            return;
        }
        let Ok(mut file) = std::fs::File::open(path) else { return };
        if file.seek(SeekFrom::Start(self.read)).is_err() {
            return;
        }
        let mut reader = BufReader::with_capacity(1 << 16, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(n) if n > 0 && line.ends_with(b"\n") => self.read += n as u64,
                // The end, or a line still being written: read again next time.
                _ => return,
            }
            if marks.may_say(&line) {
                self.take(&line);
            }
        }
    }

    fn take(&mut self, line: &[u8]) {
        let Ok(l) = serde_json::from_slice::<Line>(line) else { return };
        if l.kind.as_deref() != Some("event_msg") {
            return;
        }
        let at = l.timestamp.as_deref().and_then(crate::claude_usage::parse_time).map(|s| s * 1000);
        match l.payload.and_then(|p| p.kind).as_deref() {
            Some("task_started") => {
                self.busy = true;
                self.changed = at.or(self.changed);
                self.started = self.started.or(at);
            }
            Some("task_complete" | "turn_aborted") => {
                self.busy = false;
                self.changed = at.or(self.changed);
            }
            _ => {}
        }
    }

    fn busy(&self, now: i64) -> bool {
        self.busy && now - self.written < SILENT_MS
    }
}

/// Follows Codex's threads from one reading to the next.
pub struct Threads {
    db: Option<PathBuf>,
    /// The database's and its log's times of writing at the last look.
    db_written: (Option<SystemTime>, Option<SystemTime>),
    looked: Option<Instant>,
    rows: Vec<Row>,
    stories: HashMap<String, Story>,
    marks: Marks,
    tracker: Tracker,
}

impl Default for Threads {
    fn default() -> Self {
        Self::new()
    }
}

impl Threads {
    pub fn new() -> Self {
        Self {
            db: home().as_deref().and_then(database),
            db_written: (None, None),
            looked: None,
            rows: Vec::new(),
            stories: HashMap::new(),
            marks: Marks::new(),
            tracker: Tracker::at(None),
        }
    }

    /// The threads now: replies first, newest first; then those working; then the rest.
    pub fn sessions(&self) -> &[Session] {
        self.tracker.sessions()
    }

    /// The user has seen this thread's reply.
    pub fn dismiss(&mut self, id: &str) {
        self.tracker.dismiss(id);
    }

    /// Reads the threads again. Returns those that replied since the last reading.
    pub fn poll(&mut self) -> Vec<Session> {
        let now = crate::claude::now_ms();
        if self.db.is_none() && self.looked.is_none_or(|t| t.elapsed() >= LOOK_ANYWAY) {
            // Codex may have been set up since.
            self.db = home().as_deref().and_then(database);
        }
        self.look(now);
        let mut seen = Vec::new();
        for row in &self.rows {
            let story = self.stories.entry(row.id.clone()).or_default();
            story.follow(Path::new(&row.rollout_path), &self.marks);
            seen.push(Seen {
                id: row.id.clone(),
                pid: 0,
                name: row.name.clone().filter(|n| !n.trim().is_empty()),
                cwd: row.cwd.clone(),
                source: row.where_it_runs(),
                busy: story.busy(now),
                changed: story.changed,
                started: story.started.or(Some(row.updated_at_ms)),
            });
        }
        self.stories.retain(|id, _| self.rows.iter().any(|r| &r.id == id));
        self.tracker.update(now, seen)
    }

    /// Reads the database again if it was written to since the last look.
    fn look(&mut self, now: i64) {
        let Some(db) = &self.db else { return };
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        let written = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut log = db.clone().into_os_string();
        log.push("-wal");
        let times = (written(db), written(Path::new(&log)));
        let due = self.looked.is_none_or(|t| t.elapsed() >= LOOK_ANYWAY);
        if times == self.db_written && !due {
            return;
        }
        self.looked = Some(Instant::now());
        if let Some(rows) = read_rows(db, now - RECENT_MS) {
            self.rows = rows.into_iter().filter(Row::interactive).collect();
            self.db_written = times;
        }
    }
}

/// Brings the Codex app to the front, at the thread.
pub fn bring_forward(s: &Session) {
    let id: String = s.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    crate::platform::open_address(&format!("codex://threads/{id}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, source: &str, originator: &str) -> Row {
        Row {
            id: id.into(),
            rollout_path: String::new(),
            updated_at_ms: 0,
            cwd: "/Users/me/app".into(),
            name: None,
            source: source.into(),
            originator: Some(originator.into()),
        }
    }

    #[test]
    fn threads_say_where_they_run() {
        assert_eq!(row("a", "vscode", "Codex Desktop").where_it_runs(), Source::CodexApp);
        assert_eq!(row("a", "vscode", "codex_vscode").where_it_runs(), Source::VsCode);
        assert_eq!(row("a", "cli", "codex_cli_rs").where_it_runs(), Source::Terminal);
        assert_eq!(row("a", r#"{"custom":"chatgpt"}"#, "").where_it_runs(), Source::Other("chatgpt".into()));
        assert!(row("a", "cli", "").interactive());
        assert!(!row("a", "exec", "").interactive());
        assert!(!row("a", r#"{"subagent":"review"}"#, "").interactive());
    }

    fn event(at: &str, kind: &str) -> String {
        format!(r#"{{"timestamp":"{at}","type":"event_msg","payload":{{"type":"{kind}","last_agent_message":"\"task_started\" is not read"}}}}"#)
    }

    #[test]
    fn a_threads_file_says_when_it_works() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-codex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rollout.jsonl");
        let head = r#"{"timestamp":"2026-12-20T02:10:39.445Z","type":"session_meta","payload":{"id":"t"}}"#;
        let started = event("2026-12-20T02:10:39.609Z", "task_started");
        let said = r#"{"timestamp":"2026-12-20T02:10:40.000Z","type":"response_item","payload":{"type":"message","content":"task_complete"}}"#;
        std::fs::write(&path, format!("{head}\n{started}\n{said}\n")).unwrap();
        let (marks, mut story) = (Marks::new(), Story::default());
        story.follow(&path, &marks);
        let now = crate::claude::now_ms();
        assert!(story.busy(now));
        assert_eq!(story.started, Some(1_797_732_639_000));
        // The task ends, in a line written in two goes.
        let done = event("2026-12-20T02:10:47.503Z", "task_complete");
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut f, done[..30].as_bytes()).unwrap();
        story.follow(&path, &marks);
        assert!(story.busy(now));
        std::io::Write::write_all(&mut f, format!("{}\n", &done[30..]).as_bytes()).unwrap();
        story.follow(&path, &marks);
        assert!(!story.busy(now));
        assert_eq!(story.changed, Some(1_797_732_647_000));
        // A task long silent has ended.
        story.busy = true;
        assert!(!story.busy(story.written + SILENT_MS));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_are_read_from_the_database() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-codex-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("state_5.sqlite");
        let statements = [
            "create table threads (id text, rollout_path text, updated_at_ms integer, cwd text, name text, source text, \
             originator text, archived integer, attached_thread_parent_id text, preview text, title text);",
            "insert into threads values ('a', '/r/a.jsonl', 2000, '/Users/me/app', 'Fix the build', 'vscode', 'Codex Desktop', 0, null, 'p', 'secret');",
            "insert into threads values ('b', '/r/b.jsonl', 10, '/x', null, 'cli', null, 0, null, 'p', '');",
            "insert into threads values ('c', '/r/c.jsonl', 3000, '/x', null, 'cli', null, 1, null, 'p', '');",
        ];
        #[cfg(windows)]
        let made = crate::platform::windows::sqlite::change(&db, &statements);
        #[cfg(not(windows))]
        let made = std::process::Command::new("/usr/bin/sqlite3").arg(&db).arg(statements.concat()).status().is_ok_and(|s| s.success());
        if !made {
            assert!(!cfg!(windows), "Windows has SQLite");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        assert_eq!(database(&dir), Some(db.clone()));
        let rows = read_rows(&db, 1000).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].name.as_deref()), ("a", Some("Fix the build")));
        assert_eq!((rows[0].updated_at_ms, rows[0].cwd.as_str(), rows[0].originator.as_deref()), (2000, "/Users/me/app", Some("Codex Desktop")));
        assert_eq!(read_rows(&dir.join("none.sqlite"), 0), None);
        assert_eq!(read_rows(&db, 5000), Some(Vec::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
