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

pub mod audio;
pub mod camera;
pub mod input;
pub mod media;
pub mod stream;
pub mod windows_privacy;
pub mod windows_record;
pub mod windows_screen;
pub mod windows_text;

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

/// A date written from a date-format template (`HH:mm:ss`, `d MMM HH:mm`, `yMMMdjmm`), the way
/// macOS lays the template out for `locale` (`NSDateFormatter.setLocalizedDateFormatFromTemplate`).
/// `user_calendar` writes it in the user's calendar, as Swift's `Date.FormatStyle` does; otherwise
/// in the locale's own (a Persian interface writes Persian months, as a `DateFormatter` does).
/// Windows writes the same fields in the user's date and time pictures for `locale`; elsewhere ISO
/// `2026-11-03 14:05:09`. `seconds` counts from 1970; `utc` writes it in UTC instead of the system's
/// time zone (tests).
pub fn format_date(seconds: f64, template: &str, locale: &str, user_calendar: bool, utc: bool) -> String {
    os::format_date(seconds, template, locale, user_calendar, utc)
}

/// The local time of `seconds` after 1970: `[year, month, day, hour, minute, second]` and the
/// zone's offset from UTC in seconds then (east positive). UTC where the zone is not read.
pub fn local_time(seconds: i64) -> ([i32; 6], i64) {
    os::local_time(seconds)
}

/// The system's alert sound (a refused key): `NSBeep` on macOS, the default beep on Windows.
pub fn beep() {
    os::beep();
}

/// How much a log line matters (Swift `Logger`'s levels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Notice,
    Error,
    Fault,
}

/// Writes `line` to the system log as Swift's `Log.shell` does: on macOS the unified log under
/// `subsystem` and `category`, the whole line public (Swift's `privacy: .public`), so `log show
/// --predicate 'subsystem == "local.emretufan.cornermark"'` reads it; elsewhere nothing (the
/// caller writes standard error itself).
pub fn system_log(subsystem: &str, category: &str, level: LogLevel, line: &str) {
    os::system_log(subsystem, category, level, line);
}

/// The user's home folder: `HOME`, or the profile folder (`USERPROFILE`) on Windows. `None`
/// when the system does not say.
pub fn home_folder() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from)
}

/// The Desktop the file manager shows: on Windows the known folder `FOLDERID_Desktop`, which
/// follows a Desktop moved elsewhere or backed up by OneDrive; elsewhere `~/Desktop`.
pub fn desktop_folder() -> Option<std::path::PathBuf> {
    os::desktop_folder().or_else(|| home_folder().map(|h| h.join("Desktop")))
}

/// Where apps keep their data: `~/Library/Application Support` on macOS, the roaming
/// application data folder (`APPDATA`) on Windows, the XDG config folder elsewhere.
pub fn app_data_folder() -> Option<std::path::PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    if cfg!(target_os = "macos") {
        home_folder().map(|h| h.join("Library").join("Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| home_folder().map(|h| h.join(".config")))
    }
}

/// What this system lets the app do that some settings depend on. A setting whose feature the
/// system lacks is hidden (decided 2026-12-14; docs/windows-deviations.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supports {
    /// A sound after a capture (the system's screenshot sound).
    pub capture_sound: bool,
    /// A window capture with or without the window's shadow.
    pub window_shadow: bool,
    /// Leaving the desktop icons out of a recording.
    pub hide_desktop_icons: bool,
    /// Leaving notifications out of a recording.
    pub hide_notifications: bool,
}

/// This system's [`Supports`]: everything on macOS, none of these on Windows or elsewhere.
pub const SUPPORTS: Supports = {
    let mac = cfg!(target_os = "macos");
    Supports { capture_sound: mac, window_shadow: mac, hide_desktop_icons: mac, hide_notifications: mac }
};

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

/// Asks where to save an image with the system's save panel, `name` filled in, PNG or JPEG
/// (Swift's editor `NSSavePanel`). Blocks until it closes; `None` when cancelled or unavailable.
pub fn save_image_file(name: &str) -> Option<std::path::PathBuf> {
    os::save_image_file(name)
}

/// Asks where to save an image project (Swift's editor Save Project panel: a `.cornermark`
/// package on macOS, a folder named `….cornermark` on Windows), `name` filled in. Blocks until it
/// closes; `None` when cancelled or unavailable.
pub fn save_project_file(name: &str) -> Option<std::path::PathBuf> {
    os::save_project_file(name)
}

/// Asks where to save a copy of a video project (Swift's video editor Save As panel: a
/// `.cornermarkvideo` package on macOS, a folder named `….cornermarkvideo` on Windows), `name`
/// filled in. Blocks until it closes; `None` when cancelled or unavailable.
pub fn save_video_project_file(name: &str) -> Option<std::path::PathBuf> {
    os::save_video_project_file(name)
}

