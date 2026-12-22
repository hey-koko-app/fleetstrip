//! Other machines, read over SSH.

pub mod ssh;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alert {
    #[default]
    None,
    Warning,
    Critical,
}

/// One LLM server. Rates are in tokens per second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Llm {
    pub model: String,
    pub generating: f64,
    pub prefilling: f64,
    pub running: u32,
    pub waiting: u32,
    /// The mean time to the first token over the last few minutes' requests, in seconds.
    pub ttft: Option<f64>,
    /// The share of prompt tokens served from the cache over the last few minutes, 0 to 1.
    pub cache_hit: Option<f64>,
    /// How full the KV cache is, 0 to 1, where the server says.
    pub kv_cache: Option<f64>,
    /// Tokens in the context of the requests running, where the server says.
    pub context: Option<f64>,
    /// Tokens read in and written out since the server started, where it counts them.
    pub prompt_total: Option<f64>,
    pub generated_total: Option<f64>,
}

impl Llm {
    /// All the tokens it has read in and written out since it started.
    pub fn total(&self) -> Option<f64> {
        match (self.prompt_total, self.generated_total) {
            (None, None) => None,
            (p, g) => Some(p.unwrap_or(0.0) + g.unwrap_or(0.0)),
        }
    }
}

/// One machine. Readings are None when the source does not report them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unit {
    pub id: String,
    pub name: String,
    /// Shares one memory between CPU and GPU (DGX Spark); otherwise the GPU has its own.
    pub unified_memory: bool,
    pub role: String,
    pub online: bool,
    pub gpu: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub gpu_power: Option<f64>,
    /// The whole machine's power in watts. For a Spark an estimate: GPU + 20 W for
    /// the network card and the rest.
    pub system_power: Option<f64>,
    pub cpu: Option<f64>,
    /// MB.
    pub mem_used: Option<f64>,
    pub mem_total: Option<f64>,
    pub alert: Alert,
    pub llm: Vec<Llm>,
}

impl Unit {
    pub fn mem_percent(&self) -> Option<f64> {
        match (self.mem_used, self.mem_total) {
            (Some(u), Some(t)) if t > 0.0 => Some(100.0 * u / t),
            _ => None,
        }
    }

    pub fn is_head(&self) -> bool {
        self.role == "head"
    }

    /// Whole-machine power when known, otherwise the GPU's.
    pub fn power(&self) -> Option<f64> {
        self.system_power.or(self.gpu_power)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fleet {
    pub units: Vec<Unit>,
}

impl Fleet {
    pub fn online_count(&self) -> usize {
        self.units.iter().filter(|u| u.online).count()
    }

    /// Sum of each machine's whole-machine power (its GPU power where that is all we know).
    pub fn power(&self) -> f64 {
        self.units.iter().filter_map(Unit::power).sum()
    }

    pub fn llm(&self) -> impl Iterator<Item = &Llm> {
        self.units.iter().flat_map(|u| u.llm.iter())
    }
}
