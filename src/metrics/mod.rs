//! Readings of this machine, sampled once a second.

use std::collections::VecDeque;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(windows)]
mod wddm;

#[cfg(target_os = "linux")]
mod drm;

#[cfg(not(target_os = "macos"))]
mod gpu;
#[cfg(not(target_os = "macos"))]
mod nvml;

/// Bytes a second each way; 0 when a port or a disk went, and its count with it.
#[cfg(not(target_os = "macos"))]
fn rates(last: Option<(u64, u64)>, now: (u64, u64), dt: f64) -> (f64, f64) {
    let Some(last) = last.filter(|_| dt > 0.0) else { return (0.0, 0.0) };
    let rate = |was: u64, is: u64| if is >= was { (is - was) as f64 / dt } else { 0.0 };
    (rate(last.0, now.0), rate(last.1, now.1))
}

/// "NVIDIA_DGX_Spark" by NVIDIA -> "DGX Spark". None for what boards say that nobody named.
#[cfg(not(target_os = "macos"))]
fn model(vendor: &str, product: &str) -> Option<String> {
    let product = product.trim().replace('_', " ");
    let short = product.strip_prefix(vendor.trim()).unwrap_or(&product).trim();
    let unnamed = short.is_empty() || ["system product name", "to be filled", "default string"].iter().any(|u| short.to_lowercase().starts_with(u));
    (!unnamed).then(|| short.to_string())
}

/// The last `capacity` values of one reading, oldest first.
#[derive(Clone, Debug)]
pub struct History {
    values: VecDeque<f64>,
    capacity: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(120)
    }
}

impl History {
    pub fn new(capacity: usize) -> Self {
        Self { values: VecDeque::with_capacity(capacity), capacity }
    }

    pub fn add(&mut self, v: f64) {
        if self.values.len() == self.capacity {
            self.values.pop_front();
        }
        self.values.push_back(v);
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = f64> + '_ {
        self.values.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn max(&self) -> f64 {
        self.values.iter().copied().fold(0.0, f64::max)
    }
}

/// A kind of CPU core. Apple Silicon has two or three; elsewhere all cores are one group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreKind {
    Super,
    Performance,
    Efficiency,
    All,
}

#[derive(Clone, Debug)]
pub struct CoreGroup {
    pub kind: CoreKind,
    /// Percent busy per core.
    pub loads: Vec<f64>,
}

/// Everything shown about this machine. Bytes for sizes, bytes per second for rates.
#[derive(Clone, Debug)]
pub struct LocalSnapshot {
    pub model: String,
    pub chip: String,
    pub uptime: f64,
    pub cpu: f64,
    pub gpu: f64,
    /// Fastest cluster first.
    pub groups: Vec<CoreGroup>,
    pub load_average: f64,
    pub gpu_cores: u32,
    pub gpu_memory: f64,
    /// Of a GPU with memory of its own: what it is called, all its memory, its
    /// temperature and the watts it draws. Empty and 0 for any other.
    pub gpu_name: String,
    pub gpu_memory_total: f64,
    pub gpu_temp: f64,
    pub gpu_power: f64,
    pub mem_total: f64,
    pub mem_app: f64,
    pub mem_wired: f64,
    pub mem_compressed: f64,
    pub swap: f64,
    /// 1 normal, 2 warning, 4 critical.
    pub mem_pressure: i32,
    pub net_down: f64,
    pub net_up: f64,
    pub disk_total: f64,
    pub disk_free: f64,
    pub disk_read: f64,
    pub disk_write: f64,
    pub chip_temp: f64,
    pub ssd_temp: f64,
    pub power: f64,
    pub fan: f64,
    pub cpu_history: History,
    pub gpu_history: History,
    pub down_history: History,
    pub up_history: History,
}

