//! Picture files through ImageIO (Swift `CGImageSourceCreateWithURL` + `CreateImageAtIndex`):
//! every type macOS reads (HEIC, TIFF, GIF, …), with the resolution the file names.

use std::ffi::c_void;

use crate::DecodedImage;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyDPIWidth: *const c_void;
    fn CGImageSourceCreateWithData(data: *const c_void, options: *const c_void) -> *const c_void;
    fn CGImageSourceCreateImageAtIndex(source: *const c_void, index: usize, options: *const c_void) -> *const c_void;
    fn CGImageSourceCopyPropertiesAtIndex(source: *const c_void, index: usize, options: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> bool;
    fn CFRelease(object: *const c_void);
}

/// `kCFNumberDoubleType`.
const DOUBLE: isize = 13;

pub fn decode_image(bytes: &[u8]) -> Option<DecodedImage> {
    let length = isize::try_from(bytes.len()).ok()?;
    // SAFETY: CFDataCreate copies `bytes`; every object created here is released once, after
    // its last use; the dictionary value is borrowed from the dictionary while it lives.
    unsafe {
        let data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), length);
        if data.is_null() {
            return None;
        }
        let source = CGImageSourceCreateWithData(data, std::ptr::null());
        CFRelease(data);
        if source.is_null() {
            return None;
        }
        let image = CGImageSourceCreateImageAtIndex(source, 0, std::ptr::null());
        let mut dpi = 72.0f64;
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null());
        if !properties.is_null() {
            let value = CFDictionaryGetValue(properties, kCGImagePropertyDPIWidth);
            let mut read = 0.0f64;
            if !value.is_null() && CFNumberGetValue(value, DOUBLE, (&raw mut read).cast()) && read > 0.0 {
                dpi = read;
            }
            CFRelease(properties);
        }
        CFRelease(source);
        if image.is_null() {
            return None;
        }
        let pixels = super::screen::rgba(image);
        CFRelease(image);
        let pixels = pixels.ok()?;
        Some(DecodedImage { width: pixels.width, height: pixels.height, rgba: pixels.rgba, dpi })
    }
}
