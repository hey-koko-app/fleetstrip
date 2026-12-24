//! IOKit: registry properties, the SMC, and Apple Silicon temperature sensors.
//! IOHIDEventSystemClient is not in the public headers, but it is where every
//! Mac monitor reads Apple Silicon temperatures from.

#![allow(non_camel_case_types, non_upper_case_globals)]

use super::cf::{self, Cf};
use core_foundation_sys::base::{CFAllocatorRef, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::string::CFStringRef;
use std::ffi::{CString, c_char, c_void};

pub type mach_port_t = u32;
pub type io_object_t = mach_port_t;
pub type kern_return_t = i32;

const MAIN_PORT: mach_port_t = 0;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFDictionaryRef;
    fn IOServiceGetMatchingServices(main: mach_port_t, matching: CFDictionaryRef, it: *mut io_object_t) -> kern_return_t;
    fn IOServiceGetMatchingService(main: mach_port_t, matching: CFDictionaryRef) -> io_object_t;
    fn IOIteratorNext(it: io_object_t) -> io_object_t;
    fn IOObjectRelease(o: io_object_t) -> kern_return_t;
    fn IORegistryEntryCreateCFProperty(e: io_object_t, key: CFStringRef, a: CFAllocatorRef, options: u32) -> CFTypeRef;
    fn IORegistryEntryFromPath(main: mach_port_t, path: *const c_char) -> io_object_t;
    fn IORegistryEntryGetChildIterator(e: io_object_t, plane: *const c_char, it: *mut io_object_t) -> kern_return_t;
    fn IOServiceOpen(service: io_object_t, task: mach_port_t, kind: u32, connect: *mut io_object_t) -> kern_return_t;
    fn IOServiceClose(connect: io_object_t) -> kern_return_t;
    fn IOConnectCallStructMethod(
        connect: io_object_t,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> kern_return_t;

    fn IOHIDEventSystemClientCreate(a: CFAllocatorRef) -> CFTypeRef;
    fn IOHIDEventSystemClientSetMatching(client: CFTypeRef, matching: CFDictionaryRef) -> i32;
    fn IOHIDEventSystemClientCopyServices(client: CFTypeRef) -> CFTypeRef;
    fn IOHIDServiceClientCopyEvent(service: CFTypeRef, kind: i64, options: i32, timestamp: i64) -> CFTypeRef;
    fn IOHIDServiceClientCopyProperty(service: CFTypeRef, key: CFStringRef) -> CFTypeRef;
    fn IOHIDEventGetFloatValue(event: CFTypeRef, field: i32) -> f64;
}

unsafe extern "C" {
    static mach_task_self_: mach_port_t;
}

/// A registry entry or iterator, released when dropped.
pub struct Obj(io_object_t);

impl Drop for Obj {
    fn drop(&mut self) {
        // SAFETY: we own this reference.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Obj {
    fn new(o: io_object_t) -> Option<Self> {
        if o == 0 { None } else { Some(Self(o)) }
    }

    pub fn id(&self) -> io_object_t {
        self.0
    }

    /// A property of the entry, if it has one.
    pub fn property(&self, key: &str) -> Option<Cf> {
        let k = cf::string(key);
        // SAFETY: valid entry and key; the result is +1.
        Cf::owned(unsafe { IORegistryEntryCreateCFProperty(self.0, k.ptr() as CFStringRef, kCFAllocatorDefault, 0) })
    }

    pub fn children(&self, plane: &str) -> Vec<Obj> {
        let plane = CString::new(plane).unwrap_or_default();
        let mut it = 0;
        // SAFETY: valid entry; the iterator is released by Obj.
        if unsafe { IORegistryEntryGetChildIterator(self.0, plane.as_ptr(), &mut it) } != 0 {
            return Vec::new();
        }
        drain(Obj(it))
    }
}

fn drain(it: Obj) -> Vec<Obj> {
    let mut out = Vec::new();
    // SAFETY: it is a valid iterator.
    while let Some(o) = Obj::new(unsafe { IOIteratorNext(it.0) }) {
        out.push(o);
    }
    out
}

/// Every registered service of an IOKit class.
pub fn services(class: &str) -> Vec<Obj> {
    let name = CString::new(class).unwrap_or_default();
    let mut it = 0;
    // SAFETY: IOServiceGetMatchingServices consumes the matching dictionary.
    if unsafe { IOServiceGetMatchingServices(MAIN_PORT, IOServiceMatching(name.as_ptr()), &mut it) } != 0 {
        return Vec::new();
    }
    drain(Obj(it))
}

/// An entry such as "IODeviceTree:/cpus".
pub fn entry(path: &str) -> Option<Obj> {
    let p = CString::new(path).ok()?;
    // SAFETY: plain lookup.
    Obj::new(unsafe { IORegistryEntryFromPath(MAIN_PORT, p.as_ptr()) })
}

// MARK: SMC

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcVersion {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcLimits {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcMessage {
    key: u32,
    version: SmcVersion,
    limits: SmcLimits,
    info: SmcKeyInfo,
    result: u8,
    status: u8,
    command: u8,
    data32: u32,
    bytes: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<SmcMessage>() == 80);

pub struct Smc(io_object_t);

impl Smc {
    pub fn open() -> Option<Self> {
        let name = CString::new("AppleSMC").ok()?;
        // SAFETY: the matching dictionary is consumed; the service is released below.
        let s = Obj::new(unsafe { IOServiceGetMatchingService(MAIN_PORT, IOServiceMatching(name.as_ptr())) })?;
        let mut conn = 0;
        // SAFETY: valid service and our own task port.
        if unsafe { IOServiceOpen(s.0, mach_task_self_, 0, &mut conn) } != 0 || conn == 0 {
            return None;
        }
        Some(Self(conn))
    }

    fn call(&self, input: &SmcMessage) -> Option<SmcMessage> {
        let mut out = SmcMessage::default();
        let mut n = std::mem::size_of::<SmcMessage>();
        // SAFETY: both buffers are SmcMessage-sized.
        let r = unsafe {
            IOConnectCallStructMethod(
                self.0,
                2,
                input as *const _ as *const c_void,
                std::mem::size_of::<SmcMessage>(),
                &mut out as *mut _ as *mut c_void,
                &mut n,
            )
        };
        (r == 0 && out.result == 0).then_some(out)
    }

    /// A key holding a 32-bit float, such as "PSTR" (system power, W) or "F0Ac" (fan, rpm).
    /// 0 when the key is missing or not positive.
    pub fn float(&self, key: &str) -> f64 {
        let b = key.as_bytes();
        if b.len() != 4 {
            return 0.0;
        }
        let mut m = SmcMessage { key: u32::from_be_bytes([b[0], b[1], b[2], b[3]]), command: 9, ..Default::default() };
        let Some(info) = self.call(&m) else { return 0.0 };
        if info.info.kind != u32::from_be_bytes(*b"flt ") || info.info.size != 4 {
            return 0.0;
        }
        m.info.size = 4;
        m.command = 5;
        let Some(out) = self.call(&m) else { return 0.0 };
        let v = f32::from_ne_bytes([out.bytes[0], out.bytes[1], out.bytes[2], out.bytes[3]]) as f64;
        if v.is_finite() && v > 0.0 { v } else { 0.0 }
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        // SAFETY: we opened this connection.
        unsafe { IOServiceClose(self.0) };
    }
}

// MARK: Temperature sensors

const TEMPERATURE_EVENT: i64 = 15;

pub struct Thermometers {
    _client: Cf,
    _services: Cf,
    die: Vec<CFTypeRef>,
    ssd: Vec<CFTypeRef>,
}

// SAFETY: the client and services are only used from the thread that samples.
unsafe impl Send for Thermometers {}

impl Thermometers {
    pub fn open() -> Option<Self> {
        // SAFETY: plain object creation; ownership is kept in Cf.
        let client = Cf::owned(unsafe { IOHIDEventSystemClientCreate(kCFAllocatorDefault) })?;
        let matching = cf::number_dict(&[("PrimaryUsagePage", 0xff00), ("PrimaryUsage", 5)]);
        unsafe { IOHIDEventSystemClientSetMatching(client.ptr(), matching.ptr() as CFDictionaryRef) };
        let services = Cf::owned(unsafe { IOHIDEventSystemClientCopyServices(client.ptr()) })?;
        let (mut die, mut ssd) = (Vec::new(), Vec::new());
        let product = cf::string("Product");
        for s in cf::items(services.ptr()) {
            let name = Cf::owned(unsafe { IOHIDServiceClientCopyProperty(s, product.ptr() as CFStringRef) })
                .and_then(|n| cf::to_string(n.ptr()))
                .unwrap_or_default();
            if name.contains("tdie") {
                die.push(s);
            } else if name.starts_with("NAND") {
                ssd.push(s);
            }
        }
        Some(Self { _client: client, _services: services, die, ssd })
    }

    fn hottest(list: &[CFTypeRef]) -> f64 {
        let mut best: f64 = 0.0;
        for &s in list {
            // SAFETY: s is kept alive by the services array we hold.
            let Some(e) = Cf::owned(unsafe { IOHIDServiceClientCopyEvent(s, TEMPERATURE_EVENT, 0, 0) }) else { continue };
            let t = unsafe { IOHIDEventGetFloatValue(e.ptr(), (TEMPERATURE_EVENT << 16) as i32) };
            if t > best && t < 130.0 {
                best = t;
            }
        }
        best
    }

    /// Hottest CPU/GPU die sensor, °C.
    pub fn chip(&self) -> f64 {
        Self::hottest(&self.die)
    }

    /// SSD (NAND) temperature, °C.
    pub fn ssd(&self) -> f64 {
        Self::hottest(&self.ssd)
    }
}