impl Default for LocalSnapshot {
    fn default() -> Self {
        Self {
            model: "Mac".into(),
            chip: "Apple".into(),
            uptime: 0.0,
            cpu: 0.0,
            gpu: 0.0,
            groups: Vec::new(),
            load_average: 0.0,
            gpu_cores: 0,
            gpu_memory: 0.0,
            gpu_name: String::new(),
            gpu_memory_total: 0.0,
            gpu_temp: 0.0,
            gpu_power: 0.0,
            mem_total: 0.0,
            mem_app: 0.0,
            mem_wired: 0.0,
            mem_compressed: 0.0,
            swap: 0.0,
            mem_pressure: 1,
            net_down: 0.0,
            net_up: 0.0,
            disk_total: 0.0,
            disk_free: 0.0,
            disk_read: 0.0,
            disk_write: 0.0,
            chip_temp: 0.0,
            ssd_temp: 0.0,
            power: 0.0,
            fan: 0.0,
            cpu_history: History::default(),
            gpu_history: History::default(),
            down_history: History::default(),
            up_history: History::default(),
        }
    }
}

impl LocalSnapshot {
    /// Takes what was read of the GPU called `name`.
    #[cfg(not(target_os = "macos"))]
    fn read_gpu(&mut self, name: &str, r: &gpu::Reading) {
        self.gpu = r.usage.min(100.0);
        self.gpu_memory = r.memory;
        if !r.unified {
            if self.gpu_name.is_empty() {
                self.gpu_name = gpu::short(name);
            }
            (self.gpu_memory_total, self.gpu_temp, self.gpu_power) = (r.memory_total, r.temperature, r.watts);
        }
    }

    pub fn mem_used(&self) -> f64 {
        self.mem_app + self.mem_wired + self.mem_compressed
    }

    pub fn mem_percent(&self) -> f64 {
        if self.mem_total > 0.0 { 100.0 * self.mem_used() / self.mem_total } else { 0.0 }
    }

    pub fn disk_percent(&self) -> f64 {
        if self.disk_total > 0.0 { 100.0 * (self.disk_total - self.disk_free) / self.disk_total } else { 0.0 }
    }
}

/// Takes one reading per call to `sample`; rates are measured between calls.
pub struct Sampler {
    inner: imp::Sampler,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        Self { inner: imp::Sampler::new() }
    }

    pub fn sample(&mut self) {
        self.inner.sample();
    }

    pub fn now(&self) -> &LocalSnapshot {
        &self.inner.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_the_newest() {
        let mut h = History::new(3);
        for v in 1..=5 {
            h.add(v as f64);
        }
        assert_eq!(h.values().collect::<Vec<_>>(), vec![3.0, 4.0, 5.0]);
        assert_eq!(h.max(), 5.0);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_machine_goes_by_its_product_name() {
        assert_eq!(model("NVIDIA\n", "NVIDIA_DGX_Spark\n").as_deref(), Some("DGX Spark"));
        assert_eq!(model("ASUS", "System Product Name"), None);
        assert_eq!(model("", ""), None);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_count_that_fell_gives_no_rate() {
        assert_eq!(rates(Some((0, 100)), (50, 0), 0.5), (100.0, 0.0));
        assert_eq!(rates(None, (50, 0), 0.5), (0.0, 0.0));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn only_a_gpu_with_memory_of_its_own_tells_how_full_it_is() {
        let own = gpu::Reading { usage: 40.0, temperature: 60.0, watts: 300.0, memory: 8e9, memory_total: 32e9, ..Default::default() };
        let mut m = LocalSnapshot::default();
        m.read_gpu("NVIDIA GeForce RTX 5090", &own);
        assert_eq!((m.gpu_name.as_str(), m.gpu_memory, m.gpu_memory_total, m.gpu_temp, m.gpu_power), ("RTX 5090", 8e9, 32e9, 60.0, 300.0));
        let mut m = LocalSnapshot::default();
        m.read_gpu("NVIDIA GB10", &gpu::Reading { unified: true, memory_total: 0.0, ..own });
        assert_eq!((m.gpu_name.as_str(), m.gpu, m.gpu_memory, m.gpu_memory_total, m.gpu_power), ("", 40.0, 8e9, 0.0, 0.0));
    }
}
