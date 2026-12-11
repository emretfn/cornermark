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

/// A date as the system writes it in its long style, with no time (`November 3, 2026`,
/// `3. November 2026`): Swift's `Date.FormatStyle(date: .long, time: .omitted)` on macOS,
/// `GetDateFormatEx(DATE_LONGDATE)` on Windows, ISO `2026-11-03` elsewhere. `seconds` counts from
/// 1970; `locale` is a BCP 47 tag (`de-CH`, `ar-u-nu-arab`); `utc` writes the day in UTC instead of
/// the system's time zone (tests).
pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    os::long_date(seconds, locale, utc)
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

/// Exchanges two paths in one step (macOS `renamex_np(RENAME_SWAP)`, as the Swift updater swaps
/// the staged and running app): neither is ever missing, and a failure leaves both untouched. Both
/// must exist on the same volume. Elsewhere it fails with `Unsupported`.
pub fn swap_paths(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
    os::swap_paths(a, b)
}

/// `2026-11-03` in UTC: the date where no system formatter is available.
#[allow(dead_code)]
fn iso_date(seconds: f64) -> String {
    let days = (seconds / 86_400.0).floor() as i64;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
