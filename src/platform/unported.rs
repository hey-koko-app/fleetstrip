//! Placeholders for what only Linux has besides macOS, so the crate builds on Windows.

use super::{FaceSource, Faces, FontSet};
use std::path::PathBuf;

/// The fonts named are not looked for yet: the ports fill this in.
pub fn font_set(_fonts: &crate::config::FontSettings) -> FontSet {
    let path = PathBuf::from("C:\\Windows\\Fonts\\msyh.ttc");
    let face = path.exists().then_some(FaceSource { path, index: 0, weight: None });
    FontSet { latin: [face.clone(), face.clone(), face.clone()], languages: vec![[face.clone(), face.clone(), face]] }
}

/// The system is not asked for fonts yet: the ports fill this in.
pub fn fallback_faces(_c: char) -> Option<Faces> {
    None
}

/// The family name of an installed font, as the system writes it. None: not looked for yet.
pub fn font_family(_name: &str) -> Option<String> {
    None
}

/// No HID devices yet: panels that are one are found, but not driven.
pub enum HidDevice {}

impl HidDevice {
    pub fn open(_info: &nusb::DeviceInfo) -> Result<Self, crate::panel::PanelError> {
        Err(crate::panel::PanelError::NoEndpoints)
    }
}

impl crate::panel::Channel for HidDevice {
    fn write(&mut self, _data: &[u8]) -> Result<(), crate::panel::PanelError> {
        match *self {}
    }

    fn read(&mut self, _most: usize, _timeout: std::time::Duration) -> Result<Vec<u8>, crate::panel::PanelError> {
        match *self {}
    }
}
