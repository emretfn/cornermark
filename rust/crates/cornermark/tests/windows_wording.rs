//! The Windows wording (decided 2026-12-14): shortcut labels, the recorder's hint and the editor
//! keys use the key names Windows prints in the interface language (German `Strg`, `Umschalt`).
//! One test: it switches the process-wide language.

use cornermark::actions::{HotKey, KeyLabels, modifiers};
use cornermark::settings::editor_keys::{Chord, ChordKey, m};
use cornermark::settings::recorder::{modifier_hint, modifier_symbols};
use cornermark_l10n::{Language, set_language};

#[test]
fn windows_key_names_follow_the_interface_language() {
    let two = HotKey::new(19, modifiers::CONTROL | modifiers::SHIFT);
    let save_as = Chord { key: ChordKey::Letter('s'), modifiers: m::COMMAND | m::SHIFT };

    set_language(Language::En);
    assert_eq!(two.display_string(KeyLabels::Windows), "Ctrl+Shift+2");
    assert_eq!(modifier_hint(KeyLabels::Windows), "Add Ctrl, Alt, Shift or Win");
    assert_eq!(save_as.display_for(KeyLabels::Windows), "Ctrl+Shift+S");
    assert_eq!(save_as.display_for(KeyLabels::Mac), "\u{21E7}\u{2318}S", "macOS keeps its symbols");

    set_language(Language::De);
    assert_eq!(two.display_string(KeyLabels::Windows), "Strg+Umschalt+2");
    assert_eq!(modifier_symbols(modifiers::CONTROL | modifiers::OPTION, KeyLabels::Windows), "Strg+Alt+");
    assert_eq!(modifier_hint(KeyLabels::Windows), "Strg, Alt, Umschalt oder Win hinzufügen");
    assert_eq!(save_as.display_for(KeyLabels::Windows), "Strg+Umschalt+S");
    set_language(Language::En);
}
