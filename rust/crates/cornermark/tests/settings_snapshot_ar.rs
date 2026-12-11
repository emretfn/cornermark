//! The Settings window in Arabic: the sidebar on the right, every row mirrored. Its own process,
//! because the language is process-wide.

mod common;

#[test]
fn settings_mirror_in_arabic() {
    cornermark_l10n::set_language(cornermark_l10n::Language::Ar);
    common::assert_settings_matches_golden("settings-general-ar", "settings-general", "light");
    common::assert_settings_matches_golden("settings-recording-ar", "settings-recording", "light");
}
