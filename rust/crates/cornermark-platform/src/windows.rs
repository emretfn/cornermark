//! Windows: every launch, including a `cornermark-dev://` link, starts a new process. The first
//! one claims a named pipe (Rune's `single_instance`); later ones hand it their links and exit.

pub fn claim_instance(app_id: &str) -> bool {
    // The taskbar, tray and login item group the app under its id, not the executable's name.
    rune::set_app_id(app_id);
    rune::single_instance(app_id)
}

pub fn system_locale() -> Option<String> {
    use ::windows::Win32::Globalization::GetUserDefaultLocaleName;
    // LOCALE_NAME_MAX_LENGTH is 85 UTF-16 units, the terminating NUL included.
    let mut buffer = [0u16; 85];
    // SAFETY: the API writes at most `buffer.len()` units into the buffer it is given.
    let written = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    let len = usize::try_from(written).ok()?.checked_sub(1)?;
    String::from_utf16(&buffer[..len]).ok()
}

// Desktop apps need no screen or input permission on Windows. The microphone and camera privacy
// switches are read with the Windows recording sources (W tickets); allowed until then.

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

/// `ms-settings:` links open the Settings app through the shell.
pub fn open_settings_link(url: &str) -> bool {
    std::process::Command::new("explorer.exe").arg(url).spawn().is_ok()
}

/// The folder chooser arrives with the Windows shell work (W tickets).
pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    let _ = prompt;
    None
}

pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    use ::windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use ::windows::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx};
    use ::windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    use ::windows::core::PCWSTR;
    // 100 ns ticks since 1601.
    let ticks = ((seconds + 11_644_473_600.0) * 10_000_000.0) as u64;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    // SAFETY: both point at live values of the right types.
    if unsafe { FileTimeToSystemTime(&file, &mut time) }.is_err() {
        return super::iso_date(seconds);
    }
    if !utc {
        let mut local = SYSTEMTIME::default();
        // SAFETY: as above; no time zone argument means the system's.
        if unsafe { SystemTimeToTzSpecificLocalTime(None, &time, &mut local) }.is_ok() {
            time = local;
        }
    }
    // Windows names locales without BCP 47 extensions (`ar`, not `ar-u-nu-arab`).
    let name: Vec<u16> = locale.split("-u-").next().unwrap_or(locale).encode_utf16().chain(Some(0)).collect();
    let mut buffer = [0u16; 128];
    // SAFETY: `name` is NUL-terminated and outlives the call; the API writes at most `buffer.len()` units.
    let written =
        unsafe { GetDateFormatEx(PCWSTR(name.as_ptr()), DATE_LONGDATE, Some(&time), PCWSTR::null(), Some(&mut buffer), PCWSTR::null()) };
    match usize::try_from(written).ok().and_then(|n| n.checked_sub(1)) {
        Some(len) if len > 0 => String::from_utf16_lossy(&buffer[..len]),
        _ => super::iso_date(seconds),
    }
}
