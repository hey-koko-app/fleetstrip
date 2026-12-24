//! How much of the ChatGPT plan's Codex limits is used, as Codex shows it.
//!
//! FleetStrip asks Codex itself now and then: it runs `codex app-server`, the
//! interface Codex's own app and editor extensions use, asks it which account
//! is signed in and what its limits are, and stops it. Codex answers with its
//! own sign-in; FleetStrip never reads the sign-in itself, and no model is
//! called. The answers' format is Codex's own, so what is not understood is
//! left out rather than guessed at.

use crate::claude_usage::{Limit, Problem, Reading, Usage, Window, runnable, user_name};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// How often Codex is asked: while its threads work, and when none did since it was last asked.
const BUSY: Duration = Duration::from_secs(5 * 60);
const QUIET: Duration = Duration::from_secs(60 * 60);
/// Longer than this, Codex is stopped.
const PATIENCE: Duration = Duration::from_secs(60);

/// What Codex said: the usage, or why there is none.
type Answer = Result<Usage, Problem>;

/// Asks Codex for the usage now and then, on a thread of its own.
pub struct Watcher {
    reading: Reading,
    asking: Option<Receiver<Answer>>,
    asked: Option<Instant>,
    /// Whether a thread worked since Codex was last asked.
    worked: bool,
}

impl Default for Watcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Watcher {
    pub fn new() -> Self {
        Self { reading: Reading::default(), asking: None, asked: None, worked: false }
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    /// Called each second. `wanted`: a widget shows the usage. `working`: a Codex thread here works now.
    pub fn tick(&mut self, wanted: bool, working: bool) {
        self.hear();
        if !wanted {
            return;
        }
        self.worked |= working;
        if self.asking.is_some() {
            return;
        }
        let every = if self.worked { BUSY } else { QUIET };
        if self.asked.is_none_or(|t| t.elapsed() >= every) {
            self.ask();
        }
    }

    /// Asks once, now, and waits for the answer: for a snapshot.
    pub fn ask_now() -> Reading {
        let mut w = Watcher::new();
        w.ask();
        if let Some(rx) = w.asking.take() {
            w.take(rx.recv_timeout(PATIENCE + Duration::from_secs(5)).unwrap_or(Err(Problem::Failed)));
        }
        w.reading
    }

    fn ask(&mut self) {
        self.asked = Some(Instant::now());
        self.worked = false;
        let Some(codex) = find_codex() else {
            self.reading.problem = Some(Problem::NotFound);
            return;
        };
        let (tx, rx) = mpsc::channel();
        let started = std::thread::Builder::new().name("codex-usage".into()).spawn(move || {
            let _ = tx.send(ask(&codex));
        });
        match started {
            Ok(_) => self.asking = Some(rx),
            Err(_) => self.reading.problem = Some(Problem::Failed),
        }
    }

    /// Takes Codex's answer, if it has come.
    fn hear(&mut self) {
        let Some(rx) = &self.asking else { return };
        let answer = match rx.try_recv() {
            Ok(a) => a,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(Problem::Failed),
        };
        self.asking = None;
        self.take(answer);
    }

    fn take(&mut self, answer: Answer) {
        match answer {
            Ok(usage) => self.reading = Reading { usage: Some(usage), problem: None },
            Err(problem) => {
                eprintln!("FleetStrip: Codex did not tell the plan's usage ({problem:?})");
                self.reading.problem = Some(problem);
            }
        }
    }
}

/// Runs `codex app-server`, asks it for the account and its limits, and stops it.
fn ask(codex: &PathBuf) -> Answer {
    // In a folder of FleetStrip's own: Codex reads a project's settings from where it runs.
    let dir = crate::config::dir().filter(|d| std::fs::create_dir_all(d).is_ok()).unwrap_or_else(std::env::temp_dir);
    let mut command = crate::platform::command(codex);
    if std::env::var_os("USER").is_none_or(|u| u.is_empty()) {
        if let Some(name) = user_name() {
            command.env("USER", &name).env("LOGNAME", &name);
        }
    }
    let mut child = command
        .arg("app-server")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            eprintln!("FleetStrip: cannot run {}: {e}", codex.display());
            Problem::Failed
        })?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Problem::Failed);
    };
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + PATIENCE;
    let mut send = |message: Value| -> Option<()> {
        writeln!(stdin, "{message}").ok()?;
        stdin.flush().ok()
    };
    // The answer to request `id`, skipping what Codex says meanwhile.
    let answer_to = |id: u64| -> Option<Value> {
        loop {
            let line = lines.recv_timeout(deadline.checked_duration_since(Instant::now())?).ok()?;
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            if message.get("id").and_then(Value::as_u64) == Some(id) {
                return message.get("result").cloned();
            }
        }
    };
    let answer = (|| {
        let hello = json!({"clientInfo": {"name": "fleetstrip", "title": "FleetStrip", "version": env!("CARGO_PKG_VERSION")}});
        send(json!({"id": 1, "method": "initialize", "params": hello}))?;
        answer_to(1)?;
        send(json!({"method": "initialized"}))?;
        send(json!({"id": 2, "method": "account/read", "params": {}}))?;
        if let Some(problem) = account_problem(&answer_to(2)?) {
            return Some(Err(problem));
        }
        send(json!({"id": 3, "method": "account/rateLimits/read", "params": null}))?;
        Some(usage(&answer_to(3)?, crate::claude::now_ms()).ok_or(Problem::Failed))
    })();
    let _ = child.kill();
    let _ = child.wait();
    answer.unwrap_or(Err(Problem::Failed))
}

