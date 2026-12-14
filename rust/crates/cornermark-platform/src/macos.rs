//! macOS: Launch Services keeps one process per bundle and delivers `cornermark-dev://` links
//! to it (`App::on_open_url`), so there is nothing to claim for a bundled app. A bare
//! `target/debug` binary claims a per-user socket through Rune, so links still reach it.

pub fn claim_instance(app_id: &str) -> bool {
    rune::single_instance(app_id)
}

pub fn system_locale() -> Option<String> {
    Some(objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string())
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDCheckAccess(request: u32) -> u32;
}

pub fn screen_capture_allowed() -> bool {
    // SAFETY: a status read with no arguments; it never prompts.
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn input_monitoring_allowed() -> bool {
    // kIOHIDRequestTypeListenEvent = 1; kIOHIDAccessTypeGranted = 0. A read; it never prompts.
    // SAFETY: plain integer in and out.
    unsafe { IOHIDCheckAccess(1) == 0 }
}

fn device_access(media: Option<&'static objc2_av_foundation::AVMediaType>) -> super::DeviceAccess {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice};
    let Some(media) = media else { return super::DeviceAccess::NotAsked };
    // SAFETY: a class method that only reads the stored authorization; it never prompts.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
    match status {
        AVAuthorizationStatus::Authorized => super::DeviceAccess::Allowed,
        AVAuthorizationStatus::NotDetermined => super::DeviceAccess::NotAsked,
        _ => super::DeviceAccess::Denied,
    }
}

pub fn microphone_access() -> super::DeviceAccess {
    // SAFETY: reading an immutable framework constant.
    device_access(unsafe { objc2_av_foundation::AVMediaTypeAudio })
}

pub fn camera_access() -> super::DeviceAccess {
    // SAFETY: reading an immutable framework constant.
    device_access(unsafe { objc2_av_foundation::AVMediaTypeVideo })
}

pub fn open_settings_link(url: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    let Some(link) = NSURL::URLWithString(&NSString::from_str(url)) else { return false };
    NSWorkspace::sharedWorkspace().openURL(&link)
}

pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::NSString;
    let mtm = MainThreadMarker::new()?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    // An accessory app is not active; the panel must come to the front with it.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel.URL().and_then(|u| u.path()).map(|p| std::path::PathBuf::from(p.to_string()))
}

pub fn save_image_file(name: &str) -> Option<std::path::PathBuf> {
    save_file(name, &["png", "jpg", "jpeg"])
}

pub fn save_project_file(name: &str) -> Option<std::path::PathBuf> {
    save_file(name, &["cornermark"])
}

pub fn save_video_project_file(name: &str) -> Option<std::path::PathBuf> {
    save_file(name, &["cornermarkvideo"])
}

pub use image::decode_image;

fn save_file(name: &str, extensions: &[&str]) -> Option<std::path::PathBuf> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSModalResponseOK, NSSavePanel};
    use objc2_foundation::{NSArray, NSString};
    let mtm = MainThreadMarker::new()?;
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    panel.setCanCreateDirectories(true);
    let types: Vec<_> = extensions.iter().map(|t| NSString::from_str(t)).collect();
    let types = NSArray::from_retained_slice(&types);
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&types));
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel.URL().and_then(|u| u.path()).map(|p| std::path::PathBuf::from(p.to_string()))
}

pub fn open_image_file() -> Option<std::path::PathBuf> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{NSArray, NSString};
    let mtm = MainThreadMarker::new()?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    let types: Vec<_> = ["png", "jpg", "jpeg"].iter().map(|t| NSString::from_str(t)).collect();
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel.URL().and_then(|u| u.path()).map(|p| std::path::PathBuf::from(p.to_string()))
}

/// The shared colour panel, run modally until the user closes it; the colour it shows then is
/// the answer (an `NSColorWell` applies the panel's colour as it changes; the editor applies it
/// once, when the panel closes).
pub fn pick_color(rgba: [f64; 4]) -> Option<[f64; 4]> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSColor, NSColorPanel, NSColorSpace, NSWindowWillCloseNotification};
    use objc2_foundation::NSNotificationCenter;
    let mtm = MainThreadMarker::new()?;
    let panel = NSColorPanel::sharedColorPanel(mtm);
    panel.setShowsAlpha(false);
    panel.setColor(&NSColor::colorWithSRGBRed_green_blue_alpha(rgba[0], rgba[1], rgba[2], rgba[3]));
    let app = NSApplication::sharedApplication(mtm);
    let center = NSNotificationCenter::defaultCenter();
    let stop = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).stopModal();
        }
    });
    // SAFETY: the observer block only stops the modal session on the main thread; it is removed
    // before this function returns.
    let observer =
        unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSWindowWillCloseNotification), Some(&panel), None, &stop) };
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    app.runModalForWindow(&panel);
    // SAFETY: `observer` is the token `addObserverForName` returned above.
    unsafe { center.removeObserver(observer.as_ref()) };
    let color = panel.color().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some([color.redComponent(), color.greenComponent(), color.blueComponent(), color.alphaComponent()])
}

pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSCalendar, NSDate, NSDateFormatter, NSLocale, NSString, NSTimeZone};
    let formatter = NSDateFormatter::new();
    // Swift's `Date.FormatStyle` keeps the user's calendar whatever the locale (a Persian or Thai
    // interface on a Gregorian Mac still writes Gregorian dates, with no era). Naming the calendar in
    // the locale picks that calendar's own pattern, as Swift does; setting it on the formatter alone
    // would keep the locale's pattern and add an era.
    let calendar = NSCalendar::autoupdatingCurrentCalendar().calendarIdentifier().to_string();
    let identifier = icu_locale(locale, &calendar);
    let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(&identifier));
    formatter.setLocale(Some(&locale));
    // `Date.FormatStyle(date: .long)` is the skeleton year, full month, day (swift-foundation), not
    // the formatter's long style: Thai's long style adds an era the skeleton does not.
    formatter.setLocalizedDateFormatFromTemplate(&NSString::from_str("yMMMMd"));
    if utc {
        let zone = NSTimeZone::timeZoneForSecondsFromGMT(0);
        formatter.setTimeZone(Some(&zone));
    }
    formatter.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds)).to_string()
}

pub fn format_date(seconds: f64, template: &str, locale: &str, user_calendar: bool, utc: bool) -> String {
    use objc2::AllocAnyThread;
    use objc2_foundation::{NSCalendar, NSDate, NSDateFormatter, NSLocale, NSString, NSTimeZone};
    let formatter = NSDateFormatter::new();
    // As in `long_date`: naming the user's calendar in the locale gives `Date.FormatStyle`'s
    // output; without it the locale's own calendar is used, as a plain `DateFormatter` does.
    let calendar = user_calendar.then(|| NSCalendar::autoupdatingCurrentCalendar().calendarIdentifier().to_string());
    let identifier = match calendar {
        Some(calendar) => icu_locale(locale, &calendar),
        None => icu_locale_own_calendar(locale),
    };
    let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(&identifier));
    formatter.setLocale(Some(&locale));
    formatter.setLocalizedDateFormatFromTemplate(&NSString::from_str(template));
    // A single `j` asks for the hour's default digits, as ICU's skeleton matching gives Swift's
    // `Date.FormatStyle` (`0:00`); the template method keeps the locale's `HH` (`00:00`).
    if template.contains('j') && !template.contains("jj") {
        let pattern = formatter.dateFormat().to_string();
        formatter.setDateFormat(Some(&NSString::from_str(&single_hour(&pattern))));
    }
    if utc {
        let zone = NSTimeZone::timeZoneForSecondsFromGMT(0);
        formatter.setTimeZone(Some(&zone));
    }
    formatter.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds)).to_string()
}

/// `pattern` with `HH`/`hh` written `H`/`h`, outside quoted text.
fn single_hour(pattern: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
        } else if !quoted && (c == 'H' || c == 'h') && chars.peek() == Some(&c) {
            chars.next();
        }
        out.push(c);
    }
    out
}

/// [`icu_locale`] without a calendar: the locale's own.
fn icu_locale_own_calendar(tag: &str) -> String {
    let (base, extension) = tag.split_once("-u-").unwrap_or((tag, ""));
    let parts: Vec<&str> = extension.split('-').collect();
    match parts.iter().position(|p| *p == "nu").and_then(|i| parts.get(i + 1)) {
        Some(system) => format!("{base}@numbers={system}"),
        None => base.to_owned(),
    }
}

/// A BCP 47 tag in ICU's form, the one Foundation formats with, on `calendar`:
/// `ar-u-nu-arab` → `ar@numbers=arab;calendar=gregorian`. A formatter on the raw extension writes
/// nothing at all. Other extension keys are dropped.
fn icu_locale(tag: &str, calendar: &str) -> String {
    let (base, extension) = tag.split_once("-u-").unwrap_or((tag, ""));
    let parts: Vec<&str> = extension.split('-').collect();
    match parts.iter().position(|p| *p == "nu").and_then(|i| parts.get(i + 1)) {
        Some(system) => format!("{base}@numbers={system};calendar={calendar}"),
        None => format!("{base}@calendar={calendar}"),
    }
}

