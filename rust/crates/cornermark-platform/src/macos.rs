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

pub mod screen;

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
    // SAFETY: `localtime_r` fills the struct it is given and keeps no pointer to it.
    unsafe {
        let now = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&now, &mut tm).is_null() {
            return [1970, 1, 1, 0, 0, 0];
        }
        [tm.year + 1900, tm.mon + 1, tm.mday, tm.hour, tm.min, tm.sec]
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
