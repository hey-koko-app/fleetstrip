//! Panels that take whole pictures as HID reports (USB 0416:5302): the Trofeo
//! Vision of 1280 x 480, and small ones on coolers. The panel does not
//! acknowledge pictures.

use super::models::{Encoding, Identity, Wire};
use super::{Channel, Driver, PanelError};
use std::time::Duration;

const MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];
const HEADER: usize = 20;
/// Pictures are padded to whole reports of this size.
const REPORT: usize = 512;
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);

pub struct HidPanel<C> {
    channel: C,
    size: (u32, u32),
    encoding: Encoding,
}

impl<C: Channel> HidPanel<C> {
    pub fn connect(mut channel: C) -> Result<(Self, Identity), PanelError> {
        let mut hello = [0u8; REPORT];
        hello[..4].copy_from_slice(&MAGIC);
        hello[12] = 1;
        let mut problem = PanelError::NoReply;
        for _ in 0..3 {
            channel.write(&hello)?;
            match channel.read(REPORT, REPLY_TIMEOUT) {
                Ok(r) => match read_hello(&r) {
                    Ok(identity) => return Ok((Self { channel, size: identity.size, encoding: identity.encoding }, identity)),
                    Err(e) => problem = e,
                },
                // Just plugged in, it may not listen yet.
                Err(PanelError::NoReply) => {}
                Err(e) => return Err(e),
            }
            if matches!(problem, PanelError::UnknownModel(..)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(problem)
    }
}

fn read_hello(r: &[u8]) -> Result<Identity, PanelError> {
    if r.len() < HEADER || r[..4] != MAGIC || r[12] != 1 {
        return Err(PanelError::BadReply);
    }
    let serial = (r.len() >= 36 && r[16] == 0x10).then(|| super::hex(&r[20..36]));
    let (model, kind) = (r[5], r[4]);
    Identity::of(Wire::Hid, model, kind, serial, None).ok_or(PanelError::UnknownModel(model, kind))
}

fn packet(size: (u32, u32), encoding: Encoding, picture: &[u8]) -> Vec<u8> {
    // Raw pictures are always said to be 240 x 320, whatever the panel's size.
    let (raw, (w, h)) = if encoding == Encoding::Jpeg { (0, size) } else { (1, (240, 320)) };
    let mut p = Vec::with_capacity((HEADER + picture.len()).next_multiple_of(REPORT));
    p.extend_from_slice(&MAGIC);
    p.extend_from_slice(&[2, 0, raw, 0]);
    p.extend_from_slice(&(w as u16).to_le_bytes());
    p.extend_from_slice(&(h as u16).to_le_bytes());
    p.extend_from_slice(&[2, 0, 0, 0]);
    p.extend_from_slice(&(picture.len() as u32).to_le_bytes());
    p.extend_from_slice(picture);
    p.resize(p.len().next_multiple_of(REPORT), 0);
    p
}

impl<C: Channel> Driver for HidPanel<C> {
    fn send(&mut self, picture: &[u8]) -> Result<(), PanelError> {
        self.channel.write(&packet(self.size, self.encoding, picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the 1280 x 480 Trofeo Vision answers, with another serial number.
    fn reply() -> Vec<u8> {
        let mut r = vec![0u8; 36];
        r[..6].copy_from_slice(&[0xDA, 0xDB, 0xDC, 0xDD, 1, 0x80]);
        (r[12], r[16]) = (1, 0x10);
        r[20..36].copy_from_slice(&[0xAB; 16]);
        r
    }

    #[test]
    fn the_handshake_tells_the_model() {
        let id = read_hello(&reply()).unwrap();
        assert_eq!((id.model, id.kind, id.size), (128, 1, (1280, 480)));
        assert_eq!(id.serial, Some("AB".repeat(16)));
        let mut other = reply();
        other[5] = 200;
        assert_eq!(read_hello(&other), Err(PanelError::UnknownModel(200, 1)));
        assert_eq!(read_hello(&reply()[..8]), Err(PanelError::BadReply));
    }

    #[test]
    fn a_picture_goes_in_whole_reports_after_its_header() {
        let p = packet((1280, 480), Encoding::Jpeg, &[7; 600]);
        assert_eq!(p.len(), 2 * REPORT);
        assert_eq!(p[..HEADER], [0xDA, 0xDB, 0xDC, 0xDD, 2, 0, 0, 0, 0, 5, 0xE0, 1, 2, 0, 0, 0, 0x58, 2, 0, 0]);
        assert_eq!((p[HEADER], p[HEADER + 599], p[HEADER + 600]), (7, 7, 0));
        let raw = packet((320, 240), Encoding::Rgb565 { big_endian: false }, &[7; 10]);
        assert_eq!(raw[4..12], [2, 0, 1, 0, 240, 0, 64, 1]);
    }

    /// A panel that answers with these replies, one for each question, and keeps what it is sent.
    struct Fake(Vec<Vec<u8>>, Vec<u8>);

    impl Channel for Fake {
        fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
            self.1.extend_from_slice(data);
            Ok(())
        }
        fn read(&mut self, _most: usize, _timeout: Duration) -> Result<Vec<u8>, PanelError> {
            if self.0.is_empty() { Err(PanelError::NoReply) } else { Ok(self.0.remove(0)) }
        }
    }

    #[test]
    fn a_panel_still_starting_is_asked_again() {
        let (mut panel, id) = HidPanel::connect(Fake(vec![vec![0; 36], reply()], Vec::new())).ok().unwrap();
        assert_eq!(id.model, 128);
        assert_eq!(panel.channel.1.len(), 2 * REPORT);
        panel.send(&[1; 10]).unwrap();
        assert_eq!(panel.channel.1.len(), 3 * REPORT);
        assert_eq!(HidPanel::connect(Fake(Vec::new(), Vec::new())).err(), Some(PanelError::NoReply));
    }
}
