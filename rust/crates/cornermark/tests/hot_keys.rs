//! Global shortcuts over a fake registrar (Swift `HarnessShell/ChecksCore.swift` `checkHotKeys`):
//! nothing is registered with the system, no key is taken from the user.

use cornermark::actions::{self, ActionId, HotKey, Shortcuts, modifiers};
use cornermark::hot_keys::{Fake, HotKeys, RegisterError};
use cornermark::settings::HotKeyStatus;

/// The release build's defaults, so the expected keys read as Swift's table: ⌃⇧1…9.
fn release() -> Shortcuts {
    Shortcuts { dev: false, ..Shortcuts::default() }
}

const CONTROL_SHIFT: u32 = modifiers::CONTROL | modifiers::SHIFT;

#[test]
fn all_nine_default_shortcuts_are_registered_and_the_rest_are_unassigned() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    keys.apply(&release());
    let registered = fake.registered();
    assert_eq!(registered.len(), 9, "{registered:?}");
    assert_eq!(fake.action_on(HotKey::new(19, CONTROL_SHIFT)), Some(ActionId::Area), "⌃⇧2 runs Capture Area");
    assert_eq!(fake.action_on(HotKey::new(18, CONTROL_SHIFT)), Some(ActionId::AllInOne), "⌃⇧1 runs All-in-One");
    assert_eq!(fake.action_on(HotKey::new(28, CONTROL_SHIFT)), Some(ActionId::Timer), "⌃⇧8 runs the timer");
    assert_eq!(keys.status(ActionId::Area), HotKeyStatus::Registered);
    assert_eq!(keys.status(ActionId::History), HotKeyStatus::Unassigned);
    assert!(keys.failures().is_empty());
}

#[test]
fn the_dev_build_registers_its_defaults_with_option_added() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    keys.apply(&Shortcuts { dev: true, ..Shortcuts::default() });
    assert_eq!(fake.action_on(HotKey::new(19, CONTROL_SHIFT | modifiers::OPTION)), Some(ActionId::Area));
    assert_eq!(fake.action_on(HotKey::new(19, CONTROL_SHIFT)), None);
}

#[test]
fn a_key_taken_by_another_app_says_so_and_reapplying_unregisters_first() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    keys.apply(&release());
    let window = actions::spec(ActionId::Window).default_hot_key(false).unwrap();
    fake.fail(window, RegisterError::Taken);
    keys.apply(&release());
    assert_eq!(keys.failures().get(&ActionId::Window).map(String::as_str), Some(taken()));
    assert_eq!(keys.status(ActionId::Window), HotKeyStatus::Failed(taken().into()));
    assert_eq!(fake.registered().len(), 8, "the others still register");
    assert!(fake.unregister_calls() >= 2, "re-applying unregisters first");
}

#[test]
fn two_actions_on_one_key_the_second_reports_the_conflict_and_the_first_keeps_it() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    let mut shortcuts = release();
    shortcuts.custom.insert(ActionId::Ocr, actions::spec(ActionId::Area).default_hot_key(false).unwrap());
    keys.apply(&shortcuts);
    assert_eq!(keys.failures().get(&ActionId::Ocr).map(String::as_str), Some("Same shortcut as Capture Area"));
    assert_eq!(keys.status(ActionId::Area), HotKeyStatus::Registered);
    assert_eq!(fake.action_on(HotKey::new(19, CONTROL_SHIFT)), Some(ActionId::Area));
}

#[test]
fn an_unknown_registration_error_is_reported_with_its_code() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    let odd = HotKey::new(40, CONTROL_SHIFT);
    fake.fail(odd, RegisterError::Code(-50));
    let mut shortcuts = release();
    shortcuts.custom.insert(ActionId::Timer, odd);
    keys.apply(&shortcuts);
    assert_eq!(keys.failures().get(&ActionId::Timer).map(String::as_str), Some("Registration failed (error -50)"));
}

#[test]
fn disabling_every_shortcut_registers_nothing() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    keys.apply(&release());
    let mut off = release();
    off.disabled = actions::specs().iter().map(|s| s.id).collect();
    keys.apply(&off);
    assert!(fake.registered().is_empty());
    assert!(actions::specs().iter().all(|s| keys.status(s.id) == HotKeyStatus::Unassigned));
}

#[test]
fn a_rebound_shortcut_moves_the_registration_to_the_new_key() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    keys.apply(&release());
    let custom = HotKey::new(40, modifiers::CONTROL | modifiers::OPTION);
    let mut shortcuts = release();
    shortcuts.custom.insert(ActionId::Area, custom);
    keys.apply(&shortcuts);
    assert_eq!(fake.action_on(custom), Some(ActionId::Area));
    assert_eq!(fake.action_on(HotKey::new(19, CONTROL_SHIFT)), None, "the old key is free again");
}

#[test]
fn before_anything_is_applied_every_shortcut_reads_off() {
    let keys = HotKeys::new(Box::new(Fake::default()));
    assert_eq!(keys.status(ActionId::Area), HotKeyStatus::Unassigned);
    assert!(keys.statuses().is_empty());
}

/// The taken-key message names this system (D2: Windows wording on Windows).
fn taken() -> &'static str {
    if cfg!(windows) { "Taken by another app or Windows" } else { "Taken by another app or macOS" }
}
