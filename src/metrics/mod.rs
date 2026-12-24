//! Readings of this machine, sampled once a second.

use std::collections::VecDeque;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod nvml;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod other;
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
use other as imp;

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
}
