//! Placeholder sampler so the crate builds on Windows. The port fills this in.

use super::LocalSnapshot;

pub struct Sampler {
    pub now: LocalSnapshot,
}

impl Sampler {
    pub fn new() -> Self {
        Self { now: LocalSnapshot { model: "Computer".into(), chip: String::new(), ..Default::default() } }
    }

    pub fn sample(&mut self) {}
}
