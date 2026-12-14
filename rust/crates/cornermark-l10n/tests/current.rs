//! The process-wide current language: lookups, live switching and its notification.
//! One test, because the current language is process-wide state.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cornermark_l10n as l10n;
use l10n::{Language, tr, tr_args, tr_ctx, tr_key, tr_plural};

#[test]
fn the_current_language_switches_live_and_tells_listeners_once_per_change() {
    // The process starts in English whatever the system language is; the app picks one at launch.
    assert_eq!(l10n::language(), Language::En);
    assert_eq!(tr("General"), "General");

    let heard = Arc::new(AtomicUsize::new(0));
    let seen = heard.clone();
    let subscription = l10n::on_change(move |now| {
        // Listeners run after the switch, so they read the new language.
        assert_eq!(now.language(), l10n::language());
        seen.fetch_add(1, Ordering::SeqCst);
    });
    let before = l10n::revision();

    assert!(l10n::set_language(Language::Tr));
    assert!(!l10n::set_language(Language::Tr), "setting the same language again is a no-op");
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    assert_eq!(l10n::revision(), before + 1);
    assert_eq!(tr("General"), "Genel");
    assert_eq!(tr_plural("{count} day", "{count} days", 3), "3 gün");
    let saved = tr_key("General");
    assert_eq!(saved.text(), "Genel");

    assert!(l10n::set_language(Language::Ar));
    assert!(l10n::is_right_to_left());
    assert_eq!(saved.text(), tr("General"), "a deferred key reads the language at the time it is read");
    assert_ne!(saved.text(), "Genel");

    l10n::set_pseudo_language(Language::Ar, |s| format!("‹{s}›"));
    assert_eq!(heard.load(Ordering::SeqCst), 3, "switching to the pseudo language always notifies");
    assert_eq!(tr("Save"), "‹Save›");
    assert_eq!(tr_args("Version {version}.", &[("version", "2".into())]), "‹Version 2.›");
    assert_eq!(tr_ctx("Capture", "button"), "‹Capture›");

    l10n::set_language(Language::En);
    assert_eq!(tr("Save"), "Save");
    assert_eq!(heard.load(Ordering::SeqCst), 4);

    drop(subscription);
    l10n::set_language(Language::De);
    assert_eq!(heard.load(Ordering::SeqCst), 4, "a dropped subscription hears nothing");
    l10n::set_language(Language::En);
}