/// A picture file's pixels: straight sRGB RGBA, top row first, and the resolution it names.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Dots per inch; 72 when the file names none.
    pub dpi: f64,
}

/// Decodes a picture file's bytes with the system's decoder (ImageIO on macOS, WIC on Windows),
/// for the types the app does not read itself (HEIC, TIFF, …). `None` when it can't.
pub fn decode_image(bytes: &[u8]) -> Option<DecodedImage> {
    os::decode_image(bytes)
}

/// Asks for a picture to open with the system's open panel (Swift's editor `NSOpenPanel` with
/// image types). Blocks until it closes; `None` when cancelled or unavailable.
pub fn open_image_file() -> Option<std::path::PathBuf> {
    os::open_image_file()
}

/// The system colour picker on `rgba` (sRGB, 0…1), for a colour well (Swift `NSColorWell`):
/// macOS' colour panel, Windows' colour dialog. Blocks until it closes; `None` when cancelled
/// or unavailable.
pub fn pick_color(rgba: [f64; 4]) -> Option<[f64; 4]> {
    os::pick_color(rgba)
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

/// The local wall-clock time now: `[year, month, day, hour, minute, second]`, month and day from 1.
/// Names files (`Cornermark 2026-11-03 at 14.05.09.png`).
pub fn local_now() -> [i32; 6] {
    os::local_now()
}

/// Where the pointer is, in global AppKit points (y up), or `None` where it cannot be read. On
/// Windows the desktop's pixels are laid into points per display ([`windows_screen::Layout`]).
/// A read; no permission involved.
pub fn pointer_location() -> Option<(f64, f64)> {
    os::pointer_location()
}

/// Where the pointer is in desktop pixels (Windows' `GetCursorPos`, Rune's native display
/// space there); `None` on macOS, whose native space is points ([`pointer_location`]).
pub fn pointer_pixels() -> Option<(f64, f64)> {
    os::pointer_pixels()
}

/// The CPU time this process has used so far, user and system together, for the recording CPU
/// budget. `None` where it cannot be read.
pub fn process_cpu_time() -> Option<std::time::Duration> {
    os::process_cpu_time()
}

/// The sound after a capture: macOS plays "Grab" (or the alert sound when the system has no
/// such sound), as the Swift app does. Windows has no capture sound and plays nothing
/// (docs/windows-deviations.md).
pub fn play_capture_sound() {
    os::play_capture_sound();
}

/// Brings the app to the front so its overlay can take the keys (Swift `NSApp.activate()` in
/// `CaptureSession.start`), and answers the app that was in front, by process id, so a cancelled
/// capture can give it the focus back. Main thread only; `None` elsewhere and off macOS.
pub fn activate_app() -> Option<i32> {
    os::activate_app()
}

/// Gives the focus back to the app [`activate_app`] answered (Swift `previousApp?.activate()`).
pub fn reactivate_app(pid: i32) {
    os::reactivate_app(pid);
}

/// A running global key watch; dropping it removes it.
pub struct KeyWatch {
    _watch: os::KeyWatch,
}

/// Calls `on_escape` whenever Escape is pressed in any app, without taking the key from it (Swift
/// `NSEvent.addGlobalMonitorForEvents` in `CaptureSession.start`). macOS installs it only when
/// the app is trusted for Accessibility (read, never asked), as Swift does; Windows watches with a
/// low-level keyboard hook, which needs no permission. Install it on the UI thread; `None` when
/// nothing can watch.
pub fn watch_escape(on_escape: impl Fn() + Send + Sync + 'static) -> Option<KeyWatch> {
    os::watch_escape(on_escape).map(|w| KeyWatch { _watch: w })
}

/// The frame and the visible frame (without the menu bar and the Dock) of the display under the
/// pointer, `[x, y, width, height]` in global points (Swift `NSScreen` under `mouseLocation`;
/// Windows: the monitor's rect and work area). macOS: main thread only. `None` when unknown.
pub fn pointer_screen() -> Option<([f64; 4], [f64; 4])> {
    os::pointer_screen()
}

/// Brings this app's overlays to the virtual desktop in front before one shows (Windows keeps a
/// window on the desktop it was first shown on). macOS overlays join every Space already, so it
/// does nothing there. Call on the UI thread.
pub fn follow_current_desktop() {
    os::follow_current_desktop();
}

/// Still pictures of the screen (the Capture boundary's system side). Coordinates are global
/// AppKit points: y up, origin at the bottom left of the main display.
///
/// Nothing here asks for a permission. Callers read [`screen_capture_allowed`] first and do not
/// call in when it is false: ScreenCaptureKit itself would open the system's prompt.
pub mod screen {
    /// A connected display.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Display {
        /// `CGDirectDisplayID` on macOS, the `HMONITOR` on Windows ([`super::windows_screen::id`]).
        pub id: u32,
        /// `[x, y, width, height]` in global points.
        pub frame: [f64; 4],
        /// Pixels per point.
        pub scale: f64,
    }

    /// A window on screen.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Window {
        /// `CGWindowID` on macOS, the `HWND` on Windows.
        pub id: u32,
        pub title: String,
        pub app_name: String,
        /// `[x, y, width, height]` in global points.
        pub frame: [f64; 4],
        /// 0 for normal windows.
        pub layer: i64,
        /// Whether this process owns it.
        pub own: bool,
    }

    /// 8-bit sRGB RGBA, straight alpha, top row first.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Image {
        pub width: u32,
        pub height: u32,
        pub rgba: Vec<u8>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ScreenError {
        PermissionDenied,
        NoDisplay,
        /// No implementation on this system yet.
        Unsupported,
        Other(String),
    }

    /// The connected displays, read from the display configuration (no capture, no permission),
    /// the main/primary display first.
    pub fn displays() -> Result<Vec<Display>, ScreenError> {
        super::os::screen::displays()
    }

    /// What display `id` shows, at `width` × `height` pixels, without any window of this process.
    pub fn capture_display(id: u32, width: u32, height: u32) -> Result<Image, ScreenError> {
        super::os::screen::capture_display(id, width, height)
    }

    /// The windows on screen, front to back, this process's own included and marked.
    pub fn windows() -> Result<Vec<Window>, ScreenError> {
        super::os::screen::windows()
    }

    /// How many displays the system lets this process capture. Zero when Screen Recording is not
    /// in effect for it, even if the preflight read says granted (macOS keeps listing a
    /// process's own windows either way).
    pub fn shared_display_count() -> Result<usize, ScreenError> {
        super::os::screen::shared_display_count()
    }

    /// One window by itself through a single-window filter, whatever covers it. Windows draws no
    /// window shadow into a capture, so `include_shadow` does nothing there.
    pub fn capture_window(id: u32, include_shadow: bool) -> Result<Image, ScreenError> {
        super::os::screen::capture_window(id, include_shadow)
    }

    /// The overlay target for display `id` (Rune names Windows displays by `HMONITOR`).
    pub fn native_display(id: u32) -> rune::NativeDisplayId {
        if cfg!(windows) { rune::NativeDisplayId::Windows(super::windows_screen::handle(id)) } else { rune::NativeDisplayId::MacOS(id) }
    }

    /// A window of this process for tests on Windows: four coloured quadrants
    /// ([`test_window::COLOURS`]), closed on drop. Tests capture only this window.
    #[cfg(windows)]
    pub use super::os::screen::test_window;
}

