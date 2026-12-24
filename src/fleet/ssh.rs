//! Reads the machines directly over SSH.
//!
//! One long-lived `ssh` per machine runs a small read-only script that prints
//! a reading every two seconds: `nvidia-smi`, `/proc/stat` and `/proc/meminfo`
//! (PowerShell and CIM on Windows), and the Prometheus `/metrics` of the LLM
//! servers listed for it. Hosts, users, ports and keys come from the user's
//! own ssh setup: FleetStrip stores no secret and never asks for a password.
//!
//! Machines listed with `via` are read through another one, a cluster's head
//! node say: the Mac connects only to the head, and the head reads them with
//! its own ssh over the cluster's own network.
//!
//! A lost connection must not leave the script running. On Linux the shell
//! ends with the session. Windows keeps it running (and does not pass on the
//! end of its input), so there FleetStrip sends a newline every second and the
//! script stops ten seconds after the last one. Either way it also stops by
//! itself after about half an hour and is started again.

use super::{Alert, Fleet, Llm, Unit};
use crate::config::{MachineSettings, Os};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// Seconds between readings.
const INTERVAL: u32 = 2;
/// Readings before the remote script ends by itself (about half an hour).
const ROUNDS: u32 = 900;
/// The LLM servers' model names are asked for every this many readings.
const MODELS_EVERY: u32 = 15;
/// No reading for this long: the connection is closed and opened again.
const STALE: Duration = Duration::from_secs(12);
/// LLM rates are taken over about this long, to smooth single requests.
const RATE_WINDOW: Duration = Duration::from_secs(6);
/// The time to the first token and the cache's hits are taken over the requests of about this long.
const LATENCY_WINDOW: Duration = Duration::from_secs(5 * 60);
/// Waits between failed connections, growing to the last.
const RETRY: [u64; 5] = [2, 5, 10, 20, 30];
/// Alert thresholds for the GPU's temperature and the memory still available.
const TEMP_WARN: f64 = 85.0;
const TEMP_CRITICAL: f64 = 90.0;
const MEM_WARN_MB: f64 = 3072.0;
const MEM_CRITICAL_MB: f64 = 1536.0;
/// Whole-machine power on a Spark, estimated: the GPU plus
/// 20 W for the network card and the rest.
pub(crate) const SPARK_EXTRA_WATTS: f64 = 20.0;
/// Limits on what is kept of one reading.
const MAX_LINE: u64 = 64 * 1024;
const MAX_LINES: usize = 2000;

const GPU_QUERY: &str = "--query-gpu=utilization.gpu,temperature.gpu,power.draw,memory.used,memory.total --format=csv,noheader,nounits";
/// Counter and gauge names kept from /metrics, across vLLM, SGLang, llama.cpp and
/// others: `prefix:name`. Tokens and requests; the time to the first token;
/// prompt tokens served from the cache; how full the KV cache or the context is.
const METRICS_PATTERN: &str = "^[A-Za-z_]+:[A-Za-z_]*(tokens_total|tokens_predicted_total|tokens_cached_total|requests_[a-z]+|_reqs|\
                               time_to_first_token_seconds_(sum|count)|prefix_cache_(hits|queries)_total|cache_usage_(perc|ratio)|\
                               token_usage|context_tokens)[{ ]";

/// Reads the listed machines. Each machine reached directly has its own
/// connection, which also carries the machines read through it.
#[derive(Default)]
pub struct Client {
    links: Mutex<Vec<Link>>,
}

/// One connection: the machine connected to, then the machines read through it.
struct Link {
    machines: Vec<MachineSettings>,
    shared: Arc<Shared>,
}

struct Shared {
    stop: AtomicBool,
    child: Mutex<Option<Child>>,
    /// One per machine of the link, in the same order.
    states: Vec<Mutex<State>>,
}

