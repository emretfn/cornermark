//! Platform modules: one per OS, each behind the same small functions, so the rest of the
//! workspace never branches on the OS itself.
//!
//! This is the only crate where `unsafe` may appear, and only inside a per-OS module
//! (`#[allow(unsafe_code)]` on the `mod` line below). The crate root denies it; every other
//! crate forbids it through `[workspace.lints]`.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(not(any(target_os = "macos", windows)))]
mod other;
#[cfg(not(any(target_os = "macos", windows)))]
use other as os;

pub mod windows_privacy;

/// Prepares this process to be the app's one running instance, before any window or tray icon
/// exists. `app_id` is the bundle identifier; `schemes` are the URL schemes the app owns.
///
/// Returns false when another instance already runs and has been handed this launch's links:
/// the caller then returns from `main` without starting.
pub fn claim_instance(app_id: &str, schemes: &[&str]) -> bool {
    // Only launch arguments on our own schemes count as links.
    rune::url_schemes(schemes.iter().copied());
    os::claim_instance(app_id)
}

/// The system's locale for numbers and dates, as the OS names it: macOS `NSLocale.current`
/// (`de_CH`, `en_US@rg=dezzzz`), Windows' user locale name (`de-CH`), elsewhere `LC_ALL`,
/// `LC_NUMERIC` or `LANG`. `None` when unknown. Reading it needs no permission.
pub fn system_locale() -> Option<String> {
    os::system_locale().filter(|l| !l.is_empty())
}

/// Whether the app may use a camera or microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAccess {
    Allowed,
    Denied,
    /// The system has not asked yet (macOS). Asking happens in the recording flows.
    NotAsked,
}

// Status reads. None of these asks for a permission or shows a prompt: macOS
// `CGPreflightScreenCaptureAccess`, `IOHIDCheckAccess` and `AVCaptureDevice.authorizationStatus`
// only read the system's answer. Windows has no per-app screen or input permission for desktop
// apps; its microphone and camera answers come from the privacy switches in the registry
// ([`windows_privacy`]).

/// Screen Recording.
pub fn screen_capture_allowed() -> bool {
    os::screen_capture_allowed()
}

/// Input Monitoring (listening to keys and clicks).
pub fn input_monitoring_allowed() -> bool {
    os::input_monitoring_allowed()
}

pub fn microphone_access() -> DeviceAccess {
    os::microphone_access()
}

pub fn camera_access() -> DeviceAccess {
    os::camera_access()
}

/// Opens a system settings link (`x-apple.systempreferences:…`, `ms-settings:…`) in the system's
/// settings app. Returns false when it could not be handed over.
pub fn open_settings_link(url: &str) -> bool {
    os::open_settings_link(url)
}

/// Whether the tray sits on a light taskbar (Windows' "default Windows mode"), so its icon is
/// drawn dark; false on a dark one. macOS tints the menu bar icon itself: always false there.
pub fn tray_is_light() -> bool {
    os::tray_is_light()
}

/// Calls `on_change` with [`tray_is_light`]'s new answer whenever the taskbar's mode changes,
/// from a thread of its own that sleeps until the system says so (Windows). Elsewhere it does
/// nothing.
pub fn watch_tray_theme(on_change: impl Fn(bool) + Send + 'static) {
    os::watch_tray_theme(on_change);
}

/// Asks for a folder with the system's folder chooser, `prompt` on its default button. Blocks
/// until it closes; `None` when cancelled or unavailable.
pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    os::pick_folder(prompt)
}
