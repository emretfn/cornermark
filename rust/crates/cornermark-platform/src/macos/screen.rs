//! ScreenCaptureKit stills (Swift `ScreenCaptureKitSource`) and the display configuration.
//!
//! Every ScreenCaptureKit call here needs Screen Recording; the caller has already read
//! `CGPreflightScreenCaptureAccess` (which never prompts) and does not come here without it.
//! Completion handlers run on ScreenCaptureKit's queues: they turn what they get into plain data
//! and send it back over a channel, so no Objective-C object crosses threads.

use std::ffi::c_void;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow};

use crate::screen::{Display, Image, ScreenError, Window};

/// How long a ScreenCaptureKit answer may take before the capture counts as failed.
pub(super) const TIMEOUT: Duration = Duration::from_secs(10);
/// `kCVPixelFormatType_32BGRA`.
pub(super) const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
/// `SCStreamErrorUserDeclined`: Screen Recording is not granted.
const USER_DECLINED: isize = -3801;
/// `kCGImageAlphaPremultipliedLast`, default byte order: RGBA in memory.
const PREMULTIPLIED_LAST: u32 = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
    fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
    fn CGDisplayModeGetWidth(mode: *mut c_void) -> usize;
    fn CGDisplayModeRelease(mode: *mut c_void);
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: *mut c_void, info: u32) -> *mut c_void;
    fn CGContextDrawImage(context: *mut c_void, rect: CGRect, image: *const c_void);
    fn CGContextRelease(context: *mut c_void);
    fn CGWindowListCreate(option: u32, relative_to: u32) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

/// The main display's height in points: global AppKit y = this − (CG y + height).
pub(super) fn main_height() -> f64 {
    // SAFETY: plain value reads of the display configuration.
    unsafe { CGDisplayBounds(CGMainDisplayID()).size.height }
}

/// A rect in CoreGraphics' global space (top-left origin) as AppKit's (bottom-left origin).
pub(super) fn appkit(rect: CGRect, main_height: f64) -> [f64; 4] {
    [rect.origin.x, main_height - (rect.origin.y + rect.size.height), rect.size.width, rect.size.height]
}

pub fn displays() -> Result<Vec<Display>, ScreenError> {
    let mut ids = [0u32; 32];
    let mut count = 0u32;
    // SAFETY: the list has room for `ids.len()` ids; `count` receives how many were written.
    let err = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if err != 0 {
        return Err(ScreenError::Other(format!("CGGetActiveDisplayList failed ({err})")));
    }
    let main = main_height();
    let mut out = Vec::new();
    for &id in &ids[..count as usize] {
        // SAFETY: value reads; the copied mode is released below.
        let (bounds, scale) = unsafe {
            let bounds = CGDisplayBounds(id);
            let mode = CGDisplayCopyDisplayMode(id);
            let scale = if mode.is_null() {
                1.0
            } else {
                let (pixels, points) = (CGDisplayModeGetPixelWidth(mode), CGDisplayModeGetWidth(mode));
                CGDisplayModeRelease(mode);
                if points == 0 { 1.0 } else { pixels as f64 / points as f64 }
            };
            (bounds, scale)
        };
        out.push(Display { id, frame: appkit(bounds, main), scale });
    }
    if out.is_empty() { Err(ScreenError::NoDisplay) } else { Ok(out) }
}

/// One answer, sent once from whichever handler gets there.
pub(super) type Reply<T> = Arc<Mutex<Option<mpsc::Sender<Result<T, ScreenError>>>>>;

pub(super) fn reply<T>() -> (Reply<T>, mpsc::Receiver<Result<T, ScreenError>>) {
    let (tx, rx) = mpsc::channel();
    (Arc::new(Mutex::new(Some(tx))), rx)
}

pub(super) fn send<T>(reply: &Reply<T>, value: Result<T, ScreenError>) {
    if let Some(tx) = reply.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(value);
    }
}

pub(super) fn wait<T>(rx: mpsc::Receiver<Result<T, ScreenError>>) -> Result<T, ScreenError> {
    rx.recv_timeout(TIMEOUT).unwrap_or_else(|_| Err(ScreenError::Other("ScreenCaptureKit did not answer".into())))
}

