//! Panels on coolers that take whole pictures over a bulk endpoint (USB
//! 87AD:70DB). Written from the protocol as others describe it, and not tried
//! on a panel yet.

use super::models::{Encoding, Identity, Wire};
use super::usb::Pipe;
use super::{Channel, Driver, PanelError};
use std::time::Duration;

const MAGIC: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
const HEADER: usize = 64;
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// How many bytes go in one transfer.
pub const BLOCK: usize = 16 * 1024;

pub struct BulkPanel {
    pipe: Pipe,
    size: (u32, u32),
    encoding: Encoding,
}

impl BulkPanel {
    pub fn connect(mut pipe: Pipe) -> Result<(Self, Identity), PanelError> {
        let mut hello = [0u8; HEADER];
        hello[..4].copy_from_slice(&MAGIC);
        hello[56] = 1;
        pipe.write(&hello)?;
        let identity = read_hello(&pipe.read(1024, REPLY_TIMEOUT)?).ok_or(PanelError::BadReply)?;
        Ok((Self { pipe, size: identity.size, encoding: identity.encoding }, identity))
    }
}

fn read_hello(r: &[u8]) -> Option<Identity> {
    if r.len() < 41 || r[24] == 0 {
        return None;
    }
    // Some give a serial number, and say so.
    let serial = (r.len() >= 57 && r[56] == 0x81).then(|| super::hex(&r[48..52]));
    Identity::of(Wire::Bulk, r[24], r[36], serial, None)
}

fn header(size: (u32, u32), encoding: Encoding, length: usize) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..4].copy_from_slice(&MAGIC);
    let kind: u32 = if encoding == Encoding::Jpeg { 2 } else { 3 };
    for (at, value) in [(4, kind), (8, size.0), (12, size.1), (56, 2), (60, length as u32)] {
        h[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    h
}

impl Driver for BulkPanel {
    fn send(&mut self, picture: &[u8]) -> Result<(), PanelError> {
        let mut packet = Vec::with_capacity(HEADER + picture.len());
        packet.extend_from_slice(&header(self.size, self.encoding, picture.len()));
        packet.extend_from_slice(picture);
        self.pipe.write(&packet)?;
        if packet.len() % 512 == 0 { self.pipe.end() } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handshake_tells_the_model() {
        let mut r = vec![0u8; 1024];
        assert_eq!(read_hello(&r), None);
        (r[24], r[36], r[56]) = (11, 5, 0x81);
        r[48..52].copy_from_slice(&[0x0A, 0x1B, 0x2C, 0x3D]);
        let id = read_hello(&r).unwrap();
        assert_eq!((id.model, id.kind, id.size, id.serial.as_deref()), (11, 5, (854, 480), Some("0A1B2C3D")));
    }

    #[test]
    fn the_header_carries_size_encoding_and_length() {
        let h = header((480, 320), Encoding::Rgb565 { big_endian: true }, 0x01020304);
        assert_eq!(h[..16], [0x12, 0x34, 0x56, 0x78, 3, 0, 0, 0, 0xE0, 1, 0, 0, 0x40, 1, 0, 0]);
        assert_eq!(h[56..], [2, 0, 0, 0, 4, 3, 2, 1]);
        assert_eq!(header((1, 1), Encoding::Jpeg, 0)[4], 2);
    }
}
