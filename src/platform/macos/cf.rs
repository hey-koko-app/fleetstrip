//! Small CoreFoundation helpers for reading IOKit properties.

use core_foundation_sys::array::{CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFArrayRef};
use core_foundation_sys::base::{CFGetTypeID, CFIndex, CFRelease, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::data::{CFDataGetBytePtr, CFDataGetLength, CFDataGetTypeID};
use core_foundation_sys::dictionary::{
    CFDictionaryCreate, CFDictionaryGetTypeID, CFDictionaryGetValue, CFDictionaryRef, kCFTypeDictionaryKeyCallBacks,
    kCFTypeDictionaryValueCallBacks,
};
use core_foundation_sys::number::{
    CFBooleanGetTypeID, CFBooleanGetValue, CFNumberCreate, CFNumberGetTypeID, CFNumberGetValue, kCFNumberFloat64Type,
    kCFNumberSInt64Type,
};
use core_foundation_sys::string::{
    CFStringCreateWithBytes, CFStringGetCString, CFStringGetTypeID, CFStringRef, kCFStringEncodingUTF8,
};
use std::ffi::c_void;

/// An owned CoreFoundation object, released when dropped.
pub struct Cf(CFTypeRef);

impl Cf {
    /// Takes ownership of a +1 reference. None for null.
    pub fn owned(r: CFTypeRef) -> Option<Self> {
        if r.is_null() { None } else { Some(Self(r)) }
    }
    pub fn ptr(&self) -> CFTypeRef {
        self.0
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: we hold one reference.
        unsafe { CFRelease(self.0) }
    }
}

pub fn string(s: &str) -> Cf {
    // SAFETY: the bytes are valid UTF-8 for the given length.
    let r = unsafe {
        CFStringCreateWithBytes(kCFAllocatorDefault, s.as_ptr(), s.len() as CFIndex, kCFStringEncodingUTF8, 0)
    };
    Cf(r as CFTypeRef)
}

fn is(r: CFTypeRef, type_id: usize) -> bool {
    // SAFETY: CFGetTypeID accepts any valid CF object.
    !r.is_null() && unsafe { CFGetTypeID(r) } as usize == type_id
}

pub fn to_string(r: CFTypeRef) -> Option<String> {
    if !is(r, unsafe { CFStringGetTypeID() } as usize) {
        return None;
    }
    let mut buf = [0u8; 1024];
    // SAFETY: the buffer is large enough for the names we read; on overflow the call fails.
    let ok = unsafe { CFStringGetCString(r as CFStringRef, buf.as_mut_ptr() as *mut _, buf.len() as CFIndex, kCFStringEncodingUTF8) };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8(buf[..end].to_vec()).ok()
}

pub fn to_f64(r: CFTypeRef) -> Option<f64> {
    if is(r, unsafe { CFBooleanGetTypeID() } as usize) {
        return Some(if unsafe { CFBooleanGetValue(r as _) } { 1.0 } else { 0.0 });
    }
    if !is(r, unsafe { CFNumberGetTypeID() } as usize) {
        return None;
    }
    let mut v = 0f64;
    // SAFETY: r is a CFNumber and v is a Float64.
    unsafe { CFNumberGetValue(r as _, kCFNumberFloat64Type, &mut v as *mut f64 as *mut c_void) };
    Some(v)
}

pub fn to_i64(r: CFTypeRef) -> Option<i64> {
    if !is(r, unsafe { CFNumberGetTypeID() } as usize) {
        return None;
    }
    let mut v = 0i64;
    // SAFETY: r is a CFNumber and v is an SInt64.
    unsafe { CFNumberGetValue(r as _, kCFNumberSInt64Type, &mut v as *mut i64 as *mut c_void) };
    Some(v)
}

pub fn to_bytes(r: CFTypeRef) -> Option<Vec<u8>> {
    if !is(r, unsafe { CFDataGetTypeID() } as usize) {
        return None;
    }
    // SAFETY: r is a CFData; pointer and length describe its bytes.
    unsafe {
        let len = CFDataGetLength(r as _) as usize;
        let p = CFDataGetBytePtr(r as _);
        Some(if len == 0 || p.is_null() { Vec::new() } else { std::slice::from_raw_parts(p, len).to_vec() })
    }
}

/// A value inside a dictionary, borrowed from it. Null if absent or not a dictionary.
pub fn get(dict: CFTypeRef, key: &str) -> CFTypeRef {
    if !is(dict, unsafe { CFDictionaryGetTypeID() } as usize) {
        return std::ptr::null();
    }
    let k = string(key);
    // SAFETY: dict is a CFDictionary; the result is borrowed.
    unsafe { CFDictionaryGetValue(dict as CFDictionaryRef, k.ptr()) }
}

/// The elements of an array, borrowed from it.
pub fn items(array: CFTypeRef) -> Vec<CFTypeRef> {
    if !is(array, unsafe { CFArrayGetTypeID() } as usize) {
        return Vec::new();
    }
    // SAFETY: array is a CFArray.
    unsafe {
        (0..CFArrayGetCount(array as CFArrayRef)).map(|i| CFArrayGetValueAtIndex(array as CFArrayRef, i)).collect()
    }
}

/// {key: number, ...}, with keys of CoreFoundation's own.
pub fn float_dict(pairs: &[(CFStringRef, f64)]) -> Cf {
    let values: Vec<Cf> = pairs
        .iter()
        .map(|(_, v)| Cf(unsafe { CFNumberCreate(kCFAllocatorDefault, kCFNumberFloat64Type, v as *const f64 as *const c_void) } as CFTypeRef))
        .collect();
    let refs: Vec<(CFStringRef, CFTypeRef)> = pairs.iter().zip(&values).map(|((k, _), v)| (*k, v.ptr())).collect();
    dict(&refs)
}

/// {key: value, ...}, with keys of CoreFoundation's own; the values are retained.
pub fn dict(pairs: &[(CFStringRef, CFTypeRef)]) -> Cf {
    let kp: Vec<*const c_void> = pairs.iter().map(|(k, _)| *k as *const c_void).collect();
    let vp: Vec<*const c_void> = pairs.iter().map(|(_, v)| *v).collect();
    // SAFETY: the callbacks retain keys and values.
    let d = unsafe {
        CFDictionaryCreate(
            kCFAllocatorDefault,
            kp.as_ptr(),
            vp.as_ptr(),
            kp.len() as CFIndex,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        )
    };
    Cf(d as CFTypeRef)
}

/// {"key": number, ...}
pub fn number_dict(pairs: &[(&str, i64)]) -> Cf {
    let keys: Vec<Cf> = pairs.iter().map(|(k, _)| string(k)).collect();
    let values: Vec<Cf> = pairs
        .iter()
        .map(|(_, v)| Cf(unsafe { CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt64Type, v as *const i64 as *const c_void) } as CFTypeRef))
        .collect();
    let kp: Vec<*const c_void> = keys.iter().map(|k| k.ptr()).collect();
    let vp: Vec<*const c_void> = values.iter().map(|v| v.ptr()).collect();
    // SAFETY: the callbacks retain keys and values, so our copies may be dropped afterwards.
    let d = unsafe {
        CFDictionaryCreate(
            kCFAllocatorDefault,
            kp.as_ptr(),
            vp.as_ptr(),
            kp.len() as CFIndex,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        )
    };
    Cf(d as CFTypeRef)
}
