//! Panels that take JPEG pictures in numbered chunks: the Trofeo Vision 11.3"
//! and 9.16" (USB 0416:5408, "LY"), and 0416:5409 ("LY1"), which differs a
//! little. A panel goes back to its logo two to three seconds after the last
//! picture.

use super::models::{Identity, Wire};
use super::usb::Pipe;
use super::{Channel, Driver, PanelError};
use std::time::Duration;

const CHUNK: usize = 512;
const HEADER: usize = 16;
const BODY: usize = CHUNK - HEADER;
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
/// How many bytes go in one transfer.
pub const BLOCK: usize = 4096;

pub struct Ly {
    pipe: Pipe,
    wire: Wire,
}

/// What a handshake reply says.
#[derive(Debug, PartialEq, Eq)]
enum Hello {
    Ready(Option<Identity>),
    /// Still starting up: ask again shortly.
    Starting,
    /// Not a reply this protocol knows.
    Unknown,
}

fn read_hello(wire: Wire, r: &[u8]) -> Hello {
    if r.len() < 45 || r[0] != 3 || r[1] != 0xFF {
        return Hello::Unknown;
    }
    match r[8] {
        1 => {}
        2 => return Hello::Starting,
        _ => return Hello::Unknown,
    }
    let u32_at = |o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
    let id = &r[16..20];
    let serial = (!id.iter().all(|&b| b == 0) && !id.iter().all(|&b| b == 0xFF)).then(|| super::hex(id));
    let (model, kind) = match wire {
        Wire::Ly1 => (49u8.wrapping_add(r[20]), r[22]),
        _ => (64u8.wrapping_add(if r[20] <= 3 { 1 } else { r[20] }), r[22].wrapping_add(1)),
    };
    // Every panel seen gives its size so; sizes no panel has are not believed.
    let (width, height) = (u32_at(24), u32_at(28).saturating_sub(r[44] as u32));
    let reported = ((100..=4096).contains(&width) && (100..=4096).contains(&height)).then_some((width, height));
    Hello::Ready(Identity::of(wire, model, kind, serial, reported))
}

impl Ly {
    /// Performs the handshake with the panel at the other end of `pipe`.
    pub fn connect(mut pipe: Pipe, wire: Wire) -> Result<(Self, Identity), PanelError> {
        let mut hello = vec![0u8; if wire == Wire::Ly1 { 512 } else { 2048 }];
        hello[0] = 0x02;
        hello[1] = 0xFF;
        hello[8] = 0x01;
        for _ in 0..5 {
            pipe.write(&hello)?;
            match read_hello(wire, &pipe.read(CHUNK, REPLY_TIMEOUT)?) {
                Hello::Ready(Some(identity)) => return Ok((Self { pipe, wire }, identity)),
                Hello::Starting => std::thread::sleep(Duration::from_millis(200)),
                Hello::Ready(None) | Hello::Unknown => break,
            }
        }
        Err(PanelError::BadReply)
    }
}

impl Driver for Ly {
    /// Sends one picture and waits for the panel's acknowledgement.
    fn send(&mut self, picture: &[u8]) -> Result<(), PanelError> {
        self.pipe.write(&frame(picture, self.wire))?;
        self.pipe.read(CHUNK, REPLY_TIMEOUT).map(|_| ())
    }
}

