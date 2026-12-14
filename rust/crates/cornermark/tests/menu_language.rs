//! The open menu panel follows a language change in place, and the pseudo language finds no
//! string in it that skips the catalogs. One test, because the language is process-wide.

use cornermark::menu::view::overlay_size;
use cornermark::menu::{MenuPanel, preview_app, scenes};
use cornermark_l10n::{self as l10n, Language};
use rune::{Env, Key, KeyEvent, Mods};

fn texts(rt: &rune::Runtime<MenuPanel>) -> Vec<(Option<String>, String)> {
    rt.elements().into_iter().filter_map(|e| e.text.filter(|t| !t.is_empty()).map(|t| (e.key, t))).collect()
}

#[test]
fn the_open_panel_follows_the_language_and_every_string_goes_through_the_catalogs() {
    let mut probe = MenuPanel::default();
    probe.open(scenes::full_inputs());
    let mut rt = preview_app().headless_runtime(overlay_size(&probe.model), Env::new(false, 1.0));
    rt.state.open(scenes::full_inputs());
    rt.frame(0.0);
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert!(texts(&rt).iter().any(|(_, t)| t == "Quit Cornermark"));

    l10n::set_language(Language::De);
    rt.frame(2.0 / 60.0);
    rt.frame(3.0 / 60.0);
    assert!(texts(&rt).iter().any(|(_, t)| t == "Cornermark beenden"), "{:?}", texts(&rt));
    assert!(rt.state.focus.current().is_some(), "the focus survives the switch");

    l10n::set_pseudo_language(Language::En, |s| format!("‹{s}›"));
    rt.frame(4.0 / 60.0);
    rt.frame(5.0 / 60.0);
    // Pin titles are the user's data; shortcuts are keys.
    let bare: Vec<_> = texts(&rt)
        .into_iter()
        .filter(|(_, t)| !(t.starts_with('‹') && t.ends_with('›')))
        .filter(|(_, t)| !t.starts_with("Pin ") && !t.chars().any(|c| matches!(c, '\u{2303}' | '\u{2325}' | '\u{21E7}' | '\u{2318}' | '+')))
        .filter(|(_, t)| !t.starts_with("Ctrl"))
        // A shortcut's key name beside its symbol icons: "2", "K", "F5".
        .filter(|(_, t)| !(t.chars().count() <= 3 && t.chars().all(|c| c.is_ascii_alphanumeric())))
        .collect();
    assert!(bare.is_empty(), "strings that skip the catalogs: {bare:?}");
    l10n::set_language(Language::En);
}
