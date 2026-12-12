//! The interface language: an open window and the tray menu follow a language change in place,
//! without a restart, and the pseudo language finds every string that skips the catalogs.
//! One test, because the current language is process-wide.

use cornermark::tray;
use cornermark_l10n::{self as l10n, Language};
use rune::{Env, TrayItem};
use serde_json::Value;

const SIZE: (f32, f32) = (360.0, 160.0);

/// Every node of the accessibility tree that shows text: (key, text).
fn texts(node: &Value, out: &mut Vec<(String, String)>) {
    if let Some(name) = node.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
        let key = node.get("key").and_then(Value::as_str).unwrap_or("").to_owned();
        out.push((key, name.to_owned()));
    }
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        texts(child, out);
    }
}

fn text_of(tree: &Value, key: &str) -> String {
    let mut all = Vec::new();
    texts(tree, &mut all);
    all.into_iter().find(|(k, _)| k == key).map(|(_, t)| t).unwrap_or_else(|| panic!("no text keyed {key} in {tree:#}"))
}

/// Quit's label in the menu panel, and on Windows in the tray's right-click menu.
fn quit_label() -> String {
    let panel = cornermark::actions::spec(cornermark::actions::ActionId::Quit).title();
    for item in tray::menu() {
        if let TrayItem::Action { id, label, .. } = item
            && id == "quit"
        {
            assert_eq!(label, panel);
        }
    }
    panel
}

/// Keys of strings that are not interface text and stay as they are in every language: the
/// product name and each language's own name.
const UNTRANSLATED: [&str; 2] = ["name", "language-name"];

/// Whether a text node is exempt from translation: an [`UNTRANSLATED`] key, or the product name
/// (the window's title).
fn untranslated(key: &str, text: &str) -> bool {
    UNTRANSLATED.contains(&key) || text == cornermark::identity::current().name
}

#[test]
fn an_open_window_follows_the_language_live_and_the_pseudo_language_finds_no_hard_coded_text() {
    let mut rt = cornermark::app().headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let english = rt.accessibility_json();
    assert_eq!(text_of(&english, "language-label"), "Language");
    assert_eq!(text_of(&english, "language-name"), "English");
    assert_eq!(quit_label(), "Quit Cornermark");

    // Switch while the window is open: the next frame shows German, same window, same state.
    l10n::set_language(Language::De);
    rt.frame(1.0 / 60.0);
    let german = rt.accessibility_json();
    assert_eq!(text_of(&german, "language-label"), "Sprache");
    assert_eq!(text_of(&german, "language-name"), "Deutsch");
    assert_eq!(text_of(&german, "last-link"), l10n::tr("None"));
    assert_eq!(quit_label(), "Cornermark beenden");
    assert!(!rt.state.right_to_left);

    // Arabic mirrors the window.
    l10n::set_language(Language::Ar);
    rt.frame(2.0 / 60.0);
    assert!(rt.state.right_to_left);
    assert_eq!(text_of(&rt.accessibility_json(), "language-name"), "العربية");

    // The pseudo language wraps everything that goes through the catalogs, so anything unwrapped
    // was hard-coded or did not re-render.
    l10n::set_pseudo_language(Language::Ar, |s| format!("‹{s}›"));
    rt.frame(3.0 / 60.0);
    let mut all = Vec::new();
    texts(&rt.accessibility_json(), &mut all);
    let shown: Vec<_> = all.iter().filter(|(k, t)| !untranslated(k, t)).collect();
    assert!(shown.len() >= 3, "too few strings to check: {all:?}");
    let bare: Vec<_> = shown.iter().filter(|(_, t)| !(t.starts_with('‹') && t.ends_with('›'))).collect();
    assert!(bare.is_empty(), "strings that skip the catalogs: {bare:?}");
    assert!(quit_label().starts_with('‹'));

    l10n::set_language(Language::En);
    rt.frame(4.0 / 60.0);
    assert_eq!(text_of(&rt.accessibility_json(), "language-label"), "Language");
    assert!(!rt.state.right_to_left);
}