/// Text and QR codes in a picture, recognized on the device (the Text recognition boundary's
/// system side): macOS uses Vision, as the Swift app does; Windows uses Windows.Media.Ocr and a
/// pure-Rust QR decoder ([`windows_text`]). On other systems [`recognize`](text::recognize)
/// answers `Unsupported`.
///
/// Nothing here touches the screen or asks for a permission: the picture is passed in.
pub mod text {
    /// Something the recognizer found.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Found {
        pub text: String,
        /// `[x, y, width, height]`, 0…1 of the picture, origin at the bottom left (Vision's).
        pub bounding_box: [f64; 4],
    }

    /// What one recognition found, in the recognizer's own order.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Recognized {
        /// The best candidate of each line of text.
        pub lines: Vec<Found>,
        /// Each readable QR code's payload.
        pub qr_codes: Vec<Found>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum RecognizeError {
        /// No recognizer on this system yet.
        Unsupported,
        /// The recognizer failed; its description.
        Failed(String),
    }

    /// Whether this system has a recognizer ([`recognize`] does not answer `Unsupported`).
    pub fn available() -> bool {
        super::os::text::AVAILABLE
    }

    /// Recognizes text (accurate, with language correction and automatic language detection,
    /// preferring Turkish and US English when the recognizer has them) and QR codes in a
    /// `width` × `height` picture of 8-bit sRGB RGBA, straight alpha, top row first. Blocking and
    /// slow (hundreds of milliseconds): call it off the UI thread.
    pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<Recognized, RecognizeError> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return Err(RecognizeError::Failed("The picture is empty".into()));
        }
        super::os::text::recognize(width, height, rgba)
    }
}

/// UTC now as `[year, month, day, hour, minute, second]` (civil-from-days), for systems whose
/// local time is not read yet.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn utc_now() -> [i32; 6] {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    civil(secs)
}

