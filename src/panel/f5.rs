//! Small panels on coolers that take raw pictures of a fixed size, each
//! acknowledged (USB 0416:5406, 0418:5303 and 0418:5304). Written from the
//! protocol as others describe it, and not tried on a panel yet.

use super::models::{Identity, Wire};
use super::{Channel, Driver, PanelError};
use std::time::Duration;

const HEADER: usize = 16;
const REPLY: usize = 1024;
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);

pub struct F5Panel<C> {
    channel: C,
}

/// The header of a question (`command` 0) or a picture (1) followed by `length` bytes.
fn header(command: u8, length: usize) -> [u8; HEADER] {
    let mut h = [0xF5, command, 1, 0, 0xBC, 0xFF, 0xB6, 0xC8, 0, 0, 0, 0, 0, 0, 0, 0];
    h[12..].copy_from_slice(&(length as u32).to_le_bytes());
    h
}

fn read_hello(r: &[u8]) -> Result<Identity, PanelError> {
    if r.len() < 14 || !matches!(r[0], 0x36 | 0x65 | 0x66) {
        return Err(PanelError::BadReply);
    }
    let model = r[0] - 1;
    Identity::of(Wire::F5, model, 0, Some(super::hex(&r[10..14])), None).ok_or(PanelError::UnknownModel(model, 0))
}

impl<C: Channel> F5Panel<C> {
    pub fn connect(mut channel: C) -> Result<(Self, Identity), PanelError> {
        let mut hello = header(0, REPLY).to_vec();
        hello.resize(HEADER + REPLY, 0);
        channel.write(&hello)?;
        let identity = read_hello(&channel.read(REPLY, REPLY_TIMEOUT)?)?;
        Ok((Self { channel }, identity))
    }
}

impl<C: Channel> Driver for F5Panel<C> {
    fn send(&mut self, picture: &[u8]) -> Result<(), PanelError> {
        let mut packet = Vec::with_capacity(HEADER + picture.len());
        packet.extend_from_slice(&header(1, picture.len()));
        packet.extend_from_slice(picture);
        self.channel.write(&packet)?;
        self.channel.read(HEADER, REPLY_TIMEOUT).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_byte_of_the_reply_tells_the_model() {
        let mut r = vec![0u8; 1024];
        r[0] = 0x65;
        r[10..14].copy_from_slice(&[1, 2, 3, 0xAF]);
        let id = read_hello(&r).unwrap();
        assert_eq!((id.model, id.size, id.serial.as_deref()), (100, (320, 320), Some("010203AF")));
        r[0] = 0x36;
        assert_eq!(read_hello(&r).unwrap().size, (320, 240));
        r[0] = 0x37;
        assert_eq!(read_hello(&r), Err(PanelError::BadReply));
    }

    #[test]
    fn a_header_says_what_follows() {
        assert_eq!(header(1, 204_800), [0xF5, 1, 1, 0, 0xBC, 0xFF, 0xB6, 0xC8, 0, 0, 0, 0, 0, 0x20, 3, 0]);
    }
}