/// Why there are no limits to show, from what `account/read` said: signed
/// out, or signed in with an API key. Only how it is signed in is read.
fn account_problem(result: &Value) -> Option<Problem> {
    match result.get("account") {
        None | Some(Value::Null) => Some(Problem::SignedOut),
        Some(a) if a.get("type").and_then(Value::as_str) == Some("chatgpt") => None,
        Some(_) => Some(Problem::NoPlan),
    }
}

/// The limits in what `account/rateLimits/read` said, read at `fetched` (Unix milliseconds).
fn usage(result: &Value, fetched: i64) -> Option<Usage> {
    let limits = result.get("rateLimits")?;
    let mut out: Vec<Limit> = ["primary", "secondary"].iter().filter_map(|k| limit(limits.get(k)?)).collect();
    if out.is_empty() {
        return None;
    }
    // The shorter window first.
    out.sort_by_key(|l| l.window.seconds());
    Some(Usage { limits: out, fetched, warning: 75.0, critical: 90.0 })
}

fn limit(v: &Value) -> Option<Limit> {
    let minutes = v.get("windowDurationMins")?.as_u64()?;
    Some(Limit {
        window: Window::of_minutes(u32::try_from(minutes).ok()?),
        percent: v.get("usedPercent")?.as_f64()?,
        resets_at: v.get("resetsAt").and_then(Value::as_i64),
    })
}

/// What the program is called; by npm it is a script on Windows.
const PROGRAMS: &[&str] = if cfg!(windows) { &["codex.exe", "codex.cmd"] } else { &["codex"] };

/// Codex's program: where its installers put it, then on the PATH, then the
/// one inside Codex's app.
fn find_codex() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = crate::config::home() {
        candidates.push(home.join(".local/bin").join(PROGRAMS[0]));
        candidates.push(home.join("Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex"));
        candidates.push(home.join("Applications/Codex.app/Contents/Resources/codex-cli/bin/codex"));
    }
    candidates.push("/opt/homebrew/bin/codex".into());
    candidates.push("/usr/local/bin/codex".into());
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).flat_map(|d| PROGRAMS.iter().map(move |p| d.join(p)).collect::<Vec<_>>()));
    }
    if let Some(roaming) = std::env::var_os("APPDATA").filter(|_| cfg!(windows)) {
        candidates.push(PathBuf::from(roaming).join("npm").join("codex.cmd"));
    }
    candidates.push("/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex".into());
    candidates.push("/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex".into());
    candidates.into_iter().find(|p| runnable(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_limits_codex_tells() {
        let free = json!({"rateLimits": {"limitId": "codex", "primary": {"usedPercent": 12, "windowDurationMins": 43200, "resetsAt": 1800324474},
                                         "secondary": null, "credits": {"hasCredits": false}, "planType": "free"}});
        let u = usage(&free, 7).unwrap();
        assert_eq!(u.limits, [Limit { window: Window::Span(43_200), percent: 12.0, resets_at: Some(1_800_324_474) }]);
        assert_eq!(u.fetched, 7);
        let plus = json!({"rateLimits": {"primary": {"usedPercent": 64.5, "windowDurationMins": 10080, "resetsAt": 2},
                                         "secondary": {"usedPercent": 20, "windowDurationMins": 300, "resetsAt": 1}}});
        let windows: Vec<Window> = usage(&plus, 0).unwrap().limits.into_iter().map(|l| l.window).collect();
        assert_eq!(windows, [Window::Session, Window::Week]);
        assert_eq!(usage(&json!({"rateLimits": {"primary": null}}), 0), None);
    }

    #[test]
    fn the_account_says_why_there_are_none() {
        assert_eq!(account_problem(&json!({"account": null, "requiresOpenaiAuth": true})), Some(Problem::SignedOut));
        assert_eq!(account_problem(&json!({"account": {"type": "apiKey"}})), Some(Problem::NoPlan));
        assert_eq!(account_problem(&json!({"account": {"type": "chatgpt", "email": "not read", "planType": "plus"}})), None);
    }
}
