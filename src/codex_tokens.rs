//! How many tokens Codex used on this Mac, day by day, counted from the files
//! Codex keeps of its threads in ~/.codex/sessions (and archived_sessions):
//! each response there is recorded with the tokens it used. Only those counts,
//! the model and the time are read; nothing of what was said is kept. Models
//! are named as Codex names them in its list of models. Codex keeps no price
//! list, so no cost is given. Both formats are Codex's own and not documented,
//! so what is not understood is left out.
//!
//! As OpenAI counts them, a response's input includes the part read from the
//! cache; here that part is counted as read from the cache only.

use crate::claude_tokens::{Count, DAYS, MONTH, Stats, Step, day, today_start};
use memchr::memmem::Finder;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One response's tokens.
#[derive(Clone, Debug, PartialEq)]
struct Record {
    at: i64,
    model: u16,
    /// Input not read from the cache.
    input: u64,
    cached: u64,
    write: u64,
    output: u64,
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
    response_id: Option<String>,
    turn_id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    cached_input_tokens: Option<u64>,
    cache_write_input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

/// "gpt-6-luna" as "GPT-6-Luna", the way Codex names its models, for one not in its list.
pub fn model_name(id: &str) -> String {
    id.split('-')
        .map(|w| if w.eq_ignore_ascii_case("gpt") { "GPT".to_string() } else { w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect() })
        .collect::<Vec<_>>()
        .join("-")
}

/// Codex's names for its models, from the list it keeps: by model, the name it shows.
fn names(json: &str) -> HashMap<String, String> {
    let list: Option<Value> = serde_json::from_str(json).ok();
    let models = list.as_ref().and_then(|v| v.get("models")).and_then(Value::as_array);
    models
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m.get("slug")?.as_str()?.to_string(), m.get("display_name")?.as_str()?.to_string())))
        .collect()
}

/// The thread files read so far, and how far.
pub struct Scan {
    roots: Vec<PathBuf>,
    list: Option<PathBuf>,
    list_modified: Option<SystemTime>,
    names: HashMap<String, String>,
    /// Bytes read of each file.
    files: HashMap<PathBuf, u64>,
    /// By response, so a response recorded twice counts once.
    records: HashMap<u64, Record>,
    models: Vec<String>,
    record: Finder<'static>,
}

impl Scan {
    pub fn new() -> Self {
        let home = crate::codex::home();
        let roots = home.iter().flat_map(|h| [h.join("sessions"), h.join("archived_sessions")]).collect();
        Self::at(roots, home.map(|h| h.join("models_cache.json")))
    }

    fn at(roots: Vec<PathBuf>, list: Option<PathBuf>) -> Self {
        Self {
            roots,
            list,
            list_modified: None,
            names: HashMap::new(),
            files: HashMap::new(),
            records: HashMap::new(),
            models: Vec::new(),
            record: Finder::new(br#""token_usage_record""#),
        }
    }

    fn read_names(&mut self) {
        let Some(path) = &self.list else { return };
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if modified.is_none() || modified == self.list_modified {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            let names = names(&text);
            // A file caught being written may have none: the last list stays.
            if !names.is_empty() {
                self.names = names;
            }
            self.list_modified = modified;
        }
    }

    /// Reads whole lines of `path` from byte `from`; returns where it stopped.
    fn read(&mut self, path: &Path, from: u64, since: i64) -> u64 {
        let Ok(mut file) = std::fs::File::open(path) else { return from };
        if file.seek(SeekFrom::Start(from)).is_err() {
            return from;
        }
        let mut reader = BufReader::with_capacity(1 << 16, file);
        let (mut at, mut line) = (from, Vec::new());
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(n) if n > 0 && line.ends_with(b"\n") => at += n as u64,
                // The end, or a line still being written: read again next time.
                _ => return at,
            }
            if self.record.find(&line).is_some() {
                self.take(&line, since);
            }
        }
    }

    /// Counts a line, if it is a response's record of its tokens.
    fn take(&mut self, line: &[u8], since: i64) {
        let Ok(l) = serde_json::from_slice::<Line>(line) else { return };
        let (Some("token_usage_record"), Some(p)) = (l.kind.as_deref(), &l.payload) else { return };
        let (Some(u), Some(model)) = (&p.usage, p.model.as_deref()) else { return };
        let Some(at) = l.timestamp.as_deref().and_then(crate::claude_usage::parse_time) else { return };
        if at < since {
            return;
        }
        let input = u.input_tokens.unwrap_or(0);
        let cached = u.cached_input_tokens.unwrap_or(0).min(input);
        let record = Record {
            at,
            model: self.model_index(model),
            input: input - cached,
            cached,
            write: u.cache_write_input_tokens.unwrap_or(0),
            output: u.output_tokens.unwrap_or(0),
        };
        let mut h = DefaultHasher::new();
        match &p.response_id {
            Some(id) => id.hash(&mut h),
            None => (at, &p.turn_id, model, input, record.output).hash(&mut h),
        }
        self.records.insert(h.finish(), record);
    }

    fn model_index(&mut self, model: &str) -> u16 {
        match self.models.iter().position(|m| m == model) {
            Some(i) => i as u16,
            None => {
                self.models.push(model.to_string());
                (self.models.len() - 1) as u16
            }
        }
    }

    fn name(&self, model: u16) -> String {
        let id = &self.models[model as usize];
        self.names.get(id).cloned().unwrap_or_else(|| model_name(id))
    }

    fn stats(&self, now: i64) -> Stats {
        let today = today_start(now);
        let mut stats = Stats::default();
        let mut models: HashMap<u16, Count> = HashMap::new();
        for r in self.records.values() {
            let d = day(r.at, today);
            if d >= MONTH {
                continue;
            }
            add(&mut stats.month, r);
            if d < DAYS {
                add(&mut stats.days[d], r);
            }
            if d == 0 {
                add(models.entry(r.model).or_default(), r);
            }
        }
        stats.models = models.into_iter().map(|(m, c)| (self.name(m), c)).collect();
        stats.models.sort_by(|a, b| b.1.total().cmp(&a.1.total()).then_with(|| a.0.cmp(&b.0)));
        stats
    }
}

