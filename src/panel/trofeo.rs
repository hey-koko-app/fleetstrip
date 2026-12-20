//! Thermalright Trofeo Vision panels (USB 0416:5408, "LY" protocol): the panel
//! takes JPEG pictures over a vendor-specific bulk interface and goes back to
//! its logo two to three seconds after the last one.

use super::{MAX_JPEG, PanelError};
use nusb::transfer::{Buffer, Bulk, In, Out};
use nusb::{Endpoint, Interface, MaybeFuture};
use std::time::Duration;

pub const VENDOR: u16 = 0x0416;
pub const PRODUCT: u16 = 0x5408;

const CHUNK: usize = 512;
const HEADER: usize = 16;
const BODY: usize = CHUNK - HEADER;
const WRITE: usize = 4096;
const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const READ_TIMEOUT: Duration = Duration::from_secs(2);

pub struct TrofeoPanel {
    _interface: Interface,
    out: Endpoint<Bulk, Out>,
    input: Endpoint<Bulk, In>,
    pub identity: Identity,
}

/// What a panel says about itself in its handshake reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// 69 is the Trofeo Vision 11.3".
    pub model: u32,
    /// Which kind of the model: 1 for the 11.3" Trofeo Vision.
    pub variant: u8,
    /// Eight hex digits, as Thermalright's app shows them; None when the panel gives none.
    pub serial: Option<String>,
    /// What the panel reports. The 11.3" glass shows 1920 x 400 of its 1920 x 440.
    pub reported: (u32, u32),
}

impl Identity {
    /// The product's name, for the panels whose model and kind are known.
    pub fn name(&self) -> Option<&'static str> {
        match (self.model, self.variant) {
            (69, 1) => Some("Trofeo Vision 11.3\""),
            _ => None,
        }
    }
}

/// What a handshake reply says.
#[derive(Debug, PartialEq, Eq)]
enum Hello {
    Ready(Identity),
    /// Still starting up: ask again shortly.
    Starting,
    /// Not a reply this protocol knows.
    Unknown,
}

fn read_hello(r: &[u8]) -> Hello {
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
    let serial = (!id.iter().all(|&b| b == 0) && !id.iter().all(|&b| b == 0xFF))
        .then(|| id.iter().map(|b| format!("{b:02X}")).collect());
    Hello::Ready(Identity {
        model: 64 + if r[20] <= 3 { 1 } else { r[20] as u32 },
        variant: r[22],
        serial,
        reported: (u32_at(24), u32_at(28).saturating_sub(r[44] as u32)),
    })
}

impl TrofeoPanel {
    /// Finds the panel, claims its interface and performs the handshake.
    pub fn connect() -> Result<Self, PanelError> {
        let info = nusb::list_devices()
            .wait()
            .map_err(|e| PanelError::Usb(e.to_string()))?
            .find(|d| d.vendor_id() == VENDOR && d.product_id() == PRODUCT)
            .ok_or(PanelError::NotFound)?;
        let device = info.open().wait().map_err(busy_or_usb)?;
        let number = info.interfaces().next().map(|i| i.interface_number()).unwrap_or(0);
        let interface = device.claim_interface(number).wait().map_err(busy_or_usb)?;

        let (mut out_addr, mut in_addr) = (None, None);
        if let Some(alt) = interface.descriptor() {
            for ep in alt.endpoints() {
                if ep.transfer_type() == nusb::descriptors::TransferType::Bulk {
                    if ep.address() & 0x80 != 0 { in_addr.get_or_insert(ep.address()) } else { out_addr.get_or_insert(ep.address()) };
                }
            }
        }
        let (Some(o), Some(i)) = (out_addr, in_addr) else {
            return Err(PanelError::NoEndpoints);
        };
        let out = interface.endpoint::<Bulk, Out>(o).map_err(busy_or_usb)?;
        let input = interface.endpoint::<Bulk, In>(i).map_err(busy_or_usb)?;
        let mut panel = Self { _interface: interface, out, input, identity: Identity { model: 0, variant: 0, serial: None, reported: (0, 0) } };
        panel.identity = panel.handshake()?;
        Ok(panel)
    }

    fn handshake(&mut self) -> Result<Identity, PanelError> {
        let mut hello = vec![0u8; 2048];
        hello[0] = 0x02;
        hello[1] = 0xFF;
        hello[8] = 0x01;
        for _ in 0..5 {
            self.write(&hello)?;
            match read_hello(&self.read_reply()?) {
                Hello::Ready(identity) => return Ok(identity),
                Hello::Starting => std::thread::sleep(Duration::from_millis(200)),
                Hello::Unknown => break,
            }
        }
        Err(PanelError::BadReply)
    }

