//! The menu bar or tray item quits the app from its menu, as the Swift app's menu does.

use cornermark::tray;
use rune::{TrayEvent, TrayItem};

#[test]
fn picking_quit_cornermark_from_the_menu_quits() {
    let quit = tray::menu()
        .into_iter()
        .find_map(|item| match item {
            TrayItem::Action { id, label, enabled: true } if label == "Quit Cornermark" => Some(id),
            _ => None,
        })
        .expect("the menu has an enabled Quit Cornermark item");
    assert!(tray::wants_quit(&TrayEvent::Menu(quit)));
}

#[test]
fn clicking_the_icon_does_not_quit() {
    assert!(!tray::wants_quit(&TrayEvent::Activate { token: None }));
    assert!(!tray::wants_quit(&TrayEvent::MenuOpened));
}