/// Days from 1970-01-01 to `year-month-day` (Howard Hinnant's days-from-civil).
#[cfg_attr(not(windows), allow(dead_code))]
fn days_from_civil(year: i32, month: i32, day: i32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `[year, month, day, hour, minute, second]` of `secs` after 1970-01-01 00:00:00.
fn civil(secs: i64) -> [i32; 6] {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    [year as i32, month as i32, day as i32, (rem / 3600) as i32, (rem % 3600 / 60) as i32, (rem % 60) as i32]
}

/// Whether the system hands a file opened with the app over as a launch argument (Windows),
/// rather than as an open-files event (macOS).
pub const OPENS_FILES_AS_ARGUMENTS: bool = cfg!(windows);

/// How this system's menu bar or tray shows the app's item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayStyle {
    /// The system tints the icon to suit the bar (a macOS template image), so the app draws it in
    /// black; otherwise the app picks the ink for the taskbar ([`tray_is_light`]).
    pub tinted: bool,
    /// Every click on the item, a secondary one included, opens the app's panel, and the item
    /// has no menu (macOS); otherwise a right click shows a menu with Quit and a tooltip names
    /// the item (Windows).
    pub panel_on_every_click: bool,
    /// The item sits in a menu bar along the top, its panel hanging below it (macOS); otherwise
    /// in a taskbar's notification area, the panel beside it.
    pub in_menu_bar: bool,
}

/// This system's [`TrayStyle`].
pub const TRAY: TrayStyle = {
    let mac = cfg!(target_os = "macos");
    TrayStyle { tinted: mac, panel_on_every_click: mac, in_menu_bar: mac }
};

/// The ink of a tray icon on a light (`true`) or dark taskbar: black where the system tints it.
pub fn tray_ink(light_tray: bool) -> [u8; 4] {
    if TRAY.tinted || light_tray { [0, 0, 0, 255] } else { [255, 255, 255, 255] }
}

/// Whether the command key is Ctrl (Windows) rather than ⌘ (Rune's `cmd`, macOS).
pub const COMMAND_IS_CONTROL: bool = !cfg!(target_os = "macos");

/// Whether the command key is held: ⌘ on macOS, Ctrl elsewhere.
pub fn command_held(mods: rune::Mods) -> bool {
    if COMMAND_IS_CONTROL { mods.ctrl } else { mods.cmd }
}

/// Whether the key Carbon's command bit stands for is held: ⌘ on macOS (Rune may report it as
/// `logo`), the Windows key elsewhere.
pub fn command_bit_held(mods: rune::Mods) -> bool {
    if COMMAND_IS_CONTROL { mods.logo } else { mods.cmd || mods.logo }
}

/// Whether a window's own buttons sit at the leading end of its title bar (macOS), so a
/// transparent title bar's content starts after them; Windows puts them at the trailing end.
pub const WINDOW_BUTTONS_LEADING: bool = cfg!(target_os = "macos");

/// Whether F11 enters full screen (Windows); macOS uses ⌃⌘F.
pub const FULL_SCREEN_IS_F11: bool = cfg!(windows);

/// Whether `raw` is an absolute path: a leading `/`, and on Windows also a drive or UNC path.
pub fn is_absolute_path(raw: &str) -> bool {
    raw.starts_with('/') || (cfg!(windows) && std::path::Path::new(raw).is_absolute())
}

/// The canonical form of an existing path, as people write it: Windows' verbatim `\\?\C:\…`
/// answer loses its prefix (a verbatim UNC path keeps it). `None` when it does not exist.
pub fn canonical_path(raw: &str) -> Option<std::path::PathBuf> {
    let p = std::fs::canonicalize(raw).ok()?;
    if cfg!(windows)
        && let Some(rest) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && !rest.starts_with("UNC\\")
    {
        return Some(std::path::PathBuf::from(rest));
    }
    Some(p)
}

/// The path of a `file://` URL's decoded path part: on Windows `/C:/x` becomes `C:/x`.
pub fn file_url_path(path: String) -> String {
    if cfg!(windows) && path.len() > 2 && path.as_bytes()[2] == b':' { path[1..].to_owned() } else { path }
}

/// Whether scrolling is "natural": content follows the fingers on a trackpad. macOS reads the
/// system setting (`com.apple.swipescrolldirection`, on unless turned off), as Swift's
/// `isDirectionInvertedFromDevice` reports it per event. Windows and elsewhere answer true:
/// the precision touchpad's direction setting is not read (docs/windows-deviations.md).
pub fn natural_scrolling() -> bool {
    os::natural_scrolling()
}

/// Whether the system asks for less motion (macOS Reduce Motion, Swift `DS.Motion.isReduced`;
/// Windows "Show animations in Windows" turned off). Elsewhere false.
pub fn reduced_motion() -> bool {
    os::reduced_motion()
}
