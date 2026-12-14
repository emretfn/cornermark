//! Headless snapshots in other languages: Arabic (mirrored right to left) and the pseudo
//! language, whose every catalog string is wrapped in ‹›, so a hard-coded string shows bare.
//! One test, because the current language is process-wide.

mod common;

use cornermark_l10n::{self as l10n, Language};

#[test]
fn the_app_view_in_arabic_and_in_the_pseudo_language_matches_its_goldens() {
    l10n::set_language(Language::Ar);
    common::assert_app_matches_golden("app-ar");
    l10n::set_pseudo_language(Language::Ar, |s| format!("‹{s}›"));
    common::assert_app_matches_golden("app-pseudo-ar");
    l10n::set_language(Language::En);
}