#[derive(Clone)]
struct State {
    unit: Unit,
    /// Readings over the current connection.
    readings: u32,
    /// The first connection has either given a reading or failed.
    settled: bool,
    error: Option<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Client {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts reading the machines listed, keeps those already read, and stops the rest.
    pub fn set(&self, list: &[MachineSettings]) {
        let wanted = links_of(list);
        let mut links = lock(&self.links);
        if links.iter().map(|l| &l.machines).eq(wanted.iter()) {
            return;
        }
        let mut old = std::mem::take(&mut *links);
        for machines in wanted {
            match old.iter().position(|l| l.machines == machines) {
                Some(i) => links.push(old.remove(i)),
                None => links.push(Link::start(machines)),
            }
        }
        for l in old {
            l.stop();
        }
    }

    /// Each machine with how it is reached, each head followed by the machines read through it.
    fn states(&self) -> Vec<(String, State)> {
        let mut all = Vec::new();
        for l in lock(&self.links).iter() {
            let head = l.machines[0].display_name();
            for (k, (m, s)) in l.machines.iter().zip(&l.shared.states).enumerate() {
                let how = if k == 0 { m.ssh.clone() } else { format!("{} via {head}", m.ssh) };
                all.push((how, lock(s).clone()));
            }
        }
        all
    }

    /// The machines, or None while none of them answers.
    pub fn fleet(&self) -> Option<Fleet> {
        let units: Vec<Unit> = self.states().into_iter().map(|(_, s)| s.unit).collect();
        units.iter().any(|u| u.online).then_some(Fleet { units })
    }

    /// (online, total), or None until a first connection has ended one way or the other.
    pub fn counts(&self) -> Option<(usize, usize)> {
        let states = self.states();
        if states.is_empty() {
            return Some((0, 0));
        }
        if !states.iter().any(|(_, s)| s.settled) {
            return None;
        }
        Some((states.iter().filter(|(_, s)| s.unit.online).count(), states.len()))
    }

    /// Waits until every machine has given two readings (CPU use needs two) or failed.
    pub fn wait(&self, timeout: Duration) {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if self.states().iter().all(|(_, s)| s.readings >= 2 || (s.settled && s.error.is_some())) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// One line per machine: its name and whether it answers, for the command line.
    pub fn report(&self) -> Vec<String> {
        self.states()
            .into_iter()
            .map(|(how, s)| {
                let state = match (&s.error, s.unit.online, s.settled) {
                    (_, true, _) => "online".to_string(),
                    (Some(e), _, _) => e.clone(),
                    (None, _, false) => "no answer yet".to_string(),
                    (None, _, true) => "offline".to_string(),
                };
                format!("{} ({how}): {state}", s.unit.name)
            })
            .collect()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        for l in lock(&self.links).drain(..) {
            l.stop();
        }
    }
}

/// The connections to make: each machine reached directly, followed by the
/// machines to be read through it. Machines that cannot be read are left out, with a word why.
fn links_of(list: &[MachineSettings]) -> Vec<Vec<MachineSettings>> {
    let mut links: Vec<Vec<MachineSettings>> = Vec::new();
    for m in list.iter().filter(|m| m.via.trim().is_empty()) {
        if m.is_valid() {
            links.push(vec![m.clone()]);
        } else {
            eprintln!("FleetStrip: machine skipped, ssh = {:?} is not a destination", m.ssh);
        }
    }
    for m in list.iter().filter(|m| !m.via.trim().is_empty()) {
        let via = m.via.trim();
        let why = match links.iter_mut().find(|l| l[0].display_name() == via) {
            None => Some(format!("no machine named {via:?} to read it through")),
            Some(l) if l[0].os != Os::Linux || m.os != Os::Linux => Some("only Linux machines are read through another".into()),
            Some(_) if !m.is_valid() || !passable(&m.ssh) => Some(format!("ssh = {:?} cannot be passed on", m.ssh)),
            Some(l) => {
                l.push(m.clone());
                None
            }
        };
        if let Some(why) = why {
            eprintln!("FleetStrip: machine {} skipped: {why}", m.display_name());
        }
    }
    links
}

/// A destination that can stand in double quotes in the head's shell script.
fn passable(ssh: &str) -> bool {
    !ssh.contains(['"', '\'', '$', '`', '\\', '!'])
}

impl Link {
    fn start(machines: Vec<MachineSettings>) -> Self {
        let states = machines
            .iter()
            .map(|m| Mutex::new(State { unit: offline(m, false), readings: 0, settled: false, error: None }))
            .collect();
        let shared = Arc::new(Shared { stop: AtomicBool::new(false), child: Mutex::new(None), states });
        let (ms, sh) = (machines.clone(), shared.clone());
        let name = machines[0].display_name();
        if let Err(e) = thread::Builder::new().name(format!("ssh {name}")).spawn(move || watch(ms, sh)) {
            eprintln!("FleetStrip: cannot read {name}: {e}");
        }
        Self { machines, shared }
    }

    fn stop(self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(mut c) = lock(&self.shared.child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn offline(settings: &MachineSettings, unified_memory: bool) -> Unit {
    Unit {
        id: settings.ssh.clone(),
        name: settings.display_name(),
        role: if settings.head { "head".into() } else { String::new() },
        unified_memory,
        ..Default::default()
    }
}

fn mark_offline(settings: &MachineSettings, state: &Mutex<State>, error: String) {
    let mut s = lock(state);
    s.unit = offline(settings, s.unit.unified_memory);
    s.readings = 0;
    s.settled = true;
    s.error = Some(error);
}

/// Connects, reads, and connects again, until stopped.
fn watch(machines: Vec<MachineSettings>, shared: Arc<Shared>) {
    let head = &machines[0];
    let mut failures = 0usize;
    let mut last_error: Option<String> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        let (result, readings) = session(&machines, &shared);
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        // A script that ran its rounds is started again at once, keeping the last reading.
        if result.is_ok() && readings > 0 {
            failures = 0;
            continue;
        }
        let error = result.err().unwrap_or_else(|| "connection closed".into());
        if last_error.as_ref() != Some(&error) {
            eprintln!("FleetStrip: {} ({}): {error}", head.display_name(), head.ssh);
            last_error = Some(error.clone());
        }
        for (k, (m, s)) in machines.iter().zip(&shared.states).enumerate() {
            let e = if k == 0 { error.clone() } else { format!("through {}: {error}", head.display_name()) };
            mark_offline(m, s, e);
        }
        if readings > 0 {
            failures = 0;
        }
        let wait = Duration::from_secs(RETRY[failures.min(RETRY.len() - 1)]);
        failures += 1;
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if shared.stop.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }
}

/// One connection. Returns how it ended and how many readings the machine connected to gave.
fn session(machines: &[MachineSettings], shared: &Shared) -> (Result<(), String>, u32) {
    let head = &machines[0];
    let windows = head.os == Os::Windows;
    let command = if machines.len() > 1 { relay_command(machines) } else { remote_command(head) };
    let mut cmd = crate::platform::command("ssh");
    cmd.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=5"])
        .args(["-o", "ServerAliveCountMax=3", "-o", "LogLevel=ERROR", "--"])
        .arg(&head.ssh)
        .arg(command)
        .stdin(if windows { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (Err(format!("cannot start ssh: {e}")), 0),
    };
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return (Err("cannot start ssh".into()), 0);
    };
    let mut stdin = child.stdin.take();
    {
        let mut slot = lock(&shared.child);
        if shared.stop.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return (Ok(()), 0);
        }
        *slot = Some(child);
    }
    let n = machines.len();
    let (tx, rx) = mpsc::channel();
    let (etx, erx) = mpsc::channel();
    let started = thread::Builder::new()
        .name("ssh reader".into())
        .spawn(move || read_events(stdout, n, tx))
        .and_then(|_| thread::Builder::new().name("ssh errors".into()).spawn(move || etx.send(last_line(stderr))));
    if let Err(e) = started {
        // The loop below then ends at once: nothing can arrive.
        eprintln!("FleetStrip: cannot start reader threads: {e}");
    }

    let mut probes: Vec<Probe> = machines.iter().map(Probe::new).collect();
    let mut readings = 0u32;
    let begun = Instant::now();
    // When each machine last gave a reading.
    let mut last: Vec<Option<Instant>> = vec![None; n];
    let result = loop {
        if shared.stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Event::Reading(k, frame)) => {
                let now = Instant::now();
                last[k] = Some(now);
                if k == 0 {
                    readings += 1;
                }
                let unit = probes[k].read(&frame, now);
                let mut s = lock(&shared.states[k]);
                s.unit = unit;
                s.readings += 1;
                s.settled = true;
                s.error = None;
            }
            Ok(Event::Down(k, message)) => {
                last[k] = None;
                probes[k] = Probe::new(&machines[k]);
                mark_offline(&machines[k], &shared.states[k], message.unwrap_or_else(|| "connection closed".into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
        let quiet = |k: usize| last[k].unwrap_or(begun).elapsed() > STALE;
        if quiet(0) {
            break Err(format!("no reading for {} s", STALE.as_secs()));
        }
        // A machine read through the head that went quiet is offline until it gives a reading again.
        for k in 1..n {
            let s = lock(&shared.states[k]);
            if quiet(k) && (s.unit.online || !s.settled) {
                drop(s);
                mark_offline(&machines[k], &shared.states[k], format!("no reading for {} s", STALE.as_secs()));
            }
        }
        // The Windows script stops when these newlines stop coming.
        if let Some(w) = stdin.as_mut() {
            if w.write_all(b"\n").and_then(|_| w.flush()).is_err() {
                stdin = None;
            }
        }
    };
    drop(stdin);
    let ended = matches!(result, Ok(())) && !shared.stop.load(Ordering::SeqCst);
    let status = lock(&shared.child).take().map(|mut c| {
        // Output closed: ssh is ending by itself; let it, to learn how it ended.
        let end = Instant::now() + if ended { Duration::from_secs(2) } else { Duration::ZERO };
        while Instant::now() < end && matches!(c.try_wait(), Ok(None)) {
            thread::sleep(Duration::from_millis(20));
        }
        let _ = c.kill();
        c.wait()
    });
    // A helper of ssh's (a ProxyCommand) may keep stderr open; do not wait for it long.
    let message = erx.recv_timeout(Duration::from_secs(1)).ok().flatten();
    let result = match result {
        Err(e) => Err(e),
        Ok(()) if shared.stop.load(Ordering::SeqCst) => Ok(()),
        Ok(()) => match status {
            Some(Ok(s)) if s.success() => Ok(()),
            Some(Ok(s)) => Err(message.unwrap_or_else(|| format!("ssh ended with {s}"))),
            _ => Err(message.unwrap_or_else(|| "connection closed".into())),
        },
    };
    for s in &shared.states {
        lock(s).readings = 0;
    }
    (result, readings)
}

#[derive(Debug, PartialEq)]
enum Event {
    /// The k-th machine of the link gave a reading: the lines between `@@frame` and `@@end`.
    Reading(usize, Vec<String>),
    /// The head lost the k-th machine, with the last thing said about it.
    Down(usize, Option<String>),
}

/// Sorts the lines into each machine's readings. A line marked `@<k> ` is the
/// k-th machine's; a line without a mark, the machine connected to.
struct Framer {
    frames: Vec<Option<Vec<String>>>,
    said: Vec<Option<String>>,
}

impl Framer {
    fn new(machines: usize) -> Self {
        Self { frames: vec![None; machines], said: vec![None; machines] }
    }

    fn push(&mut self, line: &str) -> Option<Event> {
        let (k, line) = split_mark(line);
        let frame = self.frames.get_mut(k)?;
        match line {
            "@@frame" => *frame = Some(Vec::new()),
            "@@end" => return frame.take().map(|f| Event::Reading(k, f)),
            "@@down" => {
                *frame = None;
                return Some(Event::Down(k, self.said[k].take()));
            }
            _ => match frame {
                Some(f) if f.len() < MAX_LINES => f.push(line.to_string()),
                Some(_) => {}
                // Outside a reading: what ssh on the head said, such as why it could not connect.
                None if !line.trim().is_empty() => self.said[k] = Some(line.trim().chars().take(300).collect()),
                None => {}
            },
        }
        None
    }
}

/// "@2 @@frame" -> (2, "@@frame"); a line without a mark is the first machine's.
fn split_mark(line: &str) -> (usize, &str) {
    line.strip_prefix('@')
        .and_then(|r| r.split_once(' '))
        .and_then(|(k, rest)| Some((k.parse().ok()?, rest)))
        .unwrap_or((0, line))
}

/// Sends each machine's readings as they come.
fn read_events(stdout: ChildStdout, machines: usize, tx: Sender<Event>) {
    let mut r = BufReader::new(stdout);
    let mut framer = Framer::new(machines);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match (&mut r).take(MAX_LINE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&buf);
        let line = text.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']);
        if let Some(e) = framer.push(line) {
            if tx.send(e).is_err() {
                return;
            }
        }
    }
}

/// The last line ssh or the remote side wrote to stderr, such as "Permission denied (publickey).".
fn last_line(stderr: impl Read) -> Option<String> {
    let mut last = None;
    let r = BufReader::new(stderr);
    for line in r.split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if !line.is_empty() && !line.starts_with('<') && !line.starts_with('#') {
            last = Some(line.chars().take(300).collect());
        }
    }
    last
}

/// What ssh runs on the machine: the script, as its shell takes it.
fn remote_command(settings: &MachineSettings) -> String {
    match settings.os {
        Os::Linux => format!("sh -c '{}'", linux_script(&settings.llm_ports, ROUNDS)),
        Os::Windows => format!(
            "powershell -NoLogo -NoProfile -NonInteractive -EncodedCommand {}",
            base64(&windows_script(&settings.llm_ports).encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
        ),
    }
}

/// What the head runs to read itself and, with its own ssh, each machine after
/// it (over a direct cable, say, that the Mac does not reach). Each line goes
/// out marked with its machine's place, "@0 " for the head, "@1 " for the
/// first after it…, and in one write, so that the machines' lines never mix.
/// A machine that drops out is marked "@@down" and tried again five seconds
/// later. When the head's own script ends, by its rounds or a lost connection,
/// it ends the rest. The other machines' scripts go as base64, so no quoting
/// is needed, and run a little longer than the head's.
fn relay_command(machines: &[MachineSettings]) -> String {
    let mut s = String::from(": fleetstrip; ");
    for (k, m) in machines.iter().enumerate().skip(1) {
        let script = base64(linux_script(&m.llm_ports, ROUNDS + 60).as_bytes());
        s += &format!(
            "while :; do ssh -n -T -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 \
             -o LogLevel=ERROR -- \"{dest}\" \"echo {script} | base64 -d | sh\" 2>&1 | sed -u \"s/^/@{k} /\"; \
             echo \"@{k} @@down\"; sleep 5; done & ",
            dest = m.ssh
        );
    }
    s += &format!("{{ {}; }} | sed -u \"s/^/@0 /\"; trap \"\" TERM; kill 0", linux_script(&machines[0].llm_ports, ROUNDS));
    format!("sh -c '{s}'")
}

/// AMD's cards on a machine without nvidia-smi, from what their driver writes
/// in /sys, in a line each as that writes them; without the memory of one that
/// shares the system's. In POSIX sh, without single quotes.
const AMD_CARDS: &str = "v() { cat \"$@\" 2>/dev/null | head -n 1; }; \
     for d in /sys/class/drm/card[0-9]*/device; do u=$(v $d/gpu_busy_percent); [ -n \"$u\" ] || continue; \
     c=$(v $d/hwmon/hwmon*/temp1_input); w=$(v $d/hwmon/hwmon*/power1_average $d/hwmon/hwmon*/power1_input); \
     a=$(v $d/mem_info_vram_total); b=$(v $d/mem_info_vram_used); [ ${a:-0} -ge 2147483648 ] || { a=; b=; }; \
     echo \"$u, ${c:+$((c/1000))}, ${w:+$((w/1000000))}, ${b:+$((b/1048576))}, ${a:+$((a/1048576))}\"; done";

/// Intel's GPU on such a machine: its drivers, i915 and xe, count how long it
/// slept, so that it tells how busy it was from the second round on. The time
/// comes from /proc/uptime, in hundredths of a second.
const INTEL_CARD: &str = "for g in /sys/class/drm/card[0-9]*/gt/gt0/rc6_residency_ms \
     /sys/class/drm/card[0-9]*/device/tile0/gt0/gtidle/idle_residency_ms /sys/class/drm/card[0-9]*/power/rc6_residency_ms; do \
     [ -r $g ] || continue; s=$(cat $g); read n z </proc/uptime; n=${n%.*}${n#*.}0; \
     if [ -n \"$pn\" ] && [ $n -gt $pn ]; then u=$((100-(s-ps)*100/(n-pn))); [ $u -ge 0 ] || u=0; echo \"$u, , , , \"; fi; \
     pn=$n; ps=$s; break; done";

/// One line of POSIX sh, without single quotes, so any login shell passes it to `sh -c '…'`.
fn linux_script(ports: &[u16], rounds: u32) -> String {
    let mut s = format!(
        ": fleetstrip; t=; command -v timeout >/dev/null 2>&1 && t=\"timeout 5\"; i=0; \
         while [ $i -lt {rounds} ]; do \
         echo @@frame; echo @@gpu; $t nvidia-smi {GPU_QUERY} 2>/dev/null || {{ {AMD_CARDS}; {INTEL_CARD}; }}; \
         echo @@cpu; head -n 1 /proc/stat; \
         echo @@mem; grep -E \"^(MemTotal|MemAvailable):\" /proc/meminfo; "
    );
    if !ports.is_empty() {
        let list: Vec<String> = ports.iter().map(u16::to_string).collect();
        // Of the model list only the first id is kept: a short line, which a relay passes whole.
        s += &format!(
            "for p in {}; do \
             if m=$(curl -sf -m 1 http://127.0.0.1:$p/metrics 2>/dev/null); then \
             echo \"@@llm $p\"; printf \"%s\\n\" \"$m\" | grep -E \"{METRICS_PATTERN}\"; fi; \
             if [ $((i % {MODELS_EVERY})) -eq 0 ] && j=$(curl -sf -m 1 http://127.0.0.1:$p/v1/models 2>/dev/null); then \
             echo \"@@models $p\"; printf \"%s\" \"$j\" | grep -oE \"\\\"id\\\" *: *\\\"[^\\\"]*\\\"\" | head -n 1; fi; \
             done; ",
            list.join(" ")
        );
    }
    s += &format!("echo @@end; i=$((i+1)); sleep {INTERVAL}; done");
    s
}

/// Any other GPU on a Windows PC, by the counts Task Manager shows: as busy as
/// its busiest engine, and the memory in use of the $v bytes it has. Of
/// several, the one with the most in use.
const WINDOWS_CARD: &str = "function card{$l='luid_(0x\\w+?_0x[0-9A-F]+)_phys';$m=Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory|sort DedicatedUsage|select -Last 1
if($m.Name -match $l){$id=$matches[1];$b=@{}
Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine|?{$_.Name -like \"*$id*\" -and $_.Name -match 'eng_(\\d+)'}|%{$b[$matches[1]]+=[double]$_.UtilizationPercentage}
$u=[math]::Min(100,[double]($b.Values|measure -Max).Maximum)
if($v -ge 2GB){\"$u, , , $([long]($m.DedicatedUsage/1MB)), $([long]($v/1MB))\"}else{\"$u, , , , \"}}}";

fn windows_script(ports: &[u16]) -> String {
    let list: Vec<String> = ports.iter().map(u16::to_string).collect();
    format!(
        "$ProgressPreference='SilentlyContinue';$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false
$in=[Console]::OpenStandardInput();$buf=New-Object byte[] 256;$rd=$in.ReadAsync($buf,0,256);$beat=[DateTime]::UtcNow
$out=[Console]::Out
$v=((Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\0*').'HardwareInformation.qwMemorySize'|measure -Max).Maximum
{WINDOWS_CARD}
for($i=0;$i -lt {ROUNDS};$i++){{
while($rd.IsCompleted){{if($rd.Result -le 0){{exit 0}};$beat=[DateTime]::UtcNow;$rd=$in.ReadAsync($buf,0,256)}}
if(([DateTime]::UtcNow-$beat).TotalSeconds -gt 10){{exit 0}}
$f=[Collections.Generic.List[string]]::new();$f.Add('@@frame');$f.Add('@@gpu')
$g=@(nvidia-smi {GPU_QUERY});if(!$g){{$g=@(card)}};$g|%{{$f.Add($_)}}
$f.Add('@@cpu');$f.Add([string](Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter \"Name='_Total'\").PercentProcessorTime)
$o=Get-CimInstance Win32_OperatingSystem
$f.Add('@@mem');$f.Add(\"MemTotal: $($o.TotalVisibleMemorySize) kB\");$f.Add(\"MemAvailable: $($o.FreePhysicalMemory) kB\")
foreach($p in @({ports})){{
$m=curl.exe -sf -m 1 \"http://127.0.0.1:$p/metrics\"
if($LASTEXITCODE -eq 0){{$f.Add(\"@@llm $p\");$m|Select-String -CaseSensitive -Pattern '{METRICS_PATTERN}'|%{{$f.Add($_.Line)}}}}
if($i % {MODELS_EVERY} -eq 0){{$j=curl.exe -sf -m 1 \"http://127.0.0.1:$p/v1/models\";if($LASTEXITCODE -eq 0){{$f.Add(\"@@models $p\");$f.Add(($j -join ''))}}}}
}}
$f.Add('@@end');$out.Write(($f -join \"`n\")+\"`n\");$out.Flush()
Start-Sleep -Seconds {INTERVAL}
}}
",
        ports = list.join(",")
    )
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// Turns readings into a `Unit`, remembering what rates and CPU use need.
struct Probe {
    base: Unit,
    ports: Vec<u16>,
    /// A card with its own memory was seen: a brief nvidia-smi failure must not
    /// turn its VRAM into system memory.
    has_vram: bool,
    /// (total, idle) jiffies of the last /proc/stat.
    last_stat: Option<(u64, u64)>,
    llm: HashMap<u16, Endpoint>,
}

#[derive(Default)]
struct Endpoint {
    model: Option<String>,
    /// (time, generated tokens, prompt tokens), oldest first.
    samples: VecDeque<(Instant, f64, f64)>,
    /// Over a longer window: (time, the counters `latency` reads).
    slow: VecDeque<(Instant, [f64; 4])>,
}

#[derive(Default)]
struct Gpu {
    usage: Option<f64>,
    temp: Option<f64>,
    power: Option<f64>,
    vram_used: Option<f64>,
    vram_total: Option<f64>,
}

impl Probe {
    fn new(settings: &MachineSettings) -> Self {
        Self { base: offline(settings, false), ports: settings.llm_ports.clone(), has_vram: false, last_stat: None, llm: HashMap::new() }
    }

    fn read(&mut self, lines: &[String], now: Instant) -> Unit {
        let mut sections: Vec<(&str, &str, Vec<&str>)> = Vec::new();
        for l in lines {
            if let Some(head) = l.strip_prefix("@@") {
                let (name, arg) = head.split_once(' ').unwrap_or((head, ""));
                sections.push((name, arg.trim(), Vec::new()));
            } else if let Some(s) = sections.last_mut() {
                s.2.push(l.as_str());
            }
        }
        let section = |name: &str| sections.iter().find(|s| s.0 == name).map(|s| s.2.as_slice()).unwrap_or(&[]);

        let gpu = parse_gpu(section("gpu"));
        let (mem_total, mem_available) = parse_meminfo(section("mem"));
        let cpu = self.cpu(section("cpu"));
        // A GB10 reports no memory of its own: CPU and GPU share the system's.
        self.has_vram |= gpu.vram_total.is_some();
        let unified = !self.has_vram;
        let mut u = Unit { online: true, unified_memory: unified, ..self.base.clone() };
        u.gpu = gpu.usage;
        u.gpu_temp = gpu.temp.filter(|t| *t > 0.0);
        u.gpu_power = gpu.power;
        u.system_power = if unified && gpu.usage.is_some() { gpu.power.map(|w| w + SPARK_EXTRA_WATTS) } else { None };
        u.cpu = cpu;
        if unified {
            u.mem_total = mem_total;
            u.mem_used = mem_total.zip(mem_available).map(|(t, a)| (t - a).max(0.0));
        } else {
            u.mem_used = gpu.vram_used;
            u.mem_total = gpu.vram_total;
        }
        u.alert = alert(u.gpu_temp, mem_available);

        for (name, arg, body) in &sections {
            let Ok(port) = arg.parse::<u16>() else { continue };
            if *name == "models" {
                if let Some(m) = model_name(&body.join("")) {
                    self.llm.entry(port).or_default().model = Some(m);
                }
            }
        }
        for &port in &self.ports {
            let Some((_, _, body)) = sections.iter().find(|s| s.0 == "llm" && s.1 == port.to_string()) else {
                // Not answering: forget the rate's start, keep the model name.
                if let Some(e) = self.llm.get_mut(&port) {
                    e.samples.clear();
                    e.slow.clear();
                }
                continue;
            };
            let c = parse_metrics(body);
            let e = self.llm.entry(port).or_default();
            let (generating, prefilling) = e.rates(now, c.generated, c.prompt);
            let (ttft, cache_hit) = e.latency(now, &c);
            u.llm.push(Llm {
                model: e.model.clone().unwrap_or_else(|| format!(":{port}")),
                generating,
                prefilling,
                running: c.running.unwrap_or(0.0) as u32,
                waiting: c.waiting.unwrap_or(0.0) as u32,
                ttft,
                cache_hit,
                kv_cache: c.kv_cache.map(|k| k.clamp(0.0, 1.0)),
                context: c.context,
                prompt_total: c.prompt,
                generated_total: c.generated,
            });
        }
        u
    }

    fn cpu(&mut self, lines: &[&str]) -> Option<f64> {
        let line = lines.iter().map(|l| l.trim()).find(|l| !l.is_empty())?;
        if let Some(rest) = line.strip_prefix("cpu ") {
            // user nice system idle iowait irq softirq steal; guest time is already in user.
            let v: Vec<u64> = rest.split_whitespace().take(8).filter_map(|x| x.parse().ok()).collect();
            if v.len() < 5 {
                return None;
            }
            let total: u64 = v.iter().sum();
            let idle = v[3] + v[4];
            let last = self.last_stat.replace((total, idle))?;
            let (dt, di) = (total.checked_sub(last.0)?, idle.checked_sub(last.1)?);
            return (dt > 0).then(|| (100.0 * (dt - di.min(dt)) as f64 / dt as f64).clamp(0.0, 100.0));
        }
        line.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 100.0))
    }
}

impl Endpoint {
    /// Tokens per second generated and prefilled, from the counters' growth.
    fn rates(&mut self, now: Instant, generated: Option<f64>, prompt: Option<f64>) -> (f64, f64) {
        let (g, p) = (generated.unwrap_or(0.0), prompt.unwrap_or(0.0));
        // A counter going down means the server restarted.
        if self.samples.back().is_some_and(|&(_, g0, p0)| g < g0 || p < p0) {
            self.samples.clear();
        }
        self.samples.push_back((now, g, p));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= RATE_WINDOW {
            self.samples.pop_front();
        }
        let &(t0, g0, p0) = self.samples.front().expect("just pushed");
        let dt = now.duration_since(t0).as_secs_f64();
        if dt < 0.5 {
            return (0.0, 0.0);
        }
        (((g - g0) / dt).max(0.0), ((p - p0) / dt).max(0.0))
    }

    /// The mean time to the first token, in seconds, and the share of prompt
    /// tokens served from the cache, over the requests of the last few minutes.
    fn latency(&mut self, now: Instant, c: &Counters) -> (Option<f64>, Option<f64>) {
        if c.ttft_sum.is_none() && c.cached.is_none() {
            return (None, None);
        }
        let cache_of = c.cache_queries.or(c.prompt);
        let v = [c.ttft_sum.unwrap_or(0.0), c.ttft_count.unwrap_or(0.0), c.cached.unwrap_or(0.0), cache_of.unwrap_or(0.0)];
        if self.slow.back().is_some_and(|(_, last)| v.iter().zip(last).any(|(a, b)| a < b)) {
            self.slow.clear();
        }
        self.slow.push_back((now, v));
        while self.slow.len() > 2 && now.duration_since(self.slow[1].0) >= LATENCY_WINDOW {
            self.slow.pop_front();
        }
        let (_, first) = self.slow[0];
        let d: Vec<f64> = v.iter().zip(first).map(|(a, b)| a - b).collect();
        let ttft = (c.ttft_count.is_some() && d[1] > 0.0).then(|| d[0] / d[1]);
        let hit = (c.cached.is_some() && cache_of.is_some() && d[3] > 0.0).then(|| (d[2] / d[3]).clamp(0.0, 1.0));
        (ttft, hit)
    }
}

/// A number from nvidia-smi; "[N/A]" and the like are None.
fn smi_number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn parse_gpu(lines: &[&str]) -> Gpu {
    // Several cards fold into one: busiest, hottest, summed power and memory.
    let mut g = Gpu::default();
    let mut cards = 0;
    let (mut used, mut total, mut memory_known) = (0.0, 0.0, true);
    for l in lines {
        let f: Vec<&str> = l.split(',').collect();
        if f.len() != 5 {
            continue;
        }
        let usage = smi_number(f[0]);
        if usage.is_none() && smi_number(f[1]).is_none() {
            continue;
        }
        cards += 1;
        g.usage = max(g.usage, usage);
        g.temp = max(g.temp, smi_number(f[1]));
        if let Some(w) = smi_number(f[2]) {
            g.power = Some(g.power.unwrap_or(0.0) + w);
        }
        match (smi_number(f[3]), smi_number(f[4])) {
            (Some(u), Some(t)) if t > 0.0 => {
                used += u;
                total += t;
            }
            _ => memory_known = false,
        }
    }
    if cards > 0 && memory_known {
        g.vram_used = Some(used);
        g.vram_total = Some(total);
    }
    g
}

fn max(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// (MemTotal, MemAvailable) in MB.
fn parse_meminfo(lines: &[&str]) -> (Option<f64>, Option<f64>) {
    let kb = |key: &str| {
        lines.iter().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<f64>().ok()).map(|kb| kb / 1024.0)
    };
    (kb("MemTotal:").filter(|t| *t > 0.0), kb("MemAvailable:"))
}

fn alert(gpu_temp: Option<f64>, mem_available: Option<f64>) -> Alert {
    let temp = match gpu_temp {
        Some(t) if t >= TEMP_CRITICAL => Alert::Critical,
        Some(t) if t >= TEMP_WARN => Alert::Warning,
        _ => Alert::None,
    };
    let mem = match mem_available {
        Some(a) if a < MEM_CRITICAL_MB => Alert::Critical,
        Some(a) if a < MEM_WARN_MB => Alert::Warning,
        _ => Alert::None,
    };
    temp.max(mem)
}

#[derive(Default, Debug, PartialEq)]
struct Counters {
    generated: Option<f64>,
    prompt: Option<f64>,
    running: Option<f64>,
    waiting: Option<f64>,
    /// Prompt tokens served from the cache, and (where the server counts them apart) the tokens looked up in it.
    cached: Option<f64>,
    cache_queries: Option<f64>,
    ttft_sum: Option<f64>,
    ttft_count: Option<f64>,
    /// How full the KV cache is, from 0 to 1: the fullest engine's.
    kv_cache: Option<f64>,
    /// Tokens in the context of the requests running.
    context: Option<f64>,
}

/// Sums the series that matter, whatever the server's prefix (`vllm:`, `sglang:`, `llamacpp:`…).
fn parse_metrics(lines: &[&str]) -> Counters {
    let mut c = Counters::default();
    for l in lines {
        let l = l.trim();
        let (name, rest) = match l.find(['{', ' ']) {
            Some(i) if l.as_bytes()[i] == b'{' => match l[i..].find('}') {
                Some(j) => (&l[..i], &l[i + j + 1..]),
                None => continue,
            },
            Some(i) => (&l[..i], &l[i..]),
            None => continue,
        };
        let Some(value) = rest.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()) else {
            continue;
        };
        let short = name.split_once(':').map_or(name, |(_, n)| n);
        if matches!(short, "kv_cache_usage_perc" | "gpu_cache_usage_perc" | "kv_cache_usage_ratio" | "token_usage") {
            c.kv_cache = Some(c.kv_cache.unwrap_or(0.0).max(value));
            continue;
        }
        let slot = match short {
            "generation_tokens_total" | "tokens_predicted_total" => &mut c.generated,
            "prompt_tokens_total" => &mut c.prompt,
            "num_requests_running" | "requests_running" | "num_running_reqs" | "requests_processing" => &mut c.running,
            "num_requests_waiting" | "requests_waiting" | "num_queue_reqs" | "requests_deferred" => &mut c.waiting,
            "prompt_tokens_cached_total" | "prefix_cache_hits_total" => &mut c.cached,
            "prefix_cache_queries_total" => &mut c.cache_queries,
            "time_to_first_token_seconds_sum" => &mut c.ttft_sum,
            "time_to_first_token_seconds_count" => &mut c.ttft_count,
            "context_tokens" => &mut c.context,
            _ => continue,
        };
        *slot = Some(slot.unwrap_or(0.0) + value);
    }
    c
}

/// The first model an OpenAI-style /v1/models lists, without its organisation:
/// from the whole list (Windows), or from its first `"id": "…"` (Linux).
fn model_name(text: &str) -> Option<String> {
    let text = text.trim();
    let id = match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) => v.get("data")?.get(0)?.get("id")?.as_str()?.to_string(),
        Err(_) => {
            let rest = text.strip_prefix("\"id\"")?.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
            rest.split('"').next()?.to_string()
        }
    };
    let id = id.as_str();
    let short = id.trim_end_matches('/').rsplit('/').next().unwrap_or(id);
    (!short.is_empty()).then(|| short.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(os: Os, ports: &[u16]) -> MachineSettings {
        MachineSettings { name: "DGX-Spark0".into(), ssh: "sts@spark0".into(), os, head: true, llm_ports: ports.to_vec(), via: String::new() }
    }

    fn frame(text: &str) -> Vec<String> {
        text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    const SPARK: &str = "
        @@gpu
        97, 71, 115.50, [N/A], [N/A]
        @@cpu
        cpu  1000 0 1000 8000 0 0 0 0 0 0
        @@mem
        MemTotal:       127598640 kB
        MemAvailable:    2500000 kB
        @@llm 8080
        tensorfold:requests_running 2
        tensorfold:requests_waiting 1
        tensorfold:generation_tokens_total 1000
        tensorfold:prompt_tokens_total 50000
        @@models 8080
        {\"object\":\"list\",\"data\":[{\"id\":\"org/DeepSeek-V4.1-Flash\"}]}
    ";

    #[test]
    fn reads_a_spark() {
        let mut p = Probe::new(&machine(Os::Linux, &[8080]));
        let t0 = Instant::now();
        let u = p.read(&frame(SPARK), t0);
        assert!(u.online && u.unified_memory && u.is_head());
        assert_eq!(u.name, "DGX-Spark0");
        assert_eq!((u.gpu, u.gpu_temp, u.gpu_power), (Some(97.0), Some(71.0), Some(115.5)));
        assert_eq!(u.system_power, Some(135.5));
        assert_eq!(u.mem_total, Some(127_598_640.0 / 1024.0));
        assert_eq!(u.mem_used, Some((127_598_640.0 - 2_500_000.0) / 1024.0));
        // CPU use needs two readings.
        assert_eq!(u.cpu, None);
        // Under 3 GB available.
        assert_eq!(u.alert, Alert::Warning);
        assert_eq!(u.llm[0].model, "DeepSeek-V4.1-Flash");
        assert_eq!((u.llm[0].running, u.llm[0].waiting), (2, 1));

        let next = SPARK
            .replace("cpu  1000 0 1000 8000", "cpu  1500 0 1500 8500")
            .replace("generation_tokens_total 1000", "generation_tokens_total 1400")
            .replace("prompt_tokens_total 50000", "prompt_tokens_total 58000")
            .replace("@@models 8080", "")
            .replace("{\"object\":\"list\",\"data\":[{\"id\":\"org/DeepSeek-V4.1-Flash\"}]}", "");
        let u = p.read(&frame(&next), t0 + Duration::from_secs(2));
        assert!((u.cpu.unwrap() - 200.0 / 3.0).abs() < 1e-9);
        assert_eq!(u.llm[0].model, "DeepSeek-V4.1-Flash");
        assert_eq!(u.llm[0].generating, 200.0);
        assert_eq!(u.llm[0].prefilling, 4000.0);
    }

    #[test]
    fn reads_a_windows_pc() {
        let mut p = Probe::new(&MachineSettings { head: false, ..machine(Os::Windows, &[]) });
        let u = p.read(
            &frame("@@gpu\n100, 69.07, 480.04, 31535, 32607\n@@cpu\n4\n@@mem\nMemTotal: 66642292 kB\nMemAvailable: 40262728 kB"),
            Instant::now(),
        );
        assert!(!u.unified_memory && !u.is_head());
        assert_eq!((u.mem_used, u.mem_total), (Some(31535.0), Some(32607.0)));
        assert_eq!(u.cpu, Some(4.0));
        // No estimate for the whole machine: the GPU's power stands in.
        assert_eq!((u.system_power, u.power()), (None, Some(480.04)));
        assert_eq!(u.alert, Alert::None);
        assert!(u.llm.is_empty());
    }

    #[test]
    fn no_gpu_and_a_hot_one() {
        let mut p = Probe::new(&machine(Os::Linux, &[]));
        let u = p.read(&frame("@@gpu\n@@mem\nMemTotal: 1024000 kB\nMemAvailable: 512000 kB"), Instant::now());
        assert!(u.online && u.unified_memory);
        assert_eq!((u.gpu, u.gpu_power, u.system_power), (None, None, None));
        assert_eq!(u.mem_used, Some(500.0));
        assert_eq!(alert(Some(91.0), Some(100_000.0)), Alert::Critical);
        assert_eq!(alert(Some(86.0), Some(100_000.0)), Alert::Warning);
        assert_eq!(alert(None, Some(1000.0)), Alert::Critical);
    }

    #[test]
    fn several_cards_fold_into_one() {
        let g = parse_gpu(&["10, 50, 100.0, 1000, 24000", "80, 65, 250.5, 2000, 24000", "NVIDIA-SMI has failed"]);
        assert_eq!((g.usage, g.temp, g.power), (Some(80.0), Some(65.0), Some(350.5)));
        assert_eq!((g.vram_used, g.vram_total), (Some(3000.0), Some(48000.0)));
    }

    #[test]
    fn metrics_of_several_servers() {
        let vllm = parse_metrics(&[
            "vllm:num_requests_running{engine=\"0\",model_name=\"Qwen/Qwen3 8B\"} 3.0",
            "vllm:num_requests_waiting{engine=\"0\",model_name=\"Qwen/Qwen3 8B\"} 0.0",
            "vllm:generation_tokens_total{engine=\"0\"} 100.0",
            "vllm:generation_tokens_total{engine=\"1\"} 50.0",
            "vllm:prompt_tokens_total{engine=\"0\"} 7.0",
        ]);
        let expected = Counters { generated: Some(150.0), prompt: Some(7.0), running: Some(3.0), waiting: Some(0.0), ..Counters::default() };
        assert_eq!(vllm, expected);
        let llama = parse_metrics(&["llamacpp:tokens_predicted_total 9", "llamacpp:requests_processing 1", "llamacpp:requests_deferred 2"]);
        assert_eq!(llama, Counters { generated: Some(9.0), prompt: None, running: Some(1.0), waiting: Some(2.0), ..Counters::default() });
        let sglang = parse_metrics(&["sglang:num_running_reqs{model_name=\"m\"} 4", "sglang:num_queue_reqs{model_name=\"m\"} 5"]);
        assert_eq!((sglang.running, sglang.waiting), (Some(4.0), Some(5.0)));
    }

    #[test]
    fn latency_cache_and_kv_of_several_servers() {
        let tensorfold = parse_metrics(&[
            "tensorfold:prompt_tokens_cached_total 62818671",
            "tensorfold:time_to_first_token_seconds_sum 1643.5",
            "tensorfold:time_to_first_token_seconds_count 1711",
            "tensorfold:context_tokens 4096",
            "tensorfold:max_context_tokens 1048576",
        ]);
        assert_eq!((tensorfold.cached, tensorfold.ttft_count, tensorfold.context), (Some(62818671.0), Some(1711.0), Some(4096.0)));
        let vllm = parse_metrics(&[
            "vllm:kv_cache_usage_perc{engine=\"0\"} 0.25",
            "vllm:kv_cache_usage_perc{engine=\"1\"} 0.5",
            "vllm:prefix_cache_hits_total{engine=\"0\"} 30",
            "vllm:prefix_cache_queries_total{engine=\"0\"} 40",
        ]);
        // The fullest engine's cache, not the sum.
        assert_eq!((vllm.kv_cache, vllm.cached, vllm.cache_queries), (Some(0.5), Some(30.0), Some(40.0)));
        assert_eq!(parse_metrics(&["llamacpp:kv_cache_usage_ratio 0.3"]).kv_cache, Some(0.3));
        assert_eq!(parse_metrics(&["sglang:token_usage{model_name=\"m\"} 0.7"]).kv_cache, Some(0.7));
    }

    /// As `sh` reads it on the machines, with a folder of the test's own for /sys/class/drm.
    #[cfg(unix)]
    #[test]
    fn other_cards_are_read_where_there_is_no_nvidia_smi() {
        let dir = std::env::temp_dir().join(format!("fleetstrip-amd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = [
            ("card0/device/gpu_busy_percent", "4"),
            ("card0/device/mem_info_vram_total", "536870912"),
            ("card0/device/mem_info_vram_used", "1"),
            ("card1/device/gpu_busy_percent", "91"),
            ("card1/device/hwmon/hwmon3/temp1_input", "66000"),
            ("card1/device/hwmon/hwmon3/power1_average", "302000000"),
            ("card1/device/mem_info_vram_total", "25753026560"),
            ("card1/device/mem_info_vram_used", "2147483648"),
            ("card1-DP-1/status", "connected"),
        ];
        let read = |script: &str| {
            assert!(!script.contains('\''));
            let out = std::process::Command::new("sh").arg("-c").arg(script.replace("/sys/class/drm", dir.to_str().unwrap())).output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(read(&format!("{AMD_CARDS}; {INTEL_CARD}")), "");
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("{text}\n")).unwrap();
        }
        let said = read(&format!("no-such-nvidia-smi 2>/dev/null || {{ {AMD_CARDS}; }}"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(said, "4, , , , \n91, 66, 302, 2048, 24560\n");
        let g = parse_gpu(&[said.lines().last().unwrap()]);
        assert_eq!((g.usage, g.temp, g.power, g.vram_used, g.vram_total), (Some(91.0), Some(66.0), Some(302.0), Some(2048.0), Some(24560.0)));
        // Intel's, asleep for half a second of two: not to be told in the first round.
        let intel = |up: &str, asleep: &str| {
            let path = dir.join("card0/gt/gt0/rc6_residency_ms");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("{asleep}\n")).unwrap();
            std::fs::write(dir.join("uptime"), format!("{up} 99.99\n")).unwrap();
        };
        intel("5000.10", "7000");
        let script = INTEL_CARD.replace("/proc/uptime", "/sys/class/drm/uptime");
        let next = "printf 7500 >/sys/class/drm/card0/gt/gt0/rc6_residency_ms; printf \"5002.10 1\\n\" >/sys/class/drm/uptime";
        let said = read(&format!("{script}; {next}; {script}"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(said, "75, , , , \n");
        // One that shares the system's memory tells of none.
        assert_eq!(parse_gpu(&["4, , , , "]).vram_total, None);
    }

    /// The remote filter keeps all of them, and not a histogram's buckets: as `grep -E` reads it on the machines.
    #[cfg(unix)]
    #[test]
    fn the_remote_filter_keeps_them() {
        let lines = [
            "tensorfold:prompt_tokens_cached_total 1",
            "vllm:time_to_first_token_seconds_sum{a=\"b\"} 1",
            "vllm:time_to_first_token_seconds_count 1",
            "tensorfold:context_tokens 0",
            "vllm:kv_cache_usage_perc 0.1",
            "vllm:gpu_cache_usage_perc 0.1",
            "llamacpp:kv_cache_usage_ratio 0",
            "sglang:token_usage 0",
            "vllm:prefix_cache_queries_total 3",
            "vllm:prefix_cache_hits_total 3",
            "vllm:generation_tokens_total 3",
            "vllm:time_to_first_token_seconds_bucket{le=\"0.1\"} 4",
            "tensorfold:session_table_tokens 2327494",
        ];
        let out = std::process::Command::new("grep")
            .args(["-E", METRICS_PATTERN])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write;
                child.stdin.take().unwrap().write_all(lines.join("\n").as_bytes())?;
                child.wait_with_output()
            })
            .unwrap();
        let kept = String::from_utf8(out.stdout).unwrap();
        let kept: Vec<&str> = kept.lines().collect();
        assert_eq!(kept, lines[..11]);
    }

    #[test]
    fn latency_is_taken_over_the_last_requests() {
        let mut e = Endpoint::default();
        let t = Instant::now();
        let at = |sum: f64, count: f64, cached: f64, prompt: f64| Counters {
            prompt: Some(prompt),
            cached: Some(cached),
            ttft_sum: Some(sum),
            ttft_count: Some(count),
            ..Counters::default()
        };
        assert_eq!(e.latency(t, &at(100.0, 100.0, 0.0, 0.0)), (None, None));
        let (ttft, hit) = e.latency(t + Duration::from_secs(2), &at(103.0, 102.0, 900.0, 1000.0));
        assert_eq!((ttft, hit), (Some(1.5), Some(0.9)));
        // No request since: nothing to say, rather than an old figure.
        let later = t + LATENCY_WINDOW + Duration::from_secs(10);
        e.latency(later, &at(103.0, 102.0, 900.0, 1000.0));
        assert_eq!(e.latency(later + Duration::from_secs(2), &at(103.0, 102.0, 900.0, 1000.0)), (None, None));
        // A server without these counters.
        assert_eq!(Endpoint::default().latency(t, &Counters { prompt: Some(5.0), ..Counters::default() }), (None, None));
    }

    #[test]
    fn rates_survive_a_restart_and_use_a_window() {
        let mut e = Endpoint::default();
        let t = Instant::now();
        let s = |n: u64| t + Duration::from_secs(n);
        assert_eq!(e.rates(t, Some(0.0), Some(0.0)), (0.0, 0.0));
        assert_eq!(e.rates(s(2), Some(100.0), Some(0.0)), (50.0, 0.0));
        assert_eq!(e.rates(s(4), Some(100.0), Some(0.0)), (25.0, 0.0));
        assert_eq!(e.rates(s(6), Some(100.0), Some(0.0)), (100.0 / 6.0, 0.0));
        // The window moves on: the burst at 2 s ages out.
        assert_eq!(e.rates(s(8), Some(100.0), Some(0.0)), (0.0, 0.0));
        assert_eq!(e.rates(s(10), Some(5.0), Some(0.0)), (0.0, 0.0));
        assert_eq!(e.rates(s(12), Some(25.0), Some(0.0)), (10.0, 0.0));
    }

    #[test]
    fn scripts_pass_through_any_shell() {
        let linux = remote_command(&machine(Os::Linux, &[8080, 8000]));
        let inner = linux.strip_prefix("sh -c '").and_then(|s| s.strip_suffix('\'')).unwrap();
        assert!(!inner.contains(['\'', '\n', '!']));
        assert!(inner.contains("for p in 8080 8000; do"));
        assert!(!remote_command(&machine(Os::Linux, &[])).contains("curl"));
        let windows = remote_command(&machine(Os::Windows, &[8888]));
        // cmd.exe takes at most 8191 characters.
        assert!(windows.len() < 8000, "{}", windows.len());
        assert!(windows_script(&[8888]).contains("foreach($p in @(8888))"));
    }

    fn worker(n: u32, via: &str) -> MachineSettings {
        MachineSettings { name: format!("DGX-Spark{n}"), ssh: format!("DGX-Spark{n}"), via: via.into(), ..Default::default() }
    }

    #[test]
    fn machines_read_through_a_head_follow_it() {
        let pc = MachineSettings { name: "RTX5090".into(), ssh: "pc".into(), os: Os::Windows, ..Default::default() };
        let list = vec![
            worker(1, "DGX-Spark0"),
            machine(Os::Linux, &[8080]),
            pc,
            worker(2, "DGX-Spark0"),
            // Left out: no such machine, through Windows, a destination the head's shell would misread.
            worker(3, "DGX-Spark9"),
            worker(4, "RTX5090"),
            MachineSettings { ssh: "x$(reboot)".into(), ..worker(5, "DGX-Spark0") },
        ];
        let names: Vec<Vec<String>> = links_of(&list).iter().map(|l| l.iter().map(MachineSettings::display_name).collect()).collect();
        assert_eq!(names, vec![vec!["DGX-Spark0", "DGX-Spark1", "DGX-Spark2"], vec!["RTX5090"]]);
    }

    #[test]
    fn the_head_runs_each_script_and_marks_its_lines() {
        let machines = vec![machine(Os::Linux, &[8080]), worker(1, "DGX-Spark0"), worker(2, "DGX-Spark0")];
        let command = relay_command(&machines);
        let inner = command.strip_prefix("sh -c '").and_then(|s| s.strip_suffix('\'')).unwrap();
        assert!(!inner.contains(['\'', '\n', '!']));
        assert!(inner.contains("-- \"DGX-Spark1\" \"echo "));
        assert!(inner.contains("sed -u \"s/^/@2 /\"; echo \"@2 @@down\"; sleep 5; done & "));
        assert!(inner.contains(&base64(linux_script(&[], ROUNDS + 60).as_bytes())));
        assert!(inner.ends_with("done; } | sed -u \"s/^/@0 /\"; trap \"\" TERM; kill 0"));
    }

    #[test]
    fn marked_lines_go_to_their_machine() {
        let mut f = Framer::new(3);
        let lines = [
            "@1 @@frame",
            "@0 @@frame",
            "@1 @@gpu",
            "@0 @@llm 8080",
            "@1 @@end",
            "@0 tensorfold:requests_running 2",
            "@0 @@end",
            "@2 ssh: connect to host 10.100.210.2 port 22: No route to host",
            "@2 @@down",
            "@7 @@frame",
        ];
        let events: Vec<Event> = lines.iter().filter_map(|l| f.push(l)).collect();
        assert_eq!(
            events,
            vec![
                Event::Reading(1, vec!["@@gpu".into()]),
                Event::Reading(0, vec!["@@llm 8080".into(), "tensorfold:requests_running 2".into()]),
                Event::Down(2, Some("ssh: connect to host 10.100.210.2 port 22: No route to host".into())),
            ]
        );
        // Without marks, everything is the machine connected to.
        let mut f = Framer::new(1);
        assert_eq!(f.push("@@frame"), None);
        assert_eq!(f.push("@@llm 8080"), None);
        assert_eq!(f.push("@@end"), Some(Event::Reading(0, vec!["@@llm 8080".into()])));
        assert_eq!(split_mark("@@llm 8080"), (0, "@@llm 8080"));
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn model_names() {
        assert_eq!(model_name("{\"data\":[{\"id\":\"Qwen/Qwen3-8B\"}]}").as_deref(), Some("Qwen3-8B"));
        assert_eq!(model_name("{\"data\":[]}"), None);
        assert_eq!(model_name("not json"), None);
        assert_eq!(model_name("\"id\":\"org/DeepSeek-V4.1-Flash\"").as_deref(), Some("DeepSeek-V4.1-Flash"));
        assert_eq!(model_name("\"id\" : \"llama\"").as_deref(), Some("llama"));
    }
}
