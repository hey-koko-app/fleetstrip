//! USB LCD panels: which are plugged in, and sending pictures to one of them.
//! See docs/protocol.md for the wire formats.

mod bulk;
mod f5;
mod hid;
mod ly;
pub mod models;
mod usb;

use crate::i18n::Strings;
use crate::platform::HidDevice;
use models::{Identity, KNOWN, Wire};
use nusb::MaybeFuture;
use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelError {
    /// No supported panel is plugged in.
    NotFound,
    /// Plugged in, but another program holds it (another monitor app, for example).
    Busy,
    /// The USB interface lacks the bulk endpoints the protocol needs.
    NoEndpoints,
    /// The panel answered the handshake in a way we do not understand.
    BadReply,
    /// The panel gave a model and kind that are not known.
    UnknownModel(u8, u8),
    /// The panel did not answer in time.
    NoReply,
    /// The picture is larger than the firmware accepts.
    TooLarge(usize),
    /// The USB transfer itself failed.
    Usb(String),
}

impl PanelError {
    /// The error in the user's language, for the menu.
    pub fn localized(&self, s: &Strings) -> String {
        match self {
            PanelError::NotFound => s.panel_searching.to_string(),
            PanelError::Busy => s.err_busy.to_string(),
            PanelError::NoEndpoints => s.err_no_endpoints.to_string(),
            PanelError::BadReply => s.err_bad_reply.to_string(),
            PanelError::UnknownModel(model, kind) => (s.err_unknown_model)(*model, *kind),
            PanelError::NoReply => s.err_no_reply.to_string(),
            PanelError::TooLarge(_) => s.err_too_large.to_string(),
            PanelError::Usb(e) => (s.err_usb)(e),
        }
    }
}

impl fmt::Display for PanelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PanelError::NotFound => write!(f, "panel not found"),
            PanelError::Busy => write!(f, "panel is held by another program"),
            PanelError::NoEndpoints => write!(f, "panel interface has no bulk endpoints"),
            PanelError::BadReply => write!(f, "unexpected handshake reply"),
            PanelError::UnknownModel(model, kind) => write!(f, "panel model {model}, kind {kind} is not known"),
            PanelError::NoReply => write!(f, "panel did not reply"),
            PanelError::TooLarge(n) => write!(f, "picture of {n} bytes is too large"),
            PanelError::Usb(e) => write!(f, "USB error: {e}"),
        }
    }
}

impl std::error::Error for PanelError {}

/// The largest JPEG picture the panels' firmware accepts.
pub const MAX_JPEG: usize = 450_000;

/// Bytes to a panel and back, over whatever the system reaches it by.
pub trait Channel {
    fn write(&mut self, data: &[u8]) -> Result<(), PanelError>;
    /// The next bytes the panel sends, `most` at most; `NoReply` if none come in time.
    fn read(&mut self, most: usize, timeout: Duration) -> Result<Vec<u8>, PanelError>;
}

/// Sends pictures the way one family of panels takes them.
trait Driver {
    fn send(&mut self, picture: &[u8]) -> Result<(), PanelError>;
}

/// A panel plugged in, which may be connected to.
pub struct Found {
    /// What the settings call it: its USB ID, "0416:5302", and "#2" after that
    /// for the second of the same.
    pub id: String,
    wire: Wire,
    info: nusb::DeviceInfo,
}

impl Found {
    /// What to call it before it said its name.
    pub fn name(id: &str) -> String {
        format!("USB LCD {id}")
    }
}

/// Where a device is plugged in, for the same order each time.
fn port(info: &nusb::DeviceInfo) -> impl Ord + use<> {
    #[cfg(target_os = "macos")]
    return info.location_id();
    #[cfg(not(target_os = "macos"))]
    return (info.bus_id().to_string(), info.port_chain().to_vec());
}

/// The panels plugged in, in the order of `KNOWN`.
pub fn list() -> Result<Vec<Found>, PanelError> {
    let mut devices: Vec<nusb::DeviceInfo> = nusb::list_devices().wait().map_err(|e| PanelError::Usb(e.to_string()))?.collect();
    devices.sort_by_key(port);
    let mut found = Vec::new();
    for (vendor, product, wire) in KNOWN {
        let same = devices.iter().filter(|d| (d.vendor_id(), d.product_id()) == (vendor, product));
        for (n, info) in same.enumerate() {
            found.push(Found { id: id(vendor, product, n), wire, info: info.clone() });
        }
    }
    Ok(found)
}

fn id(vendor: u16, product: u16, n: usize) -> String {
    let number = if n > 0 { format!("#{}", n + 1) } else { String::new() };
    format!("{vendor:04x}:{product:04x}{number}")
}

/// A panel connected.
pub struct Panel {
    /// As `Found` has it.
    pub id: String,
    /// The device as it was plugged in then: another once it was unplugged and plugged in again.
    device: nusb::DeviceId,
    pub identity: Identity,
    driver: Box<dyn Driver>,
}

impl Panel {
    /// Takes hold of the panel and has it say what it is.
    pub fn connect(found: &Found) -> Result<Panel, PanelError> {
        fn boxed<D: Driver + 'static>((driver, identity): (D, Identity)) -> (Box<dyn Driver>, Identity) {
            (Box::new(driver), identity)
        }
        let info = &found.info;
        let hid = || HidDevice::open(info);
        let (driver, identity) = match found.wire {
            Wire::Ly | Wire::Ly1 => boxed(ly::Ly::connect(usb::Pipe::open(info, ly::BLOCK)?, found.wire)?),
            Wire::Bulk => boxed(bulk::BulkPanel::connect(usb::Pipe::open(info, bulk::BLOCK)?)?),
            Wire::Hid => boxed(hid::HidPanel::connect(hid()?)?),
            // Some of these are HID devices, others have an interface of their own.
            Wire::F5 => match hid() {
                Err(PanelError::NoEndpoints) => boxed(f5::F5Panel::connect(usb::Pipe::open(info, bulk::BLOCK)?)?),
                device => boxed(f5::F5Panel::connect(device?)?),
            },
        };
        Ok(Panel { id: found.id.clone(), device: info.id(), identity, driver })
    }

    /// Whether this is still the panel found, and not the same one plugged in anew.
    pub fn is(&self, found: &Found) -> bool {
        self.id == found.id && self.device == found.info.id()
    }

    /// Sends one picture, encoded and turned as `identity` asks.
    pub fn send(&mut self, picture: &[u8]) -> Result<(), PanelError> {
        if self.identity.encoding == models::Encoding::Jpeg && picture.len() >= MAX_JPEG {
            return Err(PanelError::TooLarge(picture.len()));
        }
        self.driver.send(picture)
    }
}

/// Bytes as hex digits, as serial numbers are written.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_panel_of_the_same_kind_gets_a_number() {
        assert_eq!(id(0x0416, 0x5302, 0), "0416:5302");
        assert_eq!(id(0x87AD, 0x70DB, 1), "87ad:70db#2");
    }
}
