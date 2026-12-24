//! HID devices, for the USB panels that are one: the kernel keeps their
//! interface for itself and passes on whole reports through /dev/hidraw*.
//! Those belong to root unless a udev rule says otherwise:
//! packaging/linux/60-fleetstrip.rules.

use crate::panel::{Channel, PanelError};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct HidDevice {
    file: File,
    /// The number of the report and the report, as hidraw takes them.
    buffer: Vec<u8>,
}

/// The hidraw node of the USB device at `usb` in sysfs.
fn node(usb: &Path) -> Option<PathBuf> {
    let usb = usb.canonicalize().ok()?;
    let nodes = std::fs::read_dir("/sys/class/hidraw").ok()?;
    nodes.flatten().filter_map(|n| n.path().canonicalize().ok()).find(|n| n.starts_with(&usb))
}

/// The most bytes a report to the device has, by its report descriptor. None
/// if it takes none.
fn output_size(descriptor: &[u8]) -> Option<usize> {
    let (mut size, mut count, mut bits) = (0u32, 0u32, 0u32);
    let mut rest = descriptor;
    while let Some((&head, after)) = rest.split_first() {
        // The low bits say how long the item's value is, the others what it is.
        let len = [0, 1, 2, 4][(head & 3) as usize];
        let value = after.get(..len)?.iter().rev().fold(0u32, |v, &b| v << 8 | b as u32);
        match head & 0xFC {
            0x74 => size = value,
            0x94 => count = value,
            0x90 => bits = bits.saturating_add(size.saturating_mul(count)),
            _ => {}
        }
        rest = &after[len..];
    }
    (8..=8 * 16_384).contains(&bits).then_some(bits as usize / 8)
}

impl HidDevice {
    /// Opens the USB device `info` as a HID device; `NoEndpoints` if it is none.
    pub fn open(info: &nusb::DeviceInfo) -> Result<Self, PanelError> {
        let node = node(info.sysfs_path()).ok_or(PanelError::NoEndpoints)?;
        let descriptor = std::fs::read(node.join("device/report_descriptor")).map_err(failed)?;
        let report = output_size(&descriptor).ok_or(PanelError::NoEndpoints)?;
        let path = Path::new("/dev").join(node.file_name().ok_or(PanelError::NoEndpoints)?);
        let file = OpenOptions::new().read(true).write(true).open(&path).map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied => PanelError::Usb(format!("no permission to use {}: it takes a udev rule, see docs/linux.md", path.display())),
            _ => failed(e),
        })?;
        // Two programs sending pictures at once would mix their parts up; this keeps another FleetStrip away.
        // SAFETY: an open descriptor.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.kind() == ErrorKind::WouldBlock { PanelError::Busy } else { failed(e) });
        }
        Ok(Self { file, buffer: vec![0; report + 1] })
    }
}

fn failed(e: std::io::Error) -> PanelError {
    PanelError::Usb(e.to_string())
}

impl Channel for HidDevice {
    fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
        for report in data.chunks(self.buffer.len() - 1) {
            // The panels have one report, without a number: a 0 goes before it.
            let whole = &mut self.buffer[..report.len() + 1];
            whole[1..].copy_from_slice(report);
            let sent = self.file.write(whole).map_err(failed)?;
            if sent < whole.len() {
                return Err(PanelError::Usb(format!("{sent} of {} bytes sent", whole.len())));
            }
        }
        Ok(())
    }

    fn read(&mut self, most: usize, timeout: Duration) -> Result<Vec<u8>, PanelError> {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let mut wait = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one descriptor, open, in a place of its own.
            let ready = unsafe { libc::poll(&mut wait, 1, left.as_millis().min(60_000) as i32) };
            if ready < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(failed(e));
            }
            if ready == 0 {
                return Err(PanelError::NoReply);
            }
            let mut reply = vec![0; most];
            let n = self.file.read(&mut reply).map_err(failed)?;
            reply.truncate(n);
            return Ok(reply);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_descriptor_tells_the_size_of_a_report() {
        // The 1280 x 480 Trofeo Vision's: 36 bytes in, 512 out, 8 of a feature.
        let panel = [
            0x06, 0x06, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x96, 0x24, 0x00, 0x09, 0x01, 0x81, 0x02, 0x96,
            0x00, 0x02, 0x09, 0x01, 0x91, 0x02, 0x95, 0x08, 0x09, 0x01, 0xB1, 0x02, 0xC0,
        ];
        assert_eq!(output_size(&panel), Some(512));
        assert_eq!(output_size(&panel[..20]), None);
        assert_eq!(output_size(&[0x96, 0x00]), None);
        assert_eq!(output_size(&[]), None);
    }
}
