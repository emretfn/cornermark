//! The menu panel in Arabic: mirrored right to left as the Swift panel is, with its capture
//! thumbnails kept left to right. One test, because the language is process-wide.

mod common;

use cornermark_l10n::{self as l10n, Language};

#[test]
fn the_menu_panel_mirrors_in_arabic() {
    l10n::set_language(Language::Ar);
    common::assert_menu_matches_golden("menu-full-ar", "menu-full", "light");
}
