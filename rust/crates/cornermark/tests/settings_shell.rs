//! The app reads its settings: the timer a `timer` link uses, the shortcuts the menu panel shows,
//! and the Settings item, which goes through the same features links reach.

use cornermark::Shell;
use cornermark::actions::{ActionId, HotKey, modifiers};
use cornermark::settings::{SettingsStore, lock, shared};

#[test]
fn the_shell_reads_the_timer_and_shortcuts_from_settings() {
    let mut shell = Shell::default();
    assert_eq!(shell.timer_seconds(), 5);
    let store = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.timer_seconds = 12;
        v.custom_shortcuts.insert("area".into(), HotKey::new(40, modifiers::CONTROL | modifiers::OPTION));
        v.disabled_shortcuts.insert("ocr".into());
    });
    shell.settings = store;
    assert_eq!(shell.timer_seconds(), 12);
    let inputs = shell.panel_inputs();
    assert_eq!(inputs.shortcuts.hot_key(ActionId::Area), Some(HotKey::new(40, modifiers::CONTROL | modifiers::OPTION)));
    assert_eq!(inputs.shortcuts.hot_key(ActionId::Ocr), None);
}

#[test]
fn a_headless_run_has_no_settings_window_and_settings_reports_not_available() {
    use cornermark::dispatch::{Feature, Outcome, ShellFeatures, perform};
    use cornermark::url_action::AppAction;
    assert!(!cornermark::settings::live::open());
    assert_eq!(perform(&AppAction::OpenSettings, &mut ShellFeatures::default()), Outcome::NotAvailableYet(Feature::Settings));
}
