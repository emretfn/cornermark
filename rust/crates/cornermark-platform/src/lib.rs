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
