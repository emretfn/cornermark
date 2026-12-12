//! A listen-only `CGEventTap` on the main run loop (Swift `LiveInputSource`). The keyboard layout
//! is read through `NSEvent` (Text Input Sources must be used on the main thread, which is where
//! the tap's callback runs).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, Ordering};

use dispatch2::DispatchQueue;
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGDisplayBounds, CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType, CGMainDisplayID, CGRequestListenEventAccess,
};

use crate::input::{InputHandler, RawInput, RawKey, WatchError};

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

struct Handler {
    deliver: Mutex<Option<InputHandler>>,
    tap: AtomicPtr<CFMachPort>,
}

pub struct Watch {
    tap: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
    handler: Option<Box<Handler>>,
}

// SAFETY: the tap and its run loop source are CoreFoundation objects, retained and released
// atomically and usable from any thread; the handler is only freed on the main thread (Drop).
unsafe impl Send for Watch {}

impl Drop for Watch {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.tap, false);
        self.tap.invalidate();
        if let Some(main) = CFRunLoop::main() {
            // SAFETY: an immutable framework constant.
            main.remove_source(Some(&self.source), unsafe { kCFRunLoopCommonModes });
        }
        if let Some(handler) = self.handler.take() {
            *handler.deliver.lock().unwrap_or_else(|e| e.into_inner()) = None;
            handler.tap.store(std::ptr::null_mut(), Ordering::SeqCst);
            // The callback runs on the main thread: freeing the handler there means no callback
            // still holds it.
            let address = Box::into_raw(handler) as usize;
            DispatchQueue::main().exec_async(move || {
                // SAFETY: the pointer came from `Box::into_raw` just above and is freed once.
                drop(unsafe { Box::from_raw(address as *mut Handler) });
            });
        }
    }
}

pub fn request_access() -> bool {
    CGRequestListenEventAccess()
}

pub fn watch(clicks: bool, keys: bool, deliver: InputHandler) -> Result<Watch, WatchError> {
    let mut mask: u64 = 0;
    if clicks {
        mask |= 1 << CGEventType::LeftMouseDown.0 | 1 << CGEventType::RightMouseDown.0;
    }
    if keys {
        mask |= 1 << CGEventType::KeyDown.0;
    }
    let handler = Box::new(Handler { deliver: Mutex::new(Some(deliver)), tap: AtomicPtr::new(std::ptr::null_mut()) });
    let info = &*handler as *const Handler as *mut c_void;
    // SAFETY: `callback` matches CGEventTapCallBack; `info` stays valid until Drop frees it on the
    // main thread after the tap is invalidated.
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::TailAppendEventTap,
            CGEventTapOptions::ListenOnly,
            mask,
            Some(callback),
            info,
        )
    }
    .ok_or_else(|| WatchError::Failed("tapFailed".into()))?;
    handler.tap.store(CFRetained::as_ptr(&tap).as_ptr(), Ordering::SeqCst);
    let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0).ok_or_else(|| WatchError::Failed("no run loop source".into()))?;
    let main = CFRunLoop::main().ok_or_else(|| WatchError::Failed("no main run loop".into()))?;
    // SAFETY: an immutable framework constant.
    main.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    CGEvent::tap_enable(&tap, true);
    Ok(Watch { tap, source, handler: Some(handler) })
}

unsafe extern "C-unwind" fn callback(_: CGEventTapProxy, kind: CGEventType, event: NonNull<CGEvent>, info: *mut c_void) -> *mut CGEvent {
    // SAFETY: `info` is the Handler, alive until Drop frees it on this (the main) thread.
    let Some(handler) = (unsafe { (info as *const Handler).as_ref() }) else { return event.as_ptr() };
    if kind == CGEventType::TapDisabledByTimeout || kind == CGEventType::TapDisabledByUserInput {
        let tap = handler.tap.load(Ordering::SeqCst);
        // SAFETY: the tap is retained by the Watch while the pointer is set.
        if let Some(tap) = unsafe { tap.as_ref() } {
            CGEvent::tap_enable(tap, true);
        }
        return event.as_ptr();
    }
    // SAFETY: the system hands a valid event for the duration of the callback.
    let e = unsafe { event.as_ref() };
    let reading = if kind == CGEventType::KeyDown { Some(RawInput::Key(key(e))) } else { press(e) };
    let deliver = handler.deliver.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let (Some(deliver), Some(reading)) = (deliver, reading) {
        deliver(reading);
    }
    event.as_ptr()
}

/// A press in global AppKit points (y up from the main display's bottom).
fn press(e: &CGEvent) -> Option<RawInput> {
    let q = CGEvent::location(Some(e));
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    Some(RawInput::Press { x: q.x, y: height - q.y })
}

fn key(e: &CGEvent) -> RawKey {
    let flags = CGEvent::flags(Some(e));
    let field = |f: CGEventField| CGEvent::integer_value_field(Some(e), f);
    let mut key = RawKey {
        code: field(CGEventField::KeyboardEventKeycode) as u32,
        control: flags.contains(CGEventFlags::MaskControl),
        option: flags.contains(CGEventFlags::MaskAlternate),
        shift: flags.contains(CGEventFlags::MaskShift),
        command: flags.contains(CGEventFlags::MaskCommand),
        repeat: field(CGEventField::KeyboardEventAutorepeat) != 0,
        // SAFETY: a status read with no arguments.
        secure: unsafe { IsSecureEventInputEnabled() } != 0,
        ..RawKey::default()
    };
    // Typed characters are never read while secure input is on, nor for a repeat.
    if key.secure || key.repeat {
        return key;
    }
    if let Some(ns) = NSEvent::eventWithCGEvent(e) {
        key.typed = ns.characters().map(|s| s.to_string()).unwrap_or_default();
        key.base = ns.charactersByApplyingModifiers(NSEventModifierFlags::empty()).map(|s| s.to_string()).unwrap_or_default();
    }
    key
}
