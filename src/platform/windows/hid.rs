//! HID devices, for the USB panels that are one: Windows keeps their
//! interface for itself and passes on whole reports. It takes no driver and no
//! rights of an administrator.

use super::{Handle, text, texts, wide};
use crate::panel::{Channel, PanelError};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps};
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_InstanceId;
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// How many devices up from a HID device its USB device is looked for: the
/// interface it is on comes between them.
const PARENTS: usize = 3;

pub struct HidDevice {
    file: Handle,
    /// Set when a report was passed on.
    done: Handle,
    /// The number of the report and the report, as Windows takes and gives them.
    output: Vec<u8>,
    input: Vec<u8>,
}

/// The paths to open the HID devices there are.
fn paths() -> Vec<String> {
    // SAFETY: plain values in, and as much room for the list as asked for.
    unsafe {
        let mut hid = std::mem::zeroed();
        HidD_GetHidGuid(&mut hid);
        let mut size = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut size, &hid, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        // One may be plugged in just now.
        let mut list = vec![0u16; size as usize + 1024];
        if CM_Get_Device_Interface_ListW(&hid, null(), list.as_mut_ptr(), list.len() as u32, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        texts(&list)
    }
}

/// Whether the HID device at `path` is of the USB device called `usb`.
fn belongs(path: &str, usb: &str) -> bool {
    let mut id = [0u16; 512];
    let (mut kind, mut size, mut node) = (0, size_of_val(&id) as u32, 0);
    // SAFETY: valid names, and as much room as said.
    unsafe {
        if CM_Get_Device_Interface_PropertyW(wide(path).as_ptr(), &DEVPKEY_Device_InstanceId, &mut kind, id.as_mut_ptr().cast(), &mut size, 0) != CR_SUCCESS
            || CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
        {
            return false;
        }
        for _ in 0..PARENTS {
            let mut parent = 0;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS || CM_Get_Device_IDW(parent, id.as_mut_ptr(), id.len() as u32, 0) != CR_SUCCESS {
                return false;
            }
            if text(&id).eq_ignore_ascii_case(usb) {
                return true;
            }
            node = parent;
        }
    }
    false
}

fn failed() -> PanelError {
    PanelError::Usb(std::io::Error::last_os_error().to_string())
}

impl HidDevice {
    /// Opens the USB device `info` as a HID device; `NoEndpoints` if it is none.
    pub fn open(info: &nusb::DeviceInfo) -> Result<Self, PanelError> {
        let usb = info.instance_id().to_string_lossy();
        // One with several HID devices has its pictures sent to the one that takes the longest reports.
        let mut best: Option<Self> = None;
        let mut problem = PanelError::NoEndpoints;
        for path in paths().iter().filter(|p| belongs(p, &usb)) {
            match Self::open_path(path) {
                Ok(device) if best.as_ref().is_none_or(|b| b.output.len() < device.output.len()) => best = Some(device),
                Ok(_) => {}
                Err(e) => problem = e,
            }
        }
        best.ok_or(problem)
    }

    fn open_path(path: &str) -> Result<Self, PanelError> {
        // Alone: two programs sending pictures at once would mix their parts up.
        // SAFETY: a valid path.
        let file = unsafe { CreateFileW(wide(path).as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED, null_mut()) };
        if file == INVALID_HANDLE_VALUE {
            let e = std::io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) { PanelError::Busy } else { PanelError::Usb(e.to_string()) });
        }
        let file = Handle(file);
        let mut caps = HIDP_CAPS::default();
        // SAFETY: an open HID device; what describes it is freed after it is read.
        unsafe {
            let mut described = 0;
            if !HidD_GetPreparsedData(file.0, &mut described) {
                return Err(failed());
            }
            let status = HidP_GetCaps(described, &mut caps);
            HidD_FreePreparsedData(described);
            if status != HIDP_STATUS_SUCCESS {
                return Err(PanelError::NoEndpoints);
            }
        }
        let (output, input) = (caps.OutputReportByteLength as usize, caps.InputReportByteLength as usize);
        // Mice and the like take no reports, or only a few lights.
        if output <= 8 {
            return Err(PanelError::NoEndpoints);
        }
        // SAFETY: an event without a name, reset by hand.
        let done = unsafe { CreateEventW(null(), 1, 0, null()) };
        if done.is_null() {
            return Err(failed());
        }
        Ok(Self { file, done: Handle(done), output: vec![0; output], input: vec![0; input.max(1)] })
    }

    /// Passes one whole report on, or takes one. The bytes passed.
    fn pass(&mut self, out: bool, timeout: Duration) -> Result<usize, PanelError> {
        let mut n = 0;
        // SAFETY: the buffer and `io` stay until Windows is done with them: every way out waits for that.
        unsafe {
            let mut io: OVERLAPPED = std::mem::zeroed();
            io.hEvent = self.done.0;
            let started = if out {
                WriteFile(self.file.0, self.output.as_ptr(), self.output.len() as u32, null_mut(), &mut io)
            } else {
                ReadFile(self.file.0, self.input.as_mut_ptr(), self.input.len() as u32, null_mut(), &mut io)
            };
            if started == 0 && std::io::Error::last_os_error().raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(failed());
            }
            let late = WaitForSingleObject(self.done.0, timeout.as_millis().min(60_000) as u32) != WAIT_OBJECT_0;
            if late {
                CancelIoEx(self.file.0, &io);
            }
            if GetOverlappedResult(self.file.0, &io, &mut n, 1) == 0 {
                return Err(if late { PanelError::NoReply } else { failed() });
            }
        }
        Ok(n as usize)
    }
}

impl Channel for HidDevice {
    fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
        for report in data.chunks(self.output.len() - 1) {
            // The panels have one report, without a number: a 0 goes before it. Windows takes whole ones only.
            self.output[1..][..report.len()].copy_from_slice(report);
            self.output[1 + report.len()..].fill(0);
            let sent = self.pass(true, WRITE_TIMEOUT)?;
            if sent < self.output.len() {
                return Err(PanelError::Usb(format!("{sent} of {} bytes sent", self.output.len())));
            }
        }
        Ok(())
    }

    fn read(&mut self, most: usize, timeout: Duration) -> Result<Vec<u8>, PanelError> {
        let n = self.pass(false, timeout)?;
        // The report's number comes first.
        Ok(self.input[..n].iter().skip(1).take(most).copied().collect())
    }
}
