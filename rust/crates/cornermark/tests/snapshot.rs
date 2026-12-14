//! Headless Rune snapshots: the app's view rendered offscreen to PNG and compared with a
//! golden image in tests/snapshots/. Nothing touches the real screen. Helpers: `common/mod.rs`.

mod common;

#[test]
fn the_app_view_matches_its_golden() {
    common::assert_app_matches_golden("app");
}
