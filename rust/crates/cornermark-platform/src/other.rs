//! Platforms the app doesn't ship on (Linux CI helpers, docs builds): no claim.

pub fn claim_instance(app_id: &str) -> bool {
    let _ = app_id;
    true
}

pub fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_NUMERIC", "LANG"]
        .into_iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .map(|v| v.split('.').next().unwrap_or_default().to_owned())
}

pub fn screen_capture_allowed() -> bool {
    true
}

pub fn input_monitoring_allowed() -> bool {
    true
}

pub fn microphone_access() -> super::DeviceAccess {
    super::DeviceAccess::Allowed
}

pub fn camera_access() -> super::DeviceAccess {
    super::DeviceAccess::Allowed
}

pub fn open_settings_link(url: &str) -> bool {
    let _ = url;
    false
}

pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    let _ = prompt;
    None
}

pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    let _ = (locale, utc);
    super::iso_date(seconds)
}

pub fn format_date(seconds: f64, template: &str, locale: &str, user_calendar: bool, utc: bool) -> String {
    let _ = (template, locale, user_calendar, utc);
    let [_, _, _, h, m, s] = super::civil(seconds.floor() as i64);
    format!("{} {h:02}:{m:02}:{s:02}", super::iso_date(seconds))
}

pub fn local_time(seconds: i64) -> ([i32; 6], i64) {
    (super::civil(seconds), 0)
}

pub fn tray_is_light() -> bool {
    false
}

pub fn watch_tray_theme(on_change: impl Fn(bool) + Send + 'static) {
    let _ = on_change;
}

pub fn local_now() -> [i32; 6] {
    super::utc_now()
}

pub fn play_capture_sound() {}

pub fn pointer_location() -> Option<(f64, f64)> {
    None
}

/// Screen capture on this system arrives with its own ticket (Windows: W2).
pub mod screen {
    use crate::screen::{Display, Image, ScreenError, Window};

    pub fn displays() -> Result<Vec<Display>, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn capture_display(_id: u32, _width: u32, _height: u32) -> Result<Image, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn windows() -> Result<Vec<Window>, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn shared_display_count() -> Result<usize, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn capture_window(_id: u32, _include_shadow: bool) -> Result<Image, ScreenError> {
        Err(ScreenError::Unsupported)
    }
}

pub fn swap_paths(_: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub fn activate_app() -> Option<i32> {
    None
}

pub fn reactivate_app(_pid: i32) {}

pub struct KeyWatch;

pub fn watch_escape(_on_escape: impl Fn() + Send + Sync + 'static) -> Option<KeyWatch> {
    None
}

pub fn pointer_screen() -> Option<([f64; 4], [f64; 4])> {
    None
}
