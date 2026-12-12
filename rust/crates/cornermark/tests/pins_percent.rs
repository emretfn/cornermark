//! The pin menu's opacity items in all 40 languages against Swift's `.percent` formatting
//! (`fixtures/golden/pins/texts.json`). Its own process: it switches the interface language.

use cornermark::pins::model;
use cornermark_l10n::Language;

#[test]
fn opacity_items_read_as_swift_formats_them_in_every_language() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/pins/texts.json");
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let want = g["opacityTitles"].as_object().unwrap();
    assert_eq!(want.len(), Language::ALL.len());
    for language in Language::ALL {
        cornermark_l10n::set_language_in(language, "en_US");
        let got: Vec<String> = model::OPACITIES.iter().map(|&p| model::percent(p)).collect();
        assert_eq!(serde_json::to_value(&got).unwrap(), want[language.code()], "{}", language.code());
    }
    cornermark_l10n::set_language_in(Language::En, "en_US");
}
