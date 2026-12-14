//! A shortcut's failure is written in the language of the moment, and again after a switch
//! (Swift `ChecksLocalizationWindows.swift`). Own file: it changes the process-wide language.

use cornermark::actions::{self, ActionId, Shortcuts};
use cornermark::hot_keys::{Fake, HotKeys, RegisterError};
use cornermark_l10n::Language;

#[test]
fn a_shortcut_failure_follows_the_language() {
    let fake = Fake::default();
    let mut keys = HotKeys::new(Box::new(fake.clone()));
    let mut shortcuts = Shortcuts { dev: false, ..Shortcuts::default() };
    shortcuts.custom.insert(ActionId::Ocr, actions::spec(ActionId::Area).default_hot_key(false).unwrap());
    fake.fail(actions::spec(ActionId::Window).default_hot_key(false).unwrap(), RegisterError::Taken);
    keys.apply(&shortcuts);

    cornermark_l10n::set_pseudo_language(Language::De, |s| format!("‹{s}›"));
    let failures = keys.failures();
    for id in [ActionId::Ocr, ActionId::Window] {
        let message = &failures[&id];
        assert!(message.starts_with('‹') && message.ends_with('›'), "{id:?}: {message}");
    }
    assert!(failures[&ActionId::Ocr].contains("‹Capture Area›"), "the action's title is translated too: {}", failures[&ActionId::Ocr]);

    cornermark_l10n::set_language(Language::En);
    let failures = keys.failures();
    assert_eq!(failures[&ActionId::Ocr], "Same shortcut as Capture Area");
    assert_eq!(failures[&ActionId::Window], taken());
}

/// The taken-key message names this system (D2: Windows wording on Windows).
fn taken() -> &'static str {
    if cfg!(windows) { "Taken by another app or Windows" } else { "Taken by another app or macOS" }
}
