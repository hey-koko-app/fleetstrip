//! USB LCD panels. See docs/protocol.md for the wire format.

pub mod trofeo;

use crate::i18n::Strings;
use std::fmt;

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
            PanelError::NoReply => write!(f, "panel did not reply"),
            PanelError::TooLarge(n) => write!(f, "picture of {n} bytes is too large"),
            PanelError::Usb(e) => write!(f, "USB error: {e}"),
        }
    }
}

impl std::error::Error for PanelError {}

/// The largest picture the panel firmware accepts.
pub const MAX_JPEG: usize = 450_000;