pub(super) fn error(e: *mut NSError) -> ScreenError {
    // SAFETY: ScreenCaptureKit passes a valid error or null.
    match unsafe { e.as_ref() } {
        Some(e) if e.code() == USER_DECLINED => ScreenError::PermissionDenied,
        Some(e) => ScreenError::Other(format!("{} ({} {})", e.localizedDescription(), e.domain(), e.code())),
        None => ScreenError::Other("ScreenCaptureKit gave no answer".into()),
    }
}

/// Asks for the shareable content and hands it to `then` on ScreenCaptureKit's queue.
pub(super) fn with_content<T: 'static>(on_screen_only: bool, reply: Reply<T>, then: impl Fn(&SCShareableContent, &Reply<T>) + 'static) {
    let block = RcBlock::new(move |content: *mut SCShareableContent, e: *mut NSError| {
        // SAFETY: ScreenCaptureKit passes valid content or null with an error.
        match unsafe { content.as_ref() } {
            Some(content) => then(content, &reply),
            None => send(&reply, Err(error(e))),
        }
    });
    // SAFETY: the block lives as long as ScreenCaptureKit keeps it (it copies it).
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false, on_screen_only, &block)
    };
}

fn configuration(width: usize, height: usize) -> Retained<SCStreamConfiguration> {
    // SAFETY: a fresh configuration, set before use; the sRGB name is an immutable constant.
    unsafe {
        let config = SCStreamConfiguration::new();
        config.setWidth(width.max(1));
        config.setHeight(height.max(1));
        config.setShowsCursor(false);
        config.setColorSpaceName(objc2_core_graphics::kCGColorSpaceSRGB);
        config.setPixelFormat(BGRA);
        config
    }
}

/// Takes the screenshot and sends its pixels.
fn screenshot(filter: &SCContentFilter, config: &SCStreamConfiguration, reply: &Reply<Image>) {
    let reply = reply.clone();
    let block = RcBlock::new(move |image: *mut CGImage, e: *mut NSError| {
        let value = if image.is_null() { Err(error(e)) } else { rgba(image as *const c_void) };
        send(&reply, value);
    });
    // SAFETY: filter and configuration are valid; ScreenCaptureKit copies the block.
    unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(filter, config, Some(&block)) };
}

/// A CGImage's pixels as straight sRGB RGBA, drawn the way Swift's `ImageCrop.detached` does.
pub(super) fn rgba(image: *const c_void) -> Result<Image, ScreenError> {
    // SAFETY: `image` is a live CGImage for the duration of the handler; the context draws into
    // `buffer`, which outlives it, and every created object is released.
    unsafe {
        let (w, h) = (CGImageGetWidth(image), CGImageGetHeight(image));
        if w == 0 || h == 0 {
            return Err(ScreenError::Other("The capture is empty".into()));
        }
        let mut buffer = vec![0u8; w * h * 4];
        let name: &objc2_core_foundation::CFString = objc2_core_graphics::kCGColorSpaceSRGB;
        let space = CGColorSpaceCreateWithName(name as *const _ as *const c_void);
        let context = CGBitmapContextCreate(buffer.as_mut_ptr().cast(), w, h, 8, w * 4, space, PREMULTIPLIED_LAST);
        CGColorSpaceRelease(space);
        if context.is_null() {
            return Err(ScreenError::Other("Could not read the capture's pixels".into()));
        }
        CGContextDrawImage(context, CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), image);
        CGContextRelease(context);
        for px in buffer.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a != 0 && a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Ok(Image { width: w as u32, height: h as u32, rgba: buffer })
    }
}

pub(super) fn pid() -> i32 {
    std::process::id() as i32
}

fn owned_by_us(window: &SCWindow) -> bool {
    // SAFETY: property reads.
    unsafe { window.owningApplication().is_some_and(|app| app.processID() == pid()) }
}