    /// Sends one picture and waits for the panel's acknowledgement.
    pub fn send_jpeg(&mut self, jpeg: &[u8]) -> Result<(), PanelError> {
        if jpeg.len() >= MAX_JPEG {
            return Err(PanelError::TooLarge(jpeg.len()));
        }
        self.write(&frame(jpeg))?;
        self.read_reply().map(|_| ())
    }

    fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
        for block in data.chunks(WRITE) {
            self.out.submit(Buffer::from(block.to_vec()));
        }
        while self.out.pending() > 0 {
            match self.out.wait_next_complete(WRITE_TIMEOUT) {
                Some(c) => c.status.map_err(|e| self.fail(PanelError::Usb(e.to_string())))?,
                None => return Err(self.fail(PanelError::NoReply)),
            }
        }
        Ok(())
    }

    fn read_reply(&mut self) -> Result<Vec<u8>, PanelError> {
        self.input.submit(Buffer::new(512));
        match self.input.wait_next_complete(READ_TIMEOUT) {
            Some(c) => {
                c.status.map_err(|e| self.fail(PanelError::Usb(e.to_string())))?;
                let mut v = c.buffer.into_vec();
                v.truncate(c.actual_len);
                Ok(v)
            }
            None => Err(self.fail(PanelError::NoReply)),
        }
    }

    /// Cancels whatever is still queued so the endpoints are clean, and passes the error on.
    fn fail(&mut self, error: PanelError) -> PanelError {
        self.out.cancel_all();
        self.input.cancel_all();
        while self.out.pending() > 0 && self.out.wait_next_complete(Duration::from_millis(500)).is_some() {}
        while self.input.pending() > 0 && self.input.wait_next_complete(Duration::from_millis(500)).is_some() {}
        error
    }
}

/// Cuts a JPEG into 512-byte chunks: a 16-byte header, then 496 bytes of picture.
/// The chunk count is padded to a multiple of four with empty chunks.
pub fn frame(jpeg: &[u8]) -> Vec<u8> {
    let total = jpeg.len();
    let count = total / BODY + 1;
    let padded = count.div_ceil(4) * 4;
    let mut buf = vec![0u8; padded * CHUNK];
    for i in 0..count {
        let c = &mut buf[i * CHUNK..(i + 1) * CHUNK];
        let start = (i * BODY).min(total);
        let n = BODY.min(total - start);
        c[0] = 0x01;
        c[1] = 0xFF;
        c[2..6].copy_from_slice(&(total as u32).to_le_bytes());
        c[6..8].copy_from_slice(&(n as u16).to_le_bytes());
        c[8] = 0x01;
        c[9..11].copy_from_slice(&(count as u16).to_le_bytes());
        c[11..13].copy_from_slice(&(i as u16).to_le_bytes());
        c[HEADER..HEADER + n].copy_from_slice(&jpeg[start..start + n]);
    }
    buf
}

fn busy_or_usb(e: impl std::fmt::Display) -> PanelError {
    let s = e.to_string();
    let lower = s.to_lowercase();
    if lower.contains("busy") || lower.contains("exclusive") || lower.contains("access") || lower.contains("in use") {
        PanelError::Busy
    } else {
        PanelError::Usb(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_carry_size_count_and_index() {
        let jpeg: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let f = frame(&jpeg);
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
        let Hello::Ready(id) = read_hello(&reply([0x0A, 0x1B, 0x2C, 0x3D])) else { panic!("not ready") };
        assert_eq!(id.model, 69);
        assert_eq!(id.variant, 1);
        assert_eq!(id.name(), Some("Trofeo Vision 11.3\""));
        assert_eq!(id.serial.as_deref(), Some("0A1B2C3D"));
        assert_eq!(id.reported, (1920, 440));
        let Hello::Ready(id) = read_hello(&reply([0; 4])) else { panic!("not ready") };
        assert_eq!(id.serial, None);
        let mut starting = reply([1; 4]);
        starting[8] = 2;
        assert_eq!(read_hello(&starting), Hello::Starting);
        assert_eq!(read_hello(&[3, 0xFF]), Hello::Unknown);
    }

    #[test]
    fn an_exact_multiple_still_gets_a_final_chunk() {
        let f = frame(&vec![7u8; 2 * BODY]);
        assert_eq!(u16::from_le_bytes(f[9..11].try_into().unwrap()), 3);
    }
}
