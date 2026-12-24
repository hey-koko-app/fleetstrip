//! What Linux and Windows have in common: placeholders, mostly, for what is on macOS only so far.

use std::path::Path;

pub fn edit_keys() {}

pub fn keep_awake() -> Option<Box<dyn std::any::Any>> {
    None
}

/// Not yet: videos and animated pictures are read on macOS only, for now.
pub struct Video;

impl Video {
    pub fn open(_path: &Path, _size: (u32, u32), _fit: bool, _from: f64) -> Option<Video> {
        None
    }

    pub fn next(&mut self, _from: f64) -> Option<(f64, (Vec<u8>, u32, u32))> {
        None
    }
}
