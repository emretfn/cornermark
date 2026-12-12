//! The menu bar or tray item opens the menu panel, as the Swift status item does on either mouse
//! button; the panel's Quit and Settings run in the app. Nothing here touches the real menu bar.

use cornermark::actions::ActionId;
use cornermark::menu::model::PanelItem;
use cornermark::tray::{self, Click};
use rune::{Env, TrayEvent, TrayItem};

#[test]
fn clicking_the_icon_toggles_the_panel() {
    assert_eq!(tray::click(&TrayEvent::Activate { token: None }), Click::TogglePanel);
}

#[cfg(target_os = "macos")]
#[test]
fn on_macos_the_item_has_no_menu_and_a_secondary_click_toggles_the_panel_too() {
    assert!(tray::menu().is_empty());
    assert_eq!(tray::click(&TrayEvent::MenuOpened), Click::TogglePanel);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn on_windows_the_right_click_menu_quits() {
    let quit = tray::menu()
        .into_iter()
        .find_map(|item| match item {
            TrayItem::Action { id, label, enabled: true } if label == "Quit Cornermark" => Some(id),
            _ => None,
        })
        .expect("the menu has an enabled Quit Cornermark item");
    assert_eq!(tray::click(&TrayEvent::Menu(quit)), Click::Quit);
}

#[test]
fn the_dev_build_shows_its_badge_beside_the_icon() {
    assert_eq!(tray::title(cornermark::identity::DEV), "DEV");
    assert_eq!(tray::title(cornermark::identity::RELEASE), "");
    let _ = TrayItem::Separator;
}

#[test]
fn quit_from_the_panel_quits_and_settings_reaches_the_app() {
    let app = cornermark::app();
    let handle = app.handle();
    let mut rt = app.headless_runtime((360.0, 160.0), Env::new(false, 1.0));
    rt.frame(0.0);
    handle.update(|s, tx| s.perform(PanelItem::Action(ActionId::Settings), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.performed, [PanelItem::Action(ActionId::Settings)]);
    assert_eq!(rt.take_shell_request(), None, "Settings does not quit");
    handle.update(|s, tx| s.perform(PanelItem::Action(ActionId::Quit), tx));
    rt.frame(2.0 / 60.0);
    assert_eq!(rt.take_shell_request(), Some(rune::Shell::Quit), "Quit Cornermark quits");
}

/// The opaque pixels' colours of the viewfinder drawn for a tray background.
fn inks(light_tray: bool) -> Vec<[u8; 3]> {
    let (side, px) = tray::icon_rgba(light_tray);
    assert_eq!(px.len(), (side * side * 4) as usize);
    let mut inks: Vec<[u8; 3]> = px.chunks(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect();
    inks.dedup();
    inks
}

#[cfg(target_os = "macos")]
#[test]
fn on_macos_the_icon_is_a_black_template_the_menu_bar_tints() {
    assert_eq!(inks(false), vec![[0, 0, 0]]);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn on_windows_the_icon_is_white_on_a_dark_taskbar_and_black_on_a_light_one() {
    assert_eq!(inks(false), vec![[255, 255, 255]]);
    assert_eq!(inks(true), vec![[0, 0, 0]]);
}