pub fn capture_display(id: u32, width: u32, height: u32) -> Result<Image, ScreenError> {
    let (reply, rx) = reply();
    with_content(true, reply, move |content, reply| {
        // SAFETY: property reads and a filter built from this content's own objects.
        unsafe {
            let Some(display) = content.displays().iter().find(|d| d.displayID() == id) else {
                return send(reply, Err(ScreenError::NoDisplay));
            };
            // Every window of this process stays out: overlays, HUDs, editors (Swift does the same).
            let own: Vec<Retained<SCWindow>> = content.windows().iter().filter(|w| owned_by_us(w)).collect();
            let own = NSArray::from_retained_slice(&own);
            let filter = SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &own);
            screenshot(&filter, &configuration(width as usize, height as usize), reply);
        }
    });
    wait(rx)
}

/// Window ids front to back (`CGWindowListCreate`), for ordering ScreenCaptureKit's list.
fn front_to_back() -> Vec<u32> {
    // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements
    // SAFETY: the array holds window ids as pointer-sized values; it is released here.
    unsafe {
        let list = CGWindowListCreate(1 | 16, 0);
        if list.is_null() {
            return Vec::new();
        }
        let ids = (0..CFArrayGetCount(list)).map(|i| CFArrayGetValueAtIndex(list, i) as usize as u32).collect();
        CFRelease(list);
        ids
    }
}

pub fn windows() -> Result<Vec<Window>, ScreenError> {
    let (reply, rx) = reply();
    with_content(true, reply, move |content, reply| {
        let main = main_height();
        // SAFETY: property reads.
        let list = unsafe {
            content
                .windows()
                .iter()
                .filter(|w| w.isOnScreen())
                .map(|w| Window {
                    id: w.windowID(),
                    title: w.title().map(|t| t.to_string()).unwrap_or_default(),
                    app_name: w.owningApplication().map(|a| a.applicationName().to_string()).unwrap_or_default(),
                    frame: appkit(w.frame(), main),
                    layer: w.windowLayer() as i64,
                    own: owned_by_us(&w),
                })
                .collect::<Vec<_>>()
        };
        send(reply, Ok(list));
    });
    let mut list = wait(rx)?;
    let order = front_to_back();
    list.sort_by_key(|w| order.iter().position(|&id| id == w.id).unwrap_or(usize::MAX));
    Ok(list)
}

/// An object ScreenCaptureKit handed over on its queue, moved to the thread that waits for it.
pub(super) struct Handover<T>(pub(super) T);
// SAFETY: ScreenCaptureKit's content objects are immutable snapshots that Swift passes across
// tasks freely; this one is only read on the receiving thread.
unsafe impl<T> Send for Handover<T> {}

pub fn capture_window(id: u32, include_shadow: bool) -> Result<Image, ScreenError> {
    let (found, rx) = reply::<Handover<Retained<SCWindow>>>();
    with_content(false, found, move |content, reply| {
        // SAFETY: property reads.
        let window = unsafe { content.windows().iter().find(|w| w.windowID() == id) };
        match window {
            Some(window) => send(reply, Ok(Handover(window))),
            None => send(reply, Err(ScreenError::Other("The window is no longer available".into()))),
        }
    });
    // The screenshot is asked for from this thread, not from inside ScreenCaptureKit's own
    // completion handler (as Swift's `await` sequence does).
    let Handover(window) = wait(rx)?;
    let (shot, rx) = reply();
    // SAFETY: a filter built from the window ScreenCaptureKit listed, and a fresh configuration.
    unsafe {
        let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window);
        let scale = f64::from(filter.pointPixelScale());
        let rect = filter.contentRect();
        let config = configuration((rect.size.width * scale).round() as usize, (rect.size.height * scale).round() as usize);
        config.setIgnoreShadowsSingleWindow(!include_shadow);
        screenshot(&filter, &config, &shot);
    }
    wait(rx)
}

/// How many displays ScreenCaptureKit shares with this app. Zero while it does not let the app
/// capture (Screen Recording not in effect for this process), even when the preflight says granted.
pub fn shared_display_count() -> Result<usize, ScreenError> {
    let (reply, rx) = reply();
    with_content(true, reply, |content, reply| {
        // SAFETY: property read.
        send(reply, Ok(unsafe { content.displays() }.count()))
    });
    wait(rx)
}
