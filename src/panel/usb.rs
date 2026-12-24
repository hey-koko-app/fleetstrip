//! A panel's USB interface with a bulk endpoint each way.

use super::{Channel, PanelError};
use nusb::transfer::{Buffer, Bulk, In, Out};
use nusb::{DeviceInfo, Endpoint, Interface, MaybeFuture};
use std::time::Duration;

const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// The size of the endpoints' packets, which a read has to be a multiple of.
const PACKET: usize = 512;

pub struct Pipe {
    _interface: Interface,
    out: Endpoint<Bulk, Out>,
    input: Endpoint<Bulk, In>,
    /// How many bytes go in one transfer.
    block: usize,
}

impl Pipe {
    /// Claims the panel's first interface that has the endpoints.
    pub fn open(info: &DeviceInfo, block: usize) -> Result<Self, PanelError> {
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
        Ok(Self { _interface: interface, out, input, block })
    }

    /// Cancels whatever is still queued so the endpoints are clean, and passes the error on.
    fn fail(&mut self, error: PanelError) -> PanelError {
        self.out.cancel_all();
        self.input.cancel_all();
        while self.out.pending() > 0 && self.out.wait_next_complete(Duration::from_millis(500)).is_some() {}
        while self.input.pending() > 0 && self.input.wait_next_complete(Duration::from_millis(500)).is_some() {}
        error
    }

    /// An empty packet, which tells the end of a transfer that fills its last packet.
    pub fn end(&mut self) -> Result<(), PanelError> {
        self.out.submit(Buffer::new(0));
        self.flush()
    }

    fn flush(&mut self) -> Result<(), PanelError> {
        while self.out.pending() > 0 {
            match self.out.wait_next_complete(WRITE_TIMEOUT) {
                Some(c) => c.status.map_err(|e| self.fail(PanelError::Usb(e.to_string())))?,
                None => return Err(self.fail(PanelError::NoReply)),
            }
        }
        Ok(())
    }
}

impl Channel for Pipe {
    fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
        for block in data.chunks(self.block) {
            self.out.submit(Buffer::from(block.to_vec()));
        }
        self.flush()
    }

    fn read(&mut self, most: usize, timeout: Duration) -> Result<Vec<u8>, PanelError> {
        self.input.submit(Buffer::new(most.next_multiple_of(PACKET)));
        match self.input.wait_next_complete(timeout) {
            Some(c) => {
                c.status.map_err(|e| self.fail(PanelError::Usb(e.to_string())))?;
                let mut v = c.buffer.into_vec();
                v.truncate(c.actual_len);
                Ok(v)
            }
            None => Err(self.fail(PanelError::NoReply)),
        }
    }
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