pub fn tray_is_light() -> bool {
    false
}

pub fn watch_tray_theme(on_change: impl Fn(bool) + Send + 'static) {
    let _ = on_change;
}

pub mod audio;
pub mod camera;
pub mod image;
pub mod input;
pub mod media;
pub mod screen;
pub mod stream;
pub mod text;

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: std::ffi::c_long,
    zone: *mut std::ffi::c_char,
}

unsafe extern "C" {
    fn time(out: *mut i64) -> i64;
    fn localtime_r(clock: *const i64, result: *mut Tm) -> *mut Tm;
}

pub fn local_now() -> [i32; 6] {
    // SAFETY: a plain read of the clock.
    let now = unsafe { time(std::ptr::null_mut()) };
    local_time(now).0
}

pub fn local_time(seconds: i64) -> ([i32; 6], i64) {
    // SAFETY: `localtime_r` fills the struct it is given and keeps no pointer to it.
    unsafe {
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&seconds, &mut tm).is_null() {
            return (super::civil(seconds), 0);
        }
        ([tm.year + 1900, tm.mon + 1, tm.mday, tm.hour, tm.min, tm.sec], tm.gmtoff as i64)
    }
}

pub fn play_capture_sound() {
    use objc2_app_kit::{NSBeep, NSSound};
    use objc2_foundation::NSString;
    match NSSound::soundNamed(&NSString::from_str("Grab")) {
        Some(grab) => {
            grab.play();
        }
        None => NSBeep(),
    }
}

pub fn pointer_location() -> Option<(f64, f64)> {
    let p = objc2_app_kit::NSEvent::mouseLocation();
    Some((p.x, p.y))
}

pub fn swap_paths(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &std::path::Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: both are valid NUL-terminated paths that outlive the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

pub fn process_cpu_time() -> Option<std::time::Duration> {
    // SAFETY: getrusage fills the zeroed struct it is handed.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut usage) != 0 {
            return None;
        }
        usage
    };
    let time = |t: libc::timeval| std::time::Duration::from_secs(t.tv_sec as u64) + std::time::Duration::from_micros(t.tv_usec as u64);
    Some(time(usage.ru_utime) + time(usage.ru_stime))
}

// Activation and the global Escape monitor (Swift `CaptureSession.start`).

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

/// The app in front before ours, by process id.
pub fn activate_app() -> Option<i32> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWorkspace};
    let mtm = MainThreadMarker::new()?;
    let me = std::process::id() as i32;
    let previous = NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()).filter(|&pid| pid > 0 && pid != me);
    NSApplication::sharedApplication(mtm).activate();
    previous
}

pub fn reactivate_app(pid: i32) {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
    if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        app.activateFromApplication_options(&NSRunningApplication::currentApplication(), NSApplicationActivationOptions::empty());
    }
}

/// An `NSEvent` global monitor; removed on drop.
pub struct KeyWatch(objc2::rc::Retained<objc2::runtime::AnyObject>);

// SAFETY: the monitor token is only an opaque handle that `removeMonitor:` takes back; AppKit
// allows removing it from any thread.
unsafe impl Send for KeyWatch {}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        // SAFETY: the token came from `addGlobalMonitorForEventsMatchingMask:handler:`.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&self.0) };
    }
}

pub fn watch_escape(on_escape: impl Fn() + Send + Sync + 'static) -> Option<KeyWatch> {
    use objc2_app_kit::{NSEvent, NSEventMask};
    objc2::MainThreadMarker::new()?;
    // A read: it never shows the Accessibility prompt. Without the grant macOS delivers no keys
    // to a global monitor, so Swift installs none.
    // SAFETY: no arguments; returns a Boolean.
    if unsafe { AXIsProcessTrusted() } == 0 {
        return None;
    }
    let block = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
        // SAFETY: AppKit hands the handler a live event for the duration of the call.
        if unsafe { event.as_ref() }.keyCode() == 53 {
            on_escape();
        }
    });
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block).map(KeyWatch)
}

