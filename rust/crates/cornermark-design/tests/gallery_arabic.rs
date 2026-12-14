//! The gallery in Arabic: mirrored right to left, except what shows a picture or a keyboard
//! (position grid, key caps, image wells). One test, because the language is process-wide.

mod common;

use cornermark_l10n::{self as l10n, Language};

#[test]
fn the_gallery_in_arabic_is_mirrored() {
    l10n::set_language(Language::Ar);
    common::assert_gallery_matches_golden("gallery-ar", &["--theme", "light"]);
    l10n::set_language(Language::En);
}
