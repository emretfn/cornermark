//! Every Settings pane rendered headless and compared with its golden (Swift `takeSnapshots`'
//! settings panes), light, plus General in dark. Helpers: `common/mod.rs`.

mod common;

#[test]
fn every_settings_pane_matches_its_golden() {
    for pane in ["general", "shortcuts", "quick-access", "capture", "recording", "audio", "camera", "permissions"] {
        common::assert_settings_matches_golden(&format!("settings-{pane}-light"), &format!("settings-{pane}"), "light");
    }
    common::assert_settings_matches_golden("settings-general-dark", "settings-general", "dark");
}