/// The frame and visible frame of the screen under the pointer, in global points.
pub fn pointer_screen() -> Option<([f64; 4], [f64; 4])> {
    use objc2_app_kit::{NSEvent, NSScreen};
    let mtm = objc2::MainThreadMarker::new()?;
    let p = NSEvent::mouseLocation();
    let screens = NSScreen::screens(mtm);
    let rect = |r: objc2_foundation::NSRect| [r.origin.x, r.origin.y, r.size.width, r.size.height];
    let under = screens.iter().find(|s| {
        let f = s.frame();
        p.x >= f.origin.x && p.x < f.origin.x + f.size.width && p.y >= f.origin.y && p.y < f.origin.y + f.size.height
    });
    let screen = under.or_else(|| NSScreen::mainScreen(mtm))?;
    Some((rect(screen.frame()), rect(screen.visibleFrame())))
}

/// Overlay panels already join every Space (Rune's collection behaviour): nothing to move.
pub fn follow_current_desktop() {}

pub fn pointer_pixels() -> Option<(f64, f64)> {
    None
}

/// `~/Desktop` (the caller's fallback).
pub fn desktop_folder() -> Option<std::path::PathBuf> {
    None
}

pub fn beep() {
    objc2_app_kit::NSBeep();
}

mod system_log {
    use std::collections::HashMap;
    use std::ffi::{CString, c_void};
    use std::sync::{Mutex, OnceLock};

    unsafe extern "C" {
        fn os_log_create(subsystem: *const std::ffi::c_char, category: *const std::ffi::c_char) -> *mut c_void;
        fn _os_log_impl(dso: *const c_void, log: *mut c_void, kind: u8, format: *const u8, buf: *const u8, size: u32);
        static __dso_handle: u8;
    }

    // The format the `os_log` macro would place: one public C string.
    #[unsafe(link_section = "__TEXT,__oslogstring,cstring_literals")]
    static FORMAT: [u8; 11] = *b"%{public}s\0";

    /// One `os_log_t` per subsystem and category, made once (Swift's `Logger` is a static too).
    fn handle(subsystem: &str, category: &str) -> Option<usize> {
        static HANDLES: OnceLock<Mutex<HashMap<(String, String), usize>>> = OnceLock::new();
        let mut handles = HANDLES.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = handles.get(&(subsystem.to_owned(), category.to_owned())) {
            return Some(*h);
        }
        let (s, c) = (CString::new(subsystem).ok()?, CString::new(category).ok()?);
        // SAFETY: two valid C strings; the handle lives for the process, as the system intends.
        let log = unsafe { os_log_create(s.as_ptr(), c.as_ptr()) } as usize;
        (log != 0).then(|| *handles.entry((subsystem.to_owned(), category.to_owned())).or_insert(log))
    }

    pub fn system_log(subsystem: &str, category: &str, level: super::super::LogLevel, line: &str) {
        use super::super::LogLevel;
        let Some(log) = handle(subsystem, category) else { return };
        let Ok(text) = CString::new(line.replace('\0', " ")) else { return };
        // OS_LOG_TYPE_INFO, DEFAULT (Swift's `notice`), ERROR, FAULT.
        let kind = match level {
            LogLevel::Info => 0x01,
            LogLevel::Notice => 0x00,
            LogLevel::Error => 0x10,
            LogLevel::Fault => 0x11,
        };
        // The argument buffer `os_log` builds: summary (has a non-scalar), one argument, then the
        // argument's descriptor (a string, public), its size and the pointer.
        let mut buf = [0u8; 12];
        buf[0] = 0x02;
        buf[1] = 1;
        buf[2] = 0x22;
        buf[3] = 8;
        buf[4..12].copy_from_slice(&(text.as_ptr() as usize).to_ne_bytes());
        // SAFETY: `FORMAT` sits in this image's os_log string section and `__dso_handle` is this
        // image's header, as the macro passes them; `buf` points at `text`, alive for the call.
        unsafe {
            _os_log_impl(
                &raw const __dso_handle as *const c_void,
                log as *mut c_void,
                kind,
                FORMAT.as_ptr(),
                buf.as_ptr(),
                buf.len() as u32,
            )
        };
    }
}

pub use system_log::system_log;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesGetAppBooleanValue(
        key: *const objc2_core_foundation::CFString,
        application: *const objc2_core_foundation::CFString,
        valid: *mut u8,
    ) -> u8;
    static kCFPreferencesAnyApplication: *const objc2_core_foundation::CFString;
}

pub fn reduced_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

pub fn natural_scrolling() -> bool {
    let key = objc2_core_foundation::CFString::from_static_str("com.apple.swipescrolldirection");
    let mut valid = 0u8;
    // SAFETY: a preference read in the global domain with a valid key; `valid` outlives the call.
    let on = unsafe { CFPreferencesGetAppBooleanValue(&*key, kCFPreferencesAnyApplication, &mut valid) };
    // Unset means the default: natural.
    valid == 0 || on != 0
}
