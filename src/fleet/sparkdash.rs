//! Reads the machines of a running sparkDash through its REST API.
//! Only GET requests: nothing in sparkDash is ever changed.

use super::{Alert, Fleet, Llm, Unit};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(2);

#[derive(Default)]
struct State {
    address: Option<String>,
    fleet: Option<Fleet>,
    misses: u32,
}

/// Polls sparkDash every two seconds on its own thread.
#[derive(Clone)]
pub struct Client {
    state: Arc<Mutex<State>>,
}

enum Failure {
    /// Nothing is listening: sparkDash has been closed.
    NotRunning,
    /// Anything else, which may be a short hiccup.
    Other,
}

impl Client {
    pub fn start(address: Option<String>) -> Self {
        let c = Self { state: Arc::new(Mutex::new(State { address, ..Default::default() })) };
        let worker = c.clone();
        thread::Builder::new()
            .name("sparkdash".into())
            .spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(4)))
                    .max_idle_connections(8)
                    .build()
                    .into();
                loop {
                    worker.refresh(&agent);
                    thread::sleep(POLL);
                }
            })
            .expect("start sparkDash thread");
        c
    }

    /// None while sparkDash is not running or switched off.
    pub fn fleet(&self) -> Option<Fleet> {
        self.state.lock().ok()?.fleet.clone()
    }

    pub fn set_address(&self, address: Option<String>) {
        if let Ok(mut s) = self.state.lock() {
            if s.address != address {
                s.address = address;
                s.fleet = None;
                s.misses = 0;
            }
        }
    }

    /// One poll, also used by the snapshot command.
    pub fn refresh(&self, agent: &ureq::Agent) {
        let Some(base) = self.state.lock().ok().and_then(|s| s.address.clone()) else {
            if let Ok(mut s) = self.state.lock() {
                s.fleet = None;
            }
            return;
        };
        let result = read_fleet(agent, &base, self.fleet().map(|f| f.units).unwrap_or_default());
        let Ok(mut s) = self.state.lock() else { return };
        if s.address.as_deref() != Some(base.as_str()) {
            return; // the address changed while we were reading
        }
        match result {
            Ok(fleet) => {
                s.fleet = Some(fleet);
                s.misses = 0;
            }
            Err(f) => {
                s.misses += 1;
                if matches!(f, Failure::NotRunning) || s.misses >= 3 {
                    s.fleet = None;
                }
            }
        }
    }

    /// A client that polls nothing until `refresh` is called.
    pub fn idle(address: Option<String>) -> Self {
        Self { state: Arc::new(Mutex::new(State { address, ..Default::default() })) }
    }
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).build().into()
}

