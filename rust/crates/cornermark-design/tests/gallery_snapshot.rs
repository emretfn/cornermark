//! The gallery, headless, in light, dark and with Increase Contrast, against approved images.

mod common;

use common::assert_gallery_matches_golden;

#[test]
fn the_gallery_in_light() {
    assert_gallery_matches_golden("gallery-light", &["--theme", "light"]);
}

#[test]
fn the_gallery_in_dark() {
    assert_gallery_matches_golden("gallery-dark", &["--theme", "dark"]);
}

#[test]
fn the_gallery_with_increase_contrast() {
    assert_gallery_matches_golden("gallery-increased-contrast", &["--theme", "light", "--prefer", "increase-contrast"]);
}
