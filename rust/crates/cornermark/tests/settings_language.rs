//! Changing the language in Settings > General switches every open window in place: the
//! Settings window keeps its pane and scroll position, and the pseudo language finds no string in
//! any pane that skips the catalogs (Swift `checkSettingsLanguageSwitch`). One test, because the
//! language is process-wide.

use std::sync::Arc;

use cornermark::menu::{MenuPanel, preview_app, scenes};
use cornermark::settings::form::metrics;
use cornermark::settings::system::Fake;
use cornermark::settings::window::{self, SCROLL_KEY};
use cornermark::settings::{Pane, SettingsStore, SettingsWindow, lock, shared};
use cornermark_l10n::{self as l10n, Language};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn texts<S>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.filter(|t| !t.is_empty())).collect()
}

fn frames<S>(rt: &mut Runtime<S>, n: usize) {
    for _ in 0..n {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<SettingsWindow>, key: &str) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let [x, y, w, h] = e.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    frames(rt, 30);
}

/// Opens the popup and picks `title` by typing it, as a long menu is used from the keyboard.
fn type_pick(rt: &mut Runtime<SettingsWindow>, key: &str, typed: &str) {
    click(rt, key);
    for c in typed.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        frames(rt, 1);
    }
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    frames(rt, 4);
}

#[allow(dead_code)]
fn pick(rt: &mut Runtime<SettingsWindow>, key: &str, title: &str) {
    click(rt, key);
    let item = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menuitemradio" && e.label.as_deref() == Some(title))
        .unwrap_or_else(|| panic!("{key} offers no {title}"));
    let [x, y, w, h] = item.rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    frames(rt, 4);
}

#[test]
fn picking_a_language_switches_every_open_window_in_place() {
    l10n::set_language(Language::En);
    let store = shared(SettingsStore::memory());
    let mut rt = window::app(store.clone(), Arc::new(Fake::default())).headless_runtime(metrics::WINDOW, Env::new(false, 1.0));
    frames(&mut rt, 2);
    let mut probe = MenuPanel::default();
    probe.open(scenes::full_inputs());
    let mut menu = preview_app().headless_runtime(cornermark::menu::view::overlay_size(&probe.model), Env::new(false, 1.0));
    menu.state.open(scenes::full_inputs());
    frames(&mut menu, 2);

    type_pick(&mut rt, "general.language", "Tü");
    assert_eq!(lock(&store).value().language, Some(Language::Tr), "the pick is stored");
    assert_eq!(l10n::language(), Language::Tr, "and the interface switches");
    frames(&mut rt, 2);
    frames(&mut menu, 2);
    assert!(texts(&rt).iter().any(|t| t == "Genel"), "the Settings window follows: {:?}", texts(&rt));
    assert!(
        texts(&menu).iter().any(|t| t == "Cornermark\u{2019}tan Çık" || t.contains("Çık")),
        "the menu panel follows: {:?}",
        texts(&menu)
    );

    type_pick(&mut rt, "general.language", "Sis");
    assert_eq!(lock(&store).value().language, None, "System clears the pick");
    assert_eq!(l10n::language(), cornermark::language::at_launch(), "and follows the system's languages");

    // The pane and the scroll position survive a language change.
    l10n::set_language(Language::En);
    frames(&mut rt, 2);
    click(&mut rt, "settings.sidebar.recording");
    rt.wheel(480.0, 280.0, -400.0);
    frames(&mut rt, 30);
    let before = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings.page.recording")).unwrap().rect;
    assert!(before[1] < -100.0, "scrolled down: {before:?}");
    l10n::set_pseudo_language(Language::Ar, |s| format!("‹{s}›"));
    frames(&mut rt, 4);
    assert_eq!(rt.state.pane, Pane::Recording);
    let after = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings.page.recording")).unwrap().rect;
    assert_eq!(after[1], before[1], "the page stays scrolled where it was");
    let _ = SCROLL_KEY;

    // Every pane: nothing skips the catalogs. Language names, formats and key names are not words.
    let names: Vec<&str> = Language::ALL.iter().map(|l| l.native_name()).collect();
    for pane in Pane::ALL {
        click(&mut rt, &format!("settings.sidebar.{}", pane.id()));
        let bare: Vec<String> = texts(&rt)
            .into_iter()
            .filter(|t| !(t.starts_with('‹') && t.ends_with('›')))
            // A shortcut spoken in words: each word is a translated key word or a key name.
            .filter(|t| {
                !t.split(' ').all(|w| {
                    (w.starts_with('‹') && w.ends_with('›')) || (w.chars().count() <= 3 && w.chars().all(|c| c.is_ascii_alphanumeric()))
                })
            })
            // A shortcut in Windows form ("Ctrl+Alt+Shift+1"): key names joined by '+'.
            .filter(|t| {
                !(t.contains('+')
                    && t.split('+').all(|k| {
                        matches!(k, "Ctrl" | "Alt" | "Shift" | "Win")
                            // Key names are translated too (de "Strg"): wrapped by the pseudo language.
                            || (k.starts_with('‹') && k.ends_with('›'))
                            || (k.chars().count() <= 3 && k.chars().all(|c| c.is_ascii_alphanumeric()))
                    }))
            })
            .filter(|t| !names.contains(&t.as_str()) && t != "PNG" && t != "JPEG")
            .filter(|t| !t.starts_with('/') && !t.contains("Desktop"))
            .filter(|t| t.chars().any(char::is_alphabetic))
            .filter(|t| !(t.chars().count() <= 3 && t.chars().all(|c| c.is_ascii_alphanumeric())))
            .collect();
        assert!(bare.is_empty(), "{pane:?}: strings that skip the catalogs: {bare:?}");
    }
    l10n::set_language(Language::En);
}
