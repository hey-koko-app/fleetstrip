//! How many tokens Claude Code used on this Mac, day by day, counted from the
//! conversations it keeps in ~/.claude/projects: each reply there carries the
//! tokens its request used. Only those counts, the model and the time are
//! read; nothing of what was said is kept. What they would cost at API prices
//! comes from the price list Claude Code keeps in ~/.claude.json. Both formats
//! are Claude Code's own and not documented, so what is not understood is
//! left out.
//!
//! The files are read on a thread of their own, at low priority: all of the
//! last 30 days at first, then only what was added to them. Claude Code itself
//! deletes conversations not used for 30 days, unless told to keep them longer.

use crate::feeds::Bell;
use crate::timefmt::LocalTime;
use memchr::memmem::Finder;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Days counted one by one: today and the six before it.
pub const DAYS: usize = 7;
/// Days counted together: today and the 29 before it.
pub const MONTH: usize = 30;
/// How often the files are looked at again.
const EVERY: Duration = Duration::from_secs(10);

/// Tokens of the four kinds, and what they cost at API prices.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Count {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    /// In US dollars, for the tokens of models with a price.
    pub cost: f64,
    /// Tokens of models without a price, not in `cost`.
    pub unpriced: u64,
}

impl Count {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }

    fn add(&mut self, r: &Record, price: Option<&Price>) {
        let write = r.write_5m + r.write_1h;
        self.input += r.input;
        self.output += r.output;
        self.cache_write += write;
        self.cache_read += r.read;
        match price {
            Some(p) => self.cost += p.of(r),
            None => self.unpriced += r.input + r.output + write + r.read,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Today first, then the days before it.
    pub days: [Count; DAYS],
    /// The last `MONTH` days together, `days` among them.
    pub month: Count,
    /// Today's tokens by model, most first, by the name Claude Code gives the model.
    pub models: Vec<(String, Count)>,
}

/// "claude-opus-5-5" as "Opus 5.5", "claude-haiku-4-5-20251001" as "Haiku 4.5".
pub fn model_name(id: &str) -> String {
    let id = strip_date(id.strip_prefix("claude-").unwrap_or(id));
    let mut parts = id.split('-');
    let family = parts.next().unwrap_or(id);
    let mut name: String = family.chars().take(1).flat_map(char::to_uppercase).chain(family.chars().skip(1)).collect();
    let version: Vec<&str> = parts.collect();
    if !version.is_empty() {
        name.push(' ');
        name.push_str(&version.join("."));
    }
    name
}

/// A model's name without the date some end with, such as "-20251001".
fn strip_date(id: &str) -> &str {
    match id.rsplit_once('-') {
        Some((head, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => id,
    }
}

/// One request's tokens.
#[derive(Clone, Debug, PartialEq)]
struct Record {
    at: i64,
    model: u16,
    fast: bool,
    input: u64,
    output: u64,
    write_5m: u64,
    write_1h: u64,
    read: u64,
    searches: u64,
}

/// Dollars per million tokens of each kind, and per web search.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Price {
    input: f64,
    output: f64,
    write_5m: f64,
    write_1h: f64,
    read: f64,
    search: f64,
}

impl Price {
    fn from(v: &Value) -> Option<Price> {
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        let write = f("promptCacheWriteTokens").unwrap_or(0.0);
        Some(Price {
            input: f("inputTokens")?,
            output: f("outputTokens")?,
            write_5m: write,
            write_1h: f("promptCacheWrite1hTokens").unwrap_or(write),
            read: f("promptCacheReadTokens").unwrap_or(0.0),
            search: f("webSearchRequests").unwrap_or(0.0),
        })
    }

    fn of(&self, r: &Record) -> f64 {
        let per_million = r.input as f64 * self.input
            + r.output as f64 * self.output
            + r.write_5m as f64 * self.write_5m
            + r.write_1h as f64 * self.write_1h
            + r.read as f64 * self.read;
        per_million / 1e6 + r.searches as f64 * self.search
    }
}

/// Claude Code's price list, by model: the usual price, and the price when fast.
fn prices(json: &str) -> HashMap<String, (Price, Option<Price>)> {
    #[derive(Deserialize)]
    struct Settings {
        #[serde(rename = "additionalModelCostsCache")]
        costs: Option<HashMap<String, Value>>,
    }
    let costs = serde_json::from_str::<Settings>(json).ok().and_then(|s| s.costs).unwrap_or_default();
    costs.into_iter().filter_map(|(model, v)| Some((model, (Price::from(&v)?, v.get("fast").and_then(Price::from))))).collect()
}

// What is read of a line of a conversation.
#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation: Option<Creation>,
    speed: Option<String>,
    server_tool_use: Option<ServerTools>,
}

#[derive(Deserialize)]
struct Creation {
    ephemeral_5m_input_tokens: Option<u64>,
    ephemeral_1h_input_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct ServerTools {
    web_search_requests: Option<u64>,
}

/// Where Claude Code keeps its conversations: in CLAUDE_CONFIG_DIR if that is set, else in ~/.claude.
fn projects_dir() -> Option<PathBuf> {
    let base = match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?).join(".claude"),
    };
    Some(base.join("projects"))
}

