//! Windows' microphone and camera privacy switches, as the Settings window reads them. The
//! decision is pure, so it runs on every platform; the registry reads behind it are Windows-only.

use cornermark_platform::DeviceAccess;
use cornermark_platform::windows_privacy::{ConsentStore, device_access};

fn store() -> ConsentStore {
    ConsentStore::default()
}

#[test]
fn a_fresh_windows_with_no_values_written_allows_desktop_apps() {
    assert_eq!(device_access(&store()), DeviceAccess::Allowed);
}

#[test]
fn every_switch_on_allows() {
    let s = ConsentStore { policy: Some(0), machine: Some("Allow".into()), user: Some("Allow".into()), desktop_apps: Some("Allow".into()) };
    assert_eq!(device_access(&s), DeviceAccess::Allowed);
}

#[test]
fn the_device_wide_switch_off_denies() {
    assert_eq!(device_access(&ConsentStore { machine: Some("Deny".into()), ..store() }), DeviceAccess::Denied);
}

#[test]
fn the_users_switch_off_denies() {
    assert_eq!(device_access(&ConsentStore { user: Some("Deny".into()), ..store() }), DeviceAccess::Denied);
}

#[test]
fn let_desktop_apps_access_off_denies() {
    assert_eq!(device_access(&ConsentStore { desktop_apps: Some("Deny".into()), ..store() }), DeviceAccess::Denied);
}

#[test]
fn group_policy_force_deny_wins_over_switches_that_allow() {
    let s = ConsentStore { policy: Some(2), user: Some("Allow".into()), desktop_apps: Some("Allow".into()), ..store() };
    assert_eq!(device_access(&s), DeviceAccess::Denied);
}

#[test]
fn group_policy_force_allow_and_user_in_control_leave_the_switches_in_charge() {
    assert_eq!(device_access(&ConsentStore { policy: Some(1), ..store() }), DeviceAccess::Allowed);
    assert_eq!(device_access(&ConsentStore { policy: Some(0), desktop_apps: Some("Deny".into()), ..store() }), DeviceAccess::Denied);
}

#[test]
fn values_compare_without_case_and_unknown_values_do_not_deny() {
    assert_eq!(device_access(&ConsentStore { user: Some("deny".into()), ..store() }), DeviceAccess::Denied);
    assert_eq!(device_access(&ConsentStore { user: Some("Prompt".into()), ..store() }), DeviceAccess::Allowed);
}

#[test]
fn the_registry_paths_are_windows_consent_store_keys() {
    use cornermark_platform::windows_privacy::Device;
    assert_eq!(Device::Microphone.capability(), "microphone");
    assert_eq!(Device::Camera.capability(), "webcam");
    assert_eq!(Device::Microphone.policy_value(), "LetAppsAccessMicrophone");
    assert_eq!(Device::Camera.policy_value(), "LetAppsAccessCamera");
}
