//! HEIC, as iPhones take photographs, and AVIF, read by libheif: loaded only
//! where it is installed, once there is such a picture.

use crate::platform::function;
use image::RgbaImage;
use std::ffi::{CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

/// heif_error, returned as it is; its code 0 stands for none.
#[repr(C)]
struct Outcome {
    code: c_int,
    subcode: c_int,
    message: *const c_char,
}

type Object = *mut c_void;

/// heif_colorspace_RGB, heif_chroma_interleaved_RGBA and heif_channel_interleaved.
const RGB: c_int = 1;
const RGBA: c_int = 11;
const INTERLEAVED: c_int = 10;

/// The functions used, as heif.h declares them.
struct Calls {
    new: unsafe extern "C" fn() -> Object,
    free: unsafe extern "C" fn(Object),
    read: unsafe extern "C" fn(Object, *const c_char, *const c_void) -> Outcome,
    primary: unsafe extern "C" fn(Object, *mut Object) -> Outcome,
    free_handle: unsafe extern "C" fn(Object),
    decode: unsafe extern "C" fn(Object, *mut Object, c_int, c_int, *const c_void) -> Outcome,
    free_image: unsafe extern "C" fn(Object),
    width: unsafe extern "C" fn(Object, c_int) -> c_int,
    height: unsafe extern "C" fn(Object, c_int) -> c_int,
    plane: unsafe extern "C" fn(Object, c_int, *mut c_int) -> *const u8,
}

/// The library, which stays loaded. None where it is not installed.
fn calls() -> Option<&'static Calls> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    let load = || {
        // SAFETY: the functions are declared as heif.h has them.
        unsafe {
            let lib = libc::dlopen(c"libheif.so.1".as_ptr(), libc::RTLD_NOW);
            if lib.is_null() {
                return None;
            }
            Some(Calls {
                new: function(lib, c"heif_context_alloc")?,
                free: function(lib, c"heif_context_free")?,
                read: function(lib, c"heif_context_read_from_file")?,
                primary: function(lib, c"heif_context_get_primary_image_handle")?,
                free_handle: function(lib, c"heif_image_handle_release")?,
                decode: function(lib, c"heif_decode_image")?,
                free_image: function(lib, c"heif_image_release")?,
                width: function(lib, c"heif_image_get_width")?,
                height: function(lib, c"heif_image_get_height")?,
                plane: function(lib, c"heif_image_get_plane_readonly")?,
            })
        }
    };
    CALLS.get_or_init(load).as_ref()
}

/// Something of the library's, let go by its own function.
struct Held(Object, unsafe extern "C" fn(Object));

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: made by the library, and let go once.
        unsafe { (self.1)(self.0) }
    }
}

/// Whether a file starts as those of this family do.
fn is_heif(path: &Path) -> bool {
    let mut start = [0u8; 12];
    let read = File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok();
    // mp4 videos too start with "ftyp", and then another brand.
    read && &start[4..8] == b"ftyp" && [&b"hei"[..], b"hev", b"mif1", b"msf1", b"avif", b"avis"].iter().any(|b| start[8..].starts_with(b))
}

/// The picture of a HEIC or AVIF file, upright, its colours not premultiplied.
/// None for any other, without the library, or without its decoder of that kind.
pub fn read(path: &Path) -> Option<RgbaImage> {
    if !is_heif(path) {
        return None;
    }
    let c = calls()?;
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: objects of the library's own, checked before they are used and let go in turn, the last first;
    // a plane has `stride` bytes for each of its rows, at least four for each pixel.
    unsafe {
        let context = Held((c.new)(), c.free);
        if context.0.is_null() || (c.read)(context.0, name.as_ptr(), null()).code != 0 {
            return None;
        }
        let mut handle = null_mut();
        if (c.primary)(context.0, &mut handle).code != 0 || handle.is_null() {
            return None;
        }
        let handle = Held(handle, c.free_handle);
        let mut image = null_mut();
        if (c.decode)(handle.0, &mut image, RGB, RGBA, null()).code != 0 || image.is_null() {
            return None;
        }
        let image = Held(image, c.free_image);
        let (w, h) = ((c.width)(image.0, INTERLEAVED), (c.height)(image.0, INTERLEAVED));
        let mut stride = 0;
        let plane = (c.plane)(image.0, INTERLEAVED, &mut stride);
        if plane.is_null() || w <= 0 || h <= 0 || stride < w.checked_mul(4)? {
            return None;
        }
        let row = w as usize * 4;
        let rows = (0..h as usize).flat_map(|y| std::slice::from_raw_parts(plane.add(y * stride as usize), row));
        let mut data = Vec::with_capacity(row * h as usize);
        data.extend(rows);
        RgbaImage::from_raw(w as u32, h as u32, data)
    }
}