/// The start of today, here, in Unix seconds.
pub(crate) fn today_start(now: i64) -> i64 {
    let t = LocalTime::at(now);
    now - t.hour as i64 * 3600 - t.minute as i64 * 60 - now.rem_euclid(60)
}

/// How many days before today `at` is: 0 for today.
pub(crate) fn day(at: i64, today: i64) -> usize {
    if at >= today { 0 } else { ((today - at - 1) / 86_400 + 1) as usize }
}

/// The conversations read so far, and how far.
struct Scan {
    root: Option<PathBuf>,
    settings: Option<PathBuf>,
    settings_modified: Option<SystemTime>,
    prices: HashMap<String, (Price, Option<Price>)>,
    /// Bytes read of each file.
    files: HashMap<PathBuf, u64>,
    /// By request, so a reply written in several lines, or a conversation copied, counts once.
    records: HashMap<u64, Record>,
    models: Vec<String>,
    assistant: Finder<'static>,
    usage: Finder<'static>,
}

impl Scan {
    fn new() -> Self {
        Self::at(projects_dir(), crate::claude_usage::settings_path())
    }

    fn at(root: Option<PathBuf>, settings: Option<PathBuf>) -> Self {
        Self {
            root,
            settings,
            settings_modified: None,
            prices: HashMap::new(),
            files: HashMap::new(),
            records: HashMap::new(),
            models: Vec::new(),
            assistant: Finder::new(br#""type":"assistant""#),
            usage: Finder::new(br#""usage":{"#),
        }
    }

    /// Reads what was added since the last step, and counts.
    fn step(&mut self, now: i64) -> Stats {
        let Some(root) = self.root.clone().filter(|r| r.is_dir()) else { return Stats::default() };
        self.read_prices();
        let since = today_start(now) - (MONTH as i64 - 1) * 86_400;
        let mut seen = Vec::new();
        for path in conversations(&root) {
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
        self.files.retain(|p, _| seen.contains(p));
        self.records.retain(|_, r| r.at >= since);
        self.stats(now)
    }

    fn read_prices(&mut self) {
        let Some(path) = &self.settings else { return };
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if modified.is_none() || modified == self.settings_modified {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            let prices = prices(&text);
            // A file caught being written may have none: the last list stays.
            if !prices.is_empty() {
                self.prices = prices;
            }
            self.settings_modified = modified;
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
            if self.assistant.find(&line).is_some() && self.usage.find(&line).is_some() {
                self.take(&line, since);
            }
        }
    }

    /// Counts a line, if it is a reply with its tokens.
    fn take(&mut self, line: &[u8], since: i64) {
        let Ok(l) = serde_json::from_slice::<Line>(line) else { return };
        let (Some("assistant"), Some(m)) = (l.kind.as_deref(), &l.message) else { return };
        let (Some(u), Some(model)) = (&m.usage, m.model.as_deref()) else { return };
        let Some(at) = l.timestamp.as_deref().and_then(crate::claude_usage::parse_time) else { return };
        if at < since || model.starts_with('<') {
            return;
        }
        let write = u.cache_creation_input_tokens.unwrap_or(0);
        let (mut write_5m, write_1h) = match &u.cache_creation {
            Some(c) => (c.ephemeral_5m_input_tokens.unwrap_or(0), c.ephemeral_1h_input_tokens.unwrap_or(0)),
            None => (write, 0),
        };
        write_5m += write.saturating_sub(write_5m + write_1h);
        let record = Record {
            at,
            model: self.model_index(model),
            fast: u.speed.as_deref() == Some("fast"),
            input: u.input_tokens.unwrap_or(0),
            output: u.output_tokens.unwrap_or(0),
            write_5m,
            write_1h,
            read: u.cache_read_input_tokens.unwrap_or(0),
            searches: u.server_tool_use.as_ref().and_then(|s| s.web_search_requests).unwrap_or(0),
        };
        let mut h = DefaultHasher::new();
        match (&m.id, &l.request_id) {
            (None, None) => (at, model, record.input, record.output, record.read).hash(&mut h),
            (id, request) => (id, request).hash(&mut h),
        }
        // The last line of a reply has its final count.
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

    fn price(&self, r: &Record) -> Option<&Price> {
        let model = &self.models[r.model as usize];
        let (usual, fast) = self.prices.get(model.as_str()).or_else(|| self.prices.get(strip_date(model)))?;
        Some(if r.fast { fast.as_ref().unwrap_or(usual) } else { usual })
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
            let price = self.price(r);
            stats.month.add(r, price);
            if d < DAYS {
                stats.days[d].add(r, price);
            }
            if d == 0 {
                models.entry(r.model).or_default().add(r, price);
            }
        }
        stats.models = models.into_iter().map(|(m, c)| (self.models[m as usize].clone(), c)).collect();
        stats.models.sort_by(|a, b| b.1.total().cmp(&a.1.total()).then_with(|| a.0.cmp(&b.0)));
        stats
    }
}

/// The conversation files under `root`: one per session in each project's
/// folder, and those of its subagents a level or two further down.
fn conversations(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let skip = matches!(e.file_name().to_str(), Some("tool-results" | "memory"));
                if depth < 3 && !skip {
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

/// Reads what was added to an agent's files since the last step, and counts.
pub trait Step {
    fn step(&mut self, now: i64) -> Stats;
}

impl Step for Scan {
    fn step(&mut self, now: i64) -> Stats {
        Scan::step(self, now)
    }
}

fn claude_scan() -> Box<dyn Step> {
    Box::new(Scan::new())
}

#[derive(Default)]
struct Shared {
    wanted: bool,
    stats: Option<Arc<Stats>>,
}

/// Keeps the counts while a widget on show needs them, on its own thread.
pub struct Counter {
    shared: Arc<Mutex<Shared>>,
    bell: Bell,
    started: bool,
    /// The thread's name, and what it counts with.
    name: &'static str,
    scan: fn() -> Box<dyn Step>,
}

impl Default for Counter {
    fn default() -> Self {
        Self::new()
    }
}

impl Counter {
    /// Counts Claude Code's tokens.
    pub fn new() -> Self {
        Self::with("claude-tokens", claude_scan)
    }

    /// Counts with what `scan` makes, on a thread named `name`.
    pub fn with(name: &'static str, scan: fn() -> Box<dyn Step>) -> Self {
        Self { shared: Arc::default(), bell: Bell::default(), started: false, name, scan }
    }

    pub fn set(&mut self, wanted: bool) {
        {
            let Ok(mut s) = self.shared.lock() else { return };
            if s.wanted == wanted {
                return;
            }
            s.wanted = wanted;
        }
        if wanted && !self.started {
            self.started = true;
            let (shared, bell, scan) = (self.shared.clone(), self.bell.clone(), self.scan);
            let _ = std::thread::Builder::new().name(self.name.into()).spawn(move || run(shared, bell, scan));
        }
        self.bell.ring();
    }

    /// The counts, once the files have been read.
    pub fn stats(&self) -> Option<Arc<Stats>> {
        self.shared.lock().ok()?.stats.clone()
    }
}

fn run(shared: Arc<Mutex<Shared>>, bell: Bell, make: fn() -> Box<dyn Step>) {
    #[cfg(target_os = "macos")]
    // SAFETY: lowers this thread's own priority for CPU and disk; nothing is passed in.
    unsafe {
        libc::setpriority(libc::PRIO_DARWIN_THREAD, 0, libc::PRIO_DARWIN_BG);
    }
    let mut scan: Option<Box<dyn Step>> = None;
    loop {
        let wanted = shared.lock().map(|s| s.wanted).unwrap_or(false);
        if wanted {
            let stats = scan.get_or_insert_with(make).step(crate::claude::now_ms() / 1000);
            if let Ok(mut s) = shared.lock() {
                s.stats = Some(Arc::new(stats));
            }
        } else {
            // Nothing shows the counts: what was read is let go, and read again when wanted.
            scan = None;
            if let Ok(mut s) = shared.lock() {
                s.stats = None;
            }
        }
        bell.wait(if wanted { EVERY } else { Duration::from_secs(3600) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRICES: &str = r#"{"additionalModelCostsCache": {
        "claude-opus-5-5": {"inputTokens": 4, "outputTokens": 20, "promptCacheWriteTokens": 5, "promptCacheWrite1hTokens": 8,
                            "promptCacheReadTokens": 0.2, "webSearchRequests": 0.01,
                            "fast": {"inputTokens": 8, "outputTokens": 40, "promptCacheWriteTokens": 10, "promptCacheReadTokens": 0.4}},
        "claude-haiku-4-5-20251001": {"inputTokens": 1, "outputTokens": 5}
    }}"#;

    fn reply(id: &str, at: &str, model: &str, output: u64) -> String {
        format!(
            r#"{{"parentUuid":"p","type":"assistant","timestamp":"{at}","requestId":"req_{id}","message":{{"id":"msg_{id}","model":"{model}","content":[{{"type":"text","text":"\"type\":\"assistant\" is not read"}}],"usage":{{"input_tokens":10,"cache_creation_input_tokens":1000,"cache_read_input_tokens":100000,"output_tokens":{output},"cache_creation":{{"ephemeral_5m_input_tokens":0,"ephemeral_1h_input_tokens":1000}},"speed":"standard"}}}}}}"#
        )
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fleetstrip-tokens-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("projects/-Users-me-app/s1/subagents")).unwrap();
        std::fs::write(dir.join("claude.json"), PRICES).unwrap();
        dir
    }

    #[test]
    fn counts_each_request_once_and_prices_it() {
        let dir = folder("count");
        // Noon today, here: the replies minutes before it are today's.
        let now = today_start(crate::claude::now_ms() / 1000) + 12 * 3600;
        let stamp = |secs_ago: i64| {
            let t = now - secs_ago;
            let mut s = String::new();
            let days = t.div_euclid(86_400);
            // A UTC timestamp, written the way Claude Code writes them.
            let (y, m, d) = civil(days);
            s.push_str(&format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", t.rem_euclid(86_400) / 3600, t.rem_euclid(3600) / 60, t.rem_euclid(60)));
            s
        };
        let session = [
            reply("a", &stamp(60), "claude-opus-5-5", 500),
            // The same reply again, as a second line of the same message.
            reply("a", &stamp(60), "claude-opus-5-5", 500),
            reply("b", &stamp(120), "claude-haiku-4-5-20251001", 100),
            reply("c", &stamp(120), "claude-unknown-9", 100),
            // More than a week ago: counted in the month only.
            reply("d", &stamp(8 * 86_400), "claude-opus-5-5", 7),
            // More than a month ago: not counted.
            reply("g", &stamp(31 * 86_400), "claude-opus-5-5", 9_000),
            r#"{"type":"user","message":{"role":"user","content":"hi"}}"#.to_string(),
        ]
        .join("\n");
        std::fs::write(dir.join("projects/-Users-me-app/s1.jsonl"), session + "\n").unwrap();
        // A subagent's reply, and a line still being written.
        let sub = reply("e", &stamp(30), "claude-opus-5-5", 50) + "\n" + &reply("f", &stamp(10), "claude-opus-5-5", 50)[..40];
        std::fs::write(dir.join("projects/-Users-me-app/s1/subagents/agent-1.jsonl"), sub).unwrap();

        let mut scan = Scan::at(Some(dir.join("projects")), Some(dir.join("claude.json")));
        let stats = scan.step(now);
        let t = &stats.days[0];
        assert_eq!(t.output, 500 + 100 + 100 + 50);
        assert_eq!(t.cache_read, 4 * 100_000);
        assert_eq!(t.unpriced, 10 + 100 + 1000 + 100_000);
        // Opus: 10 input, 500 output, 1000 written for an hour, 100000 read, per million.
        let opus = (10.0 * 4.0 + 500.0 * 20.0 + 1000.0 * 8.0 + 100_000.0 * 0.2) / 1e6;
        let opus_sub = (10.0 * 4.0 + 50.0 * 20.0 + 1000.0 * 8.0 + 100_000.0 * 0.2) / 1e6;
        let haiku = (10.0 * 1.0 + 100.0 * 5.0 + 1000.0 * 0.0 + 100_000.0 * 0.0) / 1e6;
        assert!((t.cost - (opus + opus_sub + haiku)).abs() < 1e-9, "{}", t.cost);
        assert_eq!(stats.models[0].0, "claude-opus-5-5");
        assert_eq!(stats.days.iter().map(|d| d.output).sum::<u64>(), 500 + 100 + 100 + 50);
        assert_eq!(stats.month.output, 500 + 100 + 100 + 50 + 7);

        // The rest of the line is written: it is counted at the next step, and nothing twice.
        let mut f = std::fs::OpenOptions::new().append(true).open(dir.join("projects/-Users-me-app/s1/subagents/agent-1.jsonl")).unwrap();
        std::io::Write::write_all(&mut f, (reply("f", &stamp(10), "claude-opus-5-5", 50)[40..].to_string() + "\n").as_bytes()).unwrap();
        let again = scan.step(now);
        assert_eq!(again.days.iter().map(|d| d.output).sum::<u64>(), 500 + 100 + 100 + 50 + 50);
        assert_eq!(again.month.output, 500 + 100 + 100 + 50 + 50 + 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A date of the Gregorian calendar from days since 1970-01-01.
    fn civil(days: i64) -> (i64, i64, i64) {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
    }

    #[test]
    fn model_names_read_well() {
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(model_name("claude-fable-5"), "Fable 5");
        assert_eq!(model_name("gpt"), "Gpt");
    }

    #[test]
    fn days_start_at_midnight_here() {
        let today = 1_000_000;
        assert_eq!(day(today, today), 0);
        assert_eq!(day(today - 1, today), 1);
        assert_eq!(day(today - 86_400, today), 1);
        assert_eq!(day(today - 86_401, today), 2);
    }
}
