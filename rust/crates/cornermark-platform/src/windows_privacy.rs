//! Windows' microphone and camera privacy switches (Settings › Privacy & security), as stored in
//! the capability consent store. Reading them never prompts. The decision lives here, apart from
//! the registry reads in `windows.rs`, so every platform's tests cover it.
//!
//! A desktop (unpackaged) app may use the device unless one of these says no:
//! - group policy `HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy\LetAppsAccess<Device>`
//!   (DWORD: 0 user in control, 1 force allow, 2 force deny);
//! - "Microphone access" for the whole device:
//!   `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\<cap>`
//!   `Value`;
//! - the same switch for the signed-in user: `HKCU\…\ConsentStore\<cap>` `Value`;
//! - "Let desktop apps access your microphone": `HKCU\…\ConsentStore\<cap>\NonPackaged` `Value`.
//!
//! Each `Value` is `Allow` or `Deny`; a missing value means the switch was never turned off.
//! Windows has no "not asked yet" for desktop apps, so the answer is Allowed or Denied.

use crate::DeviceAccess;

/// The consent store's key under `…\CapabilityAccessManager\ConsentStore`.
pub const CONSENT_STORE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
/// The group policy key.
pub const POLICY_KEY: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";

/// A device with a privacy switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Microphone,
    Camera,
}

impl Device {
    /// The capability's key name in the consent store.
    pub fn capability(self) -> &'static str {
        match self {
            Device::Microphone => "microphone",
            Device::Camera => "webcam",
        }
    }

    /// The group policy value that governs it.
    pub fn policy_value(self) -> &'static str {
        match self {
            Device::Microphone => "LetAppsAccessMicrophone",
            Device::Camera => "LetAppsAccessCamera",
        }
    }
}

/// What the registry holds for one device; `None` where nothing is written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsentStore {
    /// Group policy `LetAppsAccess<Device>`.
    pub policy: Option<u32>,
    /// The device-wide switch (HKLM).
    pub machine: Option<String>,
    /// The user's switch (HKCU).
    pub user: Option<String>,
    /// The user's switch for desktop apps (HKCU `NonPackaged`).
    pub desktop_apps: Option<String>,
}

/// Whether a desktop app may use the device, from what the store holds.
pub fn device_access(store: &ConsentStore) -> DeviceAccess {
    const FORCE_DENY: u32 = 2;
    let denies = |v: &Option<String>| v.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("Deny"));
    if store.policy == Some(FORCE_DENY) || denies(&store.machine) || denies(&store.user) || denies(&store.desktop_apps) {
        DeviceAccess::Denied
    } else {
        DeviceAccess::Allowed
    }
}
