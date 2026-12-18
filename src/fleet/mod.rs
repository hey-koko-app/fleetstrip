//! Other machines, read from a fleet source. The first source is sparkDash.

pub mod sparkdash;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alert {
    #[default]
    None,
    Warning,
    Critical,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Llm {
    pub model: String,
    pub generating: f64,
    pub prefilling: f64,
    pub running: u32,
    pub waiting: u32,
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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fleet {
    pub units: Vec<Unit>,
}

impl Fleet {
    pub fn online_count(&self) -> usize {
        self.units.iter().filter(|u| u.online).count()
    }

    pub fn gpu_power(&self) -> f64 {
        self.units.iter().filter_map(|u| u.gpu_power).sum()
    }

    pub fn llm(&self) -> impl Iterator<Item = &Llm> {
        self.units.iter().flat_map(|u| u.llm.iter())
    }
}
