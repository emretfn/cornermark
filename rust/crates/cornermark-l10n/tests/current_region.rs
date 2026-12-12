//! The process-wide language with the system locale: a region change alone re-renders too.
//! One test, because the current language is process-wide.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cornermark_l10n::{self as l10n, Language, tr_plural};

#[test]
fn switching_follows_the_system_region_and_tells_listeners_once_per_change() {
    let heard = Arc::new(AtomicUsize::new(0));
    let seen = heard.clone();
    let _s = l10n::on_change(move |_| {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    assert!(l10n::set_language_in(Language::De, "en_US"));
    assert!(!l10n::set_language_in(Language::De, "en_US"), "same language, same locale: no change");
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    assert_eq!(l10n::current().locale_tag(), "de");
    assert!(tr_plural("{count} day", "{count} days", 1_200).starts_with("1.200"));

    assert!(l10n::set_language_in(Language::De, "de_CH"), "the locale changed, so the window must re-render");
    assert_eq!(heard.load(Ordering::SeqCst), 2);
    assert_eq!(l10n::current().locale_tag(), "de-CH");
    assert!(tr_plural("{count} day", "{count} days", 1_200).starts_with("1'200"));

    l10n::set_language_in(Language::En, "en_US");
}
