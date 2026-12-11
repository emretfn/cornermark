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