impl Default for Scan {
    fn default() -> Self {
        Self::new()
    }
}

fn add(c: &mut Count, r: &Record) {
    c.input += r.input;
    c.output += r.output;
    c.cache_write += r.write;
    c.cache_read += r.cached;
    c.unpriced += r.input + r.output + r.write + r.cached;
}

impl Step for Scan {
    fn step(&mut self, now: i64) -> Stats {
        self.read_names();
        let since = today_start(now) - (MONTH as i64 - 1) * 86_400;
        let mut seen = Vec::new();
        for root in self.roots.clone() {
            for path in threads(&root) {
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                let modified = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                // Not written to in all these days: nothing in it is counted.
                if modified < since && !self.files.contains_key(&path) {
                    continue;
                }
                let read = self.files.get(&path).copied().unwrap_or(0);
                // Written anew, shorter: read again from the start.
                let from = if meta.len() < read { 0 } else { read };
                let to = if meta.len() > from { self.read(&path, from, since) } else { from };
                self.files.insert(path.clone(), to);
                seen.push(path);
            }
        }
        self.files.retain(|p, _| seen.contains(p));
        self.records.retain(|_, r| r.at >= since);
        self.stats(now)
    }
}

/// The thread files under `root`: in a folder for each year, month and day, or right in it.
fn threads(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                if depth < 3 {
                    walk(&path, depth + 1, out);
                }
            } else if kind.is_file() && path.extension().is_some_and(|x| x == "jsonl") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// Counts once, now, on this thread: for a snapshot.
pub fn count_now() -> Stats {
    Scan::new().step(crate::claude::now_ms() / 1000)
}

/// What a counter of Codex's tokens counts with.
pub fn scan() -> Box<dyn Step> {
    Box::new(Scan::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, at: &str, model: &str, input: u64, cached: u64, output: u64) -> String {
        format!(
            r#"{{"timestamp":"{at}","ordinal":17,"type":"token_usage_record","payload":{{"thread_id":"t","turn_id":"u","response_id":"resp_{id}","model":"{model}","usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"cache_write_input_tokens":0,"output_tokens":{output},"reasoning_output_tokens":0,"total_tokens":{}}},"thread_token_usage":{{"input_tokens":999999}}}}}}"#,
            input + output
        )
    }

    #[test]
    fn counts_each_response_once() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-codex-tokens-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sessions/2026/12/19")).unwrap();
        let list = r#"{"models": [{"slug": "gpt-6-luna", "display_name": "GPT-6-Luna"}]}"#;
        std::fs::write(dir.join("models_cache.json"), list).unwrap();
        let now = crate::claude_usage::parse_time("2026-12-20T02:12:00Z").unwrap();
        let lines = [
            record("a", "2026-12-20T02:10:41.490Z", "gpt-6-luna", 13_604, 10_496, 60),
            record("a", "2026-12-20T02:10:41.490Z", "gpt-6-luna", 13_604, 10_496, 60),
            record("b", "2026-12-20T02:10:42.854Z", "gpt-5.6-terra", 13_722, 13_601, 37),
            // More than a week ago: counted in the month only.
            record("c", "2026-12-10T02:10:42.854Z", "gpt-6-luna", 5, 0, 5),
            // More than a month ago: not counted.
            record("d", "2026-11-10T02:10:42.854Z", "gpt-6-luna", 7_000, 0, 7_000),
            r#"{"timestamp":"2026-12-20T02:10:41Z","type":"response_item","payload":{"type":"message","content":"token_usage_record"}}"#.to_string(),
        ];
        std::fs::write(dir.join("sessions/2026/12/19/rollout-1.jsonl"), lines.join("\n") + "\n").unwrap();
        let mut scan = Scan::at(vec![dir.join("sessions"), dir.join("archived_sessions")], Some(dir.join("models_cache.json")));
        let stats = scan.step(now);
        let week: u64 = stats.days.iter().map(|d| d.total()).sum();
        assert_eq!(week, 13_664 + 13_759);
        assert_eq!(stats.month.total(), week + 10);
        let all = stats.days.iter().fold(Count::default(), |mut a, d| {
            a.input += d.input;
            a.cache_read += d.cache_read;
            a
        });
        assert_eq!((all.input, all.cache_read), (13_604 - 10_496 + 13_722 - 13_601, 10_496 + 13_601));
        // Named as Codex's list names them, or the same way if it does not; most first.
        let names: Vec<&str> = stats.models.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(names, ["GPT-5.6-Terra", "GPT-6-Luna"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn models_are_named_as_codex_names_them() {
        assert_eq!(model_name("gpt-6-luna"), "GPT-6-Luna");
        assert_eq!(model_name("gpt-5.1-codex-max"), "GPT-5.1-Codex-Max");
        assert_eq!(model_name("o4-mini"), "O4-Mini");
    }
}