fn get(agent: &ureq::Agent, url: &str) -> Result<Value, Failure> {
    match agent.get(url).call() {
        Ok(mut r) => r.body_mut().read_json::<Value>().map_err(|_| Failure::Other),
        Err(ureq::Error::ConnectionFailed) => Err(Failure::NotRunning),
        Err(ureq::Error::Io(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Err(Failure::NotRunning),
        Err(_) => Err(Failure::Other),
    }
}

fn read_fleet(agent: &ureq::Agent, base: &str, previous: Vec<Unit>) -> Result<Fleet, Failure> {
    let list = get(agent, &format!("{base}/api/sparks"))?;
    let ids: Vec<String> = list
        .get("sparks")
        .and_then(Value::as_array)
        .ok_or(Failure::Other)?
        .iter()
        .filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    // One request per machine, side by side.
    let units: Vec<Option<Unit>> = thread::scope(|scope| {
        let jobs: Vec<_> = ids
            .iter()
            .map(|id| {
                let url = format!("{base}/api/sparks/{}/metrics", encode(id));
                scope.spawn(move || get(agent, &url).ok().map(|v| parse(&v)))
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    // A machine whose own request failed keeps its last reading.
    let units = ids
        .iter()
        .zip(units)
        .filter_map(|(id, u)| u.or_else(|| previous.iter().find(|p| &p.id == id).cloned()))
        .collect();
    Ok(Fleet { units })
}

fn encode(id: &str) -> String {
    id.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn parse(o: &Value) -> Unit {
    let num = |v: Option<&Value>, k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_f64);
    let m = o.get("metrics");
    let g = m.and_then(|m| m.get("gpu"));
    let unified = m.and_then(|m| m.get("unifiedMemory")).filter(|v| !v.is_null());
    let is_spark = o.get("kind").and_then(Value::as_str) == Some("spark");
    let mut u = Unit {
        id: o.get("id").and_then(Value::as_str).unwrap_or_default().into(),
        name: o.get("name").and_then(Value::as_str).unwrap_or("?").into(),
        unified_memory: is_spark,
        role: o.get("role").and_then(Value::as_str).unwrap_or_default().into(),
        online: o.get("online").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    };
    if !u.online {
        return u;
    }
    u.gpu = num(g, "usage");
    u.gpu_temp = num(g, "temperature").filter(|t| *t > 0.0);
    let power = g.and_then(|g| g.get("power"));
    u.gpu_power = num(power, "draw");
    u.system_power = num(power, "systemDraw").filter(|w| *w > 0.0);
    u.cpu = num(m.and_then(|m| m.get("cpu")), "usage");
    // A Spark shares one memory between CPU and GPU; a PC's card has its own.
    let mem = if is_spark && unified.is_some() { unified } else { g.and_then(|g| g.get("vram")) };
    u.mem_used = num(mem, "used");
    u.mem_total = num(mem, "total");
    for h in o.get("health").and_then(Value::as_array).into_iter().flatten() {
        let level = if h.get("severity").and_then(Value::as_str) == Some("warn") { Alert::Warning } else { Alert::Critical };
        u.alert = u.alert.max(level);
    }
    for l in m.and_then(|m| m.get("llm")).and_then(Value::as_array).into_iter().flatten() {
        if l.get("available").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let id = l.get("modelId").and_then(Value::as_str).unwrap_or_default();
        u.llm.push(Llm {
            model: id.rsplit('/').next().unwrap_or(id).to_string(),
            generating: num(Some(l), "generationTps").unwrap_or(0.0),
            prefilling: num(Some(l), "prefillTps").unwrap_or(0.0),
            running: num(Some(l), "requestsRunning").unwrap_or(0.0) as u32,
            waiting: num(Some(l), "requestsWaiting").unwrap_or(0.0) as u32,
            ..Llm::default()
        });
    }
    u
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_a_spark() {
        let v = json!({
            "id": "spark0", "name": "DGX-Spark0", "kind": "spark", "role": "head", "online": true,
            "health": [{"severity": "warn", "title": "hot"}],
            "metrics": {
                "gpu": {"usage": 97.0, "temperature": 71, "power": {"draw": 115.5, "systemDraw": 141}, "vram": null},
                "cpu": {"usage": 12.5},
                "unifiedMemory": {"used": 100_000, "total": 124_608},
                "llm": [{"available": true, "modelId": "org/DeepSeek-V4.1-Flash", "generationTps": 40.2,
                         "prefillTps": 900, "requestsRunning": 2, "requestsWaiting": 1}]
            }
        });
        let u = parse(&v);
        assert!(u.online && u.unified_memory && u.is_head());
        assert_eq!(u.gpu, Some(97.0));
        assert_eq!(u.gpu_power, Some(115.5));
        assert_eq!(u.system_power, Some(141.0));
        assert_eq!(u.power(), Some(141.0));
        assert_eq!(u.mem_total, Some(124_608.0));
        assert_eq!(u.alert, Alert::Warning);
        assert_eq!(u.llm[0].model, "DeepSeek-V4.1-Flash");
        assert_eq!(u.llm[0].waiting, 1);
    }

    #[test]
    fn a_pc_uses_its_cards_memory_and_offline_has_no_readings() {
        let pc = parse(&json!({"id": "pc", "name": "RTX5090", "kind": "host", "online": true,
            "metrics": {"gpu": {"usage": 3, "vram": {"used": 1012, "total": 32607}}}}));
        assert!(!pc.unified_memory);
        // No system figure: the GPU's power stands in.
        assert_eq!(pc.system_power, None);
        assert_eq!(pc.mem_used, Some(1012.0));
        let off = parse(&json!({"id": "x", "name": "DGX-Spark3", "kind": "spark", "online": false,
            "metrics": {"gpu": {"usage": 50}}}));
        assert_eq!(off.gpu, None);
    }

    #[test]
    fn ids_are_escaped() {
        assert_eq!(encode("spark 0/a"), "spark%200%2Fa");
    }
}
