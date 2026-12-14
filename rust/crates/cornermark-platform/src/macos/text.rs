//! Vision text and QR recognition (Swift `recognizeSync` in `OCR.swift`).
//!
//! The picture becomes a CGImage over a copy of its pixels; one `VNImageRequestHandler` runs a
//! `VNRecognizeTextRequest` and a `VNDetectBarcodesRequest` (QR only) on the calling thread, and
//! what they found is turned into plain data before anything is released.

use std::ffi::c_void;

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSString};

use crate::text::{Found, RecognizeError, Recognized};

pub const AVAILABLE: bool = true;

/// `kCGImageAlphaPremultipliedLast`, default byte order: RGBA in memory.
const PREMULTIPLIED_LAST: u32 = 1;
/// `VNRequestTextRecognitionLevelAccurate`.
const ACCURATE: isize = 0;
/// The languages Swift asks for when Vision has them.
const PREFERRED: [&str; 2] = ["tr-TR", "en-US"];

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut c_void;
    fn CGBitmapContextCreateImage(context: *mut c_void) -> *mut CGImage;
    fn CGContextRelease(context: *mut c_void);
    fn CGImageRelease(image: *mut CGImage);
}

#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {
    static VNBarcodeSymbologyQR: &'static NSString;
}

/// A CGImage of the picture, premultiplied as CoreGraphics wants it. Release with `CGImageRelease`.
fn image(width: u32, height: u32, rgba: &[u8]) -> Result<*mut CGImage, RecognizeError> {
    let (w, h) = (width as usize, height as usize);
    let mut buffer = rgba.to_vec();
    for px in buffer.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    // SAFETY: the context draws into `buffer`, which outlives it; `CGBitmapContextCreateImage`
    // copies the pixels, and every created object other than the image is released here.
    unsafe {
        let name: &objc2_core_foundation::CFString = objc2_core_graphics::kCGColorSpaceSRGB;
        let space = CGColorSpaceCreateWithName(name as *const _ as *const c_void);
        let context = CGBitmapContextCreate(buffer.as_mut_ptr().cast(), w, h, 8, w * 4, space, PREMULTIPLIED_LAST);
        CGColorSpaceRelease(space);
        if context.is_null() {
            return Err(RecognizeError::Failed("Could not read the picture".into()));
        }
        let image = CGBitmapContextCreateImage(context);
        CGContextRelease(context);
        if image.is_null() { Err(RecognizeError::Failed("Could not read the picture".into())) } else { Ok(image) }
    }
}

fn rect(r: CGRect) -> [f64; 4] {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<Recognized, RecognizeError> {
    let picture = image(width, height, rgba)?;
    // SAFETY: `picture` is a live CGImage until released at the end; every message below is
    // sent to a live object of the class Vision documents, with the argument types it declares.
    let result = autoreleasepool(|_| unsafe { run(&*picture) });
    // SAFETY: created above, released once.
    unsafe { CGImageRelease(picture) };
    result
}

/// # Safety
/// `picture` must be a live CGImage.
unsafe fn run(picture: &CGImage) -> Result<Recognized, RecognizeError> {
    // SAFETY: see `recognize`.
    unsafe {
        let text: Retained<AnyObject> = msg_send![class!(VNRecognizeTextRequest), new];
        let _: () = msg_send![&*text, setRecognitionLevel: ACCURATE];
        let _: () = msg_send![&*text, setUsesLanguageCorrection: true];
        let _: () = msg_send![&*text, setAutomaticallyDetectsLanguage: true];
        let supported: Result<Retained<NSArray<NSString>>, Retained<NSError>> =
            msg_send![&*text, supportedRecognitionLanguagesAndReturnError: _];
        let supported: Vec<String> = supported.map(|a| a.iter().map(|s| s.to_string()).collect()).unwrap_or_default();
        let preferred: Vec<Retained<NSString>> =
            PREFERRED.iter().filter(|l| supported.iter().any(|s| s == *l)).map(|l| NSString::from_str(l)).collect();
        if !preferred.is_empty() {
            let languages = NSArray::from_retained_slice(&preferred);
            let _: () = msg_send![&*text, setRecognitionLanguages: &*languages];
        }

        let barcodes: Retained<AnyObject> = msg_send![class!(VNDetectBarcodesRequest), new];
        let symbologies = NSArray::from_slice(&[VNBarcodeSymbologyQR]);
        let _: () = msg_send![&*barcodes, setSymbologies: &*symbologies];

        let options: Retained<NSDictionary<AnyObject, AnyObject>> = NSDictionary::new();
        let handler: Allocated<AnyObject> = msg_send![class!(VNImageRequestHandler), alloc];
        let handler: Retained<AnyObject> = msg_send![handler, initWithCGImage: picture, options: &*options];
        let requests = NSArray::from_retained_slice(&[text.clone(), barcodes.clone()]);
        let performed: Result<(), Retained<NSError>> = msg_send![&*handler, performRequests: &*requests, error: _];
        if let Err(e) = performed {
            return Err(RecognizeError::Failed(e.localizedDescription().to_string()));
        }

        let mut found = Recognized::default();
        let lines: Option<Retained<NSArray<AnyObject>>> = msg_send![&*text, results];
        for observation in lines.iter().flat_map(|a| a.iter()) {
            let candidates: Retained<NSArray<AnyObject>> = msg_send![&*observation, topCandidates: 1usize];
            let Some(best) = candidates.firstObject() else { continue };
            let string: Retained<NSString> = msg_send![&*best, string];
            let bounds: CGRect = msg_send![&*observation, boundingBox];
            found.lines.push(Found { text: string.to_string(), bounding_box: rect(bounds) });
        }
        let codes: Option<Retained<NSArray<AnyObject>>> = msg_send![&*barcodes, results];
        for observation in codes.iter().flat_map(|a| a.iter()) {
            let payload: Option<Retained<NSString>> = msg_send![&*observation, payloadStringValue];
            let bounds: CGRect = msg_send![&*observation, boundingBox];
            if let Some(payload) = payload {
                found.qr_codes.push(Found { text: payload.to_string(), bounding_box: rect(bounds) });
            }
        }
        Ok(found)
    }
}
