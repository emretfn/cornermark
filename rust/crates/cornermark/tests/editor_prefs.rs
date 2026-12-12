//! The editor's remembered style presets and favourite colours (Swift `EditorPreferences`):
//! written in Swift's UserDefaults JSON shapes, read back, and Swift's rules (blank names, ten
//! favourites, close colours) kept.

use cornermark::editor::prefs::{FAVORITES_KEY, Prefs, STYLE_PRESETS_KEY};
use cornermark::editor::tools::Tool;
use cornermark_core::document::Rgba;

#[test]
fn style_presets_and_favourites_survive_a_restart_in_swift_shapes() {
    let dir = std::env::temp_dir().join(format!("cornermark-editor-prefs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("editor.json");
    let prefs = Prefs::open(&file);
    let mut style = Tool::Arrow.spec().base_style;
    style.width = 9.0;
    assert!(!prefs.save_style_preset("  ", "arrow", &style), "a blank name saves nothing");
    assert!(prefs.save_style_preset("Bold red", "arrow", &style));
    assert!(prefs.save_style_preset("Bold red", "arrow", &style), "the same name replaces");
    for i in 0..12 {
        prefs.add_favorite_color(Rgba::new(f64::from(i) / 12.0, 0.5, 0.5, 1.0));
    }
    prefs.add_favorite_color(Rgba::new(11.0 / 12.0 + 0.001, 0.5, 0.5, 1.0));

    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let p = &json[STYLE_PRESETS_KEY][0];
    assert_eq!((p["name"].as_str(), p["tool"].as_str(), p["style"]["width"].as_f64()), (Some("Bold red"), Some("arrow"), Some(9.0)));
    assert_eq!(p["style"]["arrowStyle"], "classic");
    assert_eq!(json[FAVORITES_KEY].as_array().unwrap().len(), 10, "Swift keeps the last ten; a close colour is not added again");

    let again = Prefs::open(&file);
    // serde_json reads a double to within an ulp: compare what matters.
    let (a, b) = (&again.style_presets()[0], &prefs.style_presets()[0]);
    assert_eq!((a.id, &a.name, &a.tool, a.style.width, a.style.arrow_style), (b.id, &b.name, &b.tool, b.style.width, b.style.arrow_style));
    assert!(cornermark::editor::prefs::is_close(a.style.color, b.style.color));
    assert_eq!(again.favorite_colors().len(), 10);
    again.remove_favorite_color(again.favorite_colors()[0]);
    again.delete_style_preset(again.style_presets()[0].id);
    let last = Prefs::open(&file);
    assert!(last.style_presets().is_empty());
    assert_eq!(last.favorite_colors().len(), 9);
    std::fs::remove_dir_all(&dir).unwrap();
}