/// Cuts a JPEG into 512-byte chunks: a 16-byte header, then 496 bytes of picture.
/// The chunk count is padded to a multiple of four with empty chunks, but not for LY1.
fn frame(jpeg: &[u8], wire: Wire) -> Vec<u8> {
    let (mark, multiple) = if wire == Wire::Ly1 { (2, 1) } else { (1, 4) };
    let total = jpeg.len();
    let count = total / BODY + 1;
    let mut buf = vec![0u8; count.next_multiple_of(multiple) * CHUNK];
    for i in 0..count {
        let c = &mut buf[i * CHUNK..(i + 1) * CHUNK];
        let start = (i * BODY).min(total);
        let n = BODY.min(total - start);
        c[0] = 0x01;
        c[1] = 0xFF;
        c[2..6].copy_from_slice(&(total as u32).to_le_bytes());
        c[6..8].copy_from_slice(&(n as u16).to_le_bytes());
        c[8] = mark;
        c[9..11].copy_from_slice(&(count as u16).to_le_bytes());
        c[11..13].copy_from_slice(&(i as u16).to_le_bytes());
        c[HEADER..HEADER + n].copy_from_slice(&jpeg[start..start + n]);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_carry_size_count_and_index() {
        let jpeg: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let f = frame(&jpeg, Wire::Ly);
        // 1000 / 496 + 1 = 3 chunks, padded to 4.
        assert_eq!(f.len(), 4 * CHUNK);
        assert_eq!(&f[0..2], &[0x01, 0xFF]);
        assert_eq!(u32::from_le_bytes(f[2..6].try_into().unwrap()), 1000);
        assert_eq!(u16::from_le_bytes(f[6..8].try_into().unwrap()), 496);
        assert_eq!(u16::from_le_bytes(f[9..11].try_into().unwrap()), 3);
        let last = &f[2 * CHUNK..3 * CHUNK];
        assert_eq!(u16::from_le_bytes(last[6..8].try_into().unwrap()), 1000 - 2 * 496);
        assert_eq!(u16::from_le_bytes(last[11..13].try_into().unwrap()), 2);
        assert_eq!(&last[HEADER..HEADER + 8], &jpeg[992..1000]);
        assert!(f[3 * CHUNK..].iter().all(|&b| b == 0));
    }

    /// A reply as the 11.3" panel gives it, with this serial.
    fn reply(serial: [u8; 4]) -> Vec<u8> {
        let mut r = vec![0u8; 512];
        r[0] = 3;
        r[1] = 0xFF;
        r[8] = 1;
        r[16..20].copy_from_slice(&serial);
        r[20] = 5;
        r[22] = 1;
        r[24..28].copy_from_slice(&1920u32.to_le_bytes());
        r[28..32].copy_from_slice(&440u32.to_le_bytes());
        r
    }

    #[test]
    fn the_handshake_tells_model_kind_and_serial() {
        let ready = |wire, r: &[u8]| match read_hello(wire, r) {
            Hello::Ready(Some(id)) => id,
            other => panic!("{other:?}"),
        };
        let id = ready(Wire::Ly, &reply([0x0A, 0x1B, 0x2C, 0x3D]));
        assert_eq!((id.model, id.kind, id.size), (69, 2, (1920, 440)));
        assert_eq!(id.name(), "Trofeo Vision 11.3\"");
        assert_eq!(id.serial.as_deref(), Some("0A1B2C3D"));
        assert_eq!(ready(Wire::Ly, &reply([0; 4])).serial, None);
        // A model not known goes by the size it gives.
        let mut other = reply([1; 4]);
        other[20] = 30;
        other[28..32].copy_from_slice(&500u32.to_le_bytes());
        other[44] = 20;
        assert_eq!(ready(Wire::Ly, &other).size, (1920, 480));
        // LY1 counts its models and kinds from elsewhere.
        other[20] = 14;
        let id = ready(Wire::Ly1, &other);
        assert_eq!((id.model, id.kind, id.size), (63, 1, (1600, 720)));
        let mut starting = reply([1; 4]);
        starting[8] = 2;
        assert_eq!(read_hello(Wire::Ly, &starting), Hello::Starting);
        assert_eq!(read_hello(Wire::Ly, &[3, 0xFF]), Hello::Unknown);
    }

    #[test]
    fn ly1_marks_its_chunks_and_pads_nothing() {
        let f = frame(&[7u8; 1000], Wire::Ly1);
        assert_eq!((f.len(), f[8]), (3 * CHUNK, 2));
    }

    #[test]
    fn an_exact_multiple_still_gets_a_final_chunk() {
        let f = frame(&vec![7u8; 2 * BODY], Wire::Ly);
        assert_eq!(u16::from_le_bytes(f[9..11].try_into().unwrap()), 3);
    }
}
