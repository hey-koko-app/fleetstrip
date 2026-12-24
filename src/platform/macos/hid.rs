//! HID devices, for the USB panels that are one: macOS keeps their interface
//! for itself, and passes on whole reports. No permission is asked for, as
//! they are neither keyboards nor mice.

use super::cf::{self, Cf};
use super::iokit;
use crate::panel::{Channel, PanelError};
use core_foundation_sys::base::{CFAllocatorRef, CFIndex, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::runloop::{CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRunInMode};
use core_foundation_sys::string::CFStringRef;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::time::{Duration, Instant};

type IOReturn = i32;
/// Of IOHIDReportType: a report to the device.
const OUTPUT: u32 = 1;
/// kIOHIDOptionsTypeSeizeDevice: no other program can use the device while it is open.
const ALONE: u32 = 1;
/// kIOReturnExclusiveAccess and kIOReturnNotPermitted: another program has the device to itself.
const TAKEN: [IOReturn; 2] = [0xE000_02C5_u32 as i32, 0xE000_02E2_u32 as i32];
/// The most reports kept unread.
const KEPT: usize = 16;

type OnReport = extern "C" fn(*mut c_void, IOReturn, *mut c_void, u32, u32, *mut u8, CFIndex);

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDDeviceCreate(allocator: CFAllocatorRef, service: iokit::io_object_t) -> CFTypeRef;
    fn IOHIDDeviceOpen(device: CFTypeRef, options: u32) -> IOReturn;
    fn IOHIDDeviceClose(device: CFTypeRef, options: u32) -> IOReturn;
    fn IOHIDDeviceSetReport(device: CFTypeRef, kind: u32, id: CFIndex, report: *const u8, length: CFIndex) -> IOReturn;
    fn IOHIDDeviceRegisterInputReportCallback(device: CFTypeRef, report: *mut u8, length: CFIndex, callback: Option<OnReport>, context: *mut c_void);
    fn IOHIDDeviceScheduleWithRunLoop(device: CFTypeRef, run_loop: CFRunLoopRef, mode: CFStringRef);
    fn IOHIDDeviceUnscheduleFromRunLoop(device: CFTypeRef, run_loop: CFRunLoopRef, mode: CFStringRef);
}

/// The reports that came and were not read yet.
type Inbox = RefCell<VecDeque<Vec<u8>>>;

/// An open HID device. Used from the thread that opened it.
pub struct HidDevice {
    device: Cf,
    /// The run loop mode reports come in by: one of their own, so that nothing else runs while one is waited for.
    mode: Cf,
    run_loop: CFRunLoopRef,
    /// The most bytes a report to the device has.
    report: usize,
    /// Where the system puts a report that comes, for as long as the device is open.
    _buffer: Box<[u8]>,
    inbox: Box<Inbox>,
}

extern "C" fn on_report(inbox: *mut c_void, result: IOReturn, _: *mut c_void, _: u32, _: u32, report: *mut u8, length: CFIndex) {
    if result != 0 || report.is_null() || length <= 0 {
        return;
    }
    // SAFETY: the context is the device's inbox, which outlives its registration; the report is as long as said.
    let (inbox, bytes) = unsafe { (&*(inbox as *const Inbox), std::slice::from_raw_parts(report, length as usize)) };
    let mut inbox = inbox.borrow_mut();
    if inbox.len() == KEPT {
        inbox.pop_front();
    }
    inbox.push_back(bytes.to_vec());
}

impl HidDevice {
    /// Opens the USB device `info` as a HID device; `NoEndpoints` if it is none.
    pub fn open(info: &nusb::DeviceInfo) -> Result<Self, PanelError> {
        let number = |service: &iokit::Obj, key: &str| service.property(key).and_then(|v| cf::to_i64(v.ptr()));
        let wanted = [("VendorID", info.vendor_id() as i64), ("ProductID", info.product_id() as i64), ("LocationID", info.location_id() as i64)];
        let services = iokit::services("IOHIDDevice");
        let service = services.iter().find(|s| wanted.iter().all(|&(key, v)| number(s, key) == Some(v))).ok_or(PanelError::NoEndpoints)?;
        let size = |key| number(service, key).filter(|n| (1..=65_536).contains(n)).map(|n| n as usize);
        let report = size("MaxOutputReportSize").ok_or(PanelError::NoEndpoints)?;
        let mut buffer = vec![0u8; size("MaxInputReportSize").unwrap_or(512).max(512)].into_boxed_slice();
        // SAFETY: a valid service; the result is +1.
        let device = Cf::owned(unsafe { IOHIDDeviceCreate(kCFAllocatorDefault, service.id()) }).ok_or(PanelError::NoEndpoints)?;
        // Alone: two programs sending pictures at once would mix their parts up.
        // SAFETY: a valid device.
        match unsafe { IOHIDDeviceOpen(device.ptr(), ALONE) } {
            0 => {}
            e if TAKEN.contains(&e) => return Err(PanelError::Busy),
            e => return Err(failed(e)),
        }
        let inbox: Box<Inbox> = Box::default();
        let mode = cf::string("io.github.hey-koko-app.fleetstrip.hid");
        // SAFETY: the buffer and the inbox are boxed and kept until `drop` takes the registration back.
        let run_loop = unsafe {
            let run_loop = CFRunLoopGetCurrent();
            let context = &*inbox as *const Inbox as *mut c_void;
            IOHIDDeviceRegisterInputReportCallback(device.ptr(), buffer.as_mut_ptr(), buffer.len() as CFIndex, Some(on_report), context);
            IOHIDDeviceScheduleWithRunLoop(device.ptr(), run_loop, mode.ptr() as CFStringRef);
            run_loop
        };
        Ok(Self { device, mode, run_loop, report, _buffer: buffer, inbox })
    }
}

fn failed(e: IOReturn) -> PanelError {
    PanelError::Usb(format!("HID 0x{e:08x}"))
}

impl Channel for HidDevice {
    fn write(&mut self, data: &[u8]) -> Result<(), PanelError> {
        for report in data.chunks(self.report) {
            // SAFETY: an open device, and a report as long as said.
            let e = unsafe { IOHIDDeviceSetReport(self.device.ptr(), OUTPUT, 0, report.as_ptr(), report.len() as CFIndex) };
            if e != 0 {
                return Err(failed(e));
            }
        }
        Ok(())
    }

    fn read(&mut self, _most: usize, timeout: Duration) -> Result<Vec<u8>, PanelError> {
        let until = Instant::now() + timeout;
        loop {
            if let Some(report) = self.inbox.borrow_mut().pop_front() {
                return Ok(report);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(PanelError::NoReply);
            }
            // SAFETY: the mode is a string; this thread's run loop is the one the device is scheduled on.
            unsafe { CFRunLoopRunInMode(self.mode.ptr() as CFStringRef, left.as_secs_f64().min(0.25), 1) };
        }
    }
}

impl Drop for HidDevice {
    fn drop(&mut self) {
        // SAFETY: undoes what `open` did, on the same run loop, before the buffer and the inbox go.
        unsafe {
            IOHIDDeviceUnscheduleFromRunLoop(self.device.ptr(), self.run_loop, self.mode.ptr() as CFStringRef);
            let context = std::ptr::null_mut();
            IOHIDDeviceRegisterInputReportCallback(self.device.ptr(), self._buffer.as_mut_ptr(), self._buffer.len() as CFIndex, None, context);
            IOHIDDeviceClose(self.device.ptr(), ALONE);
        }
    }
}
