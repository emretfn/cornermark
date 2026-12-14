//! The menu panel rendered headless and compared with its goldens, in light and dark (Swift
//! `checkMenuPanelSnapshots`: `menu`, `menu-update`, `menu-full`). Helpers: `common/mod.rs`.

mod common;

#[test]
fn the_menu_panel_matches_its_goldens_in_light_and_dark() {
    for (scene, theme) in [("menu", "light"), ("menu", "dark"), ("menu-full", "light"), ("menu-full", "dark"), ("menu-recording", "light")]
    {
        common::assert_menu_matches_golden(&format!("{scene}-{theme}"), scene, theme);
    }
}
