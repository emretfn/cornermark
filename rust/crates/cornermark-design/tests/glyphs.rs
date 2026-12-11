//! Icons: our own set (DESIGN.md "İkonlar") draws every symbol the Swift UI drew, each on the
//! 16 grid with a 1.25 pt stroke in `currentColor`; a right-to-left language turns the ones that
//! point along the line (Swift `Glyph.directional`).

use cornermark_design::glyph::{FAMILIES, catalog, directional, named, names};

/// Every SF Symbol the Swift app's UI draws (from `Sources/Cornermark{Shell,Capture,Editor,
/// VideoEditor,Design}`; the app and menu bar icons are not symbols).
const SWIFT_SYMBOLS: &[&str] = &[
    "1.circle",
    "arrow.counterclockwise",
    "arrow.down.circle",
    "arrow.down.circle.fill",
    "arrow.down.right.and.arrow.up.left",
    "arrow.left.and.right.righttriangle.left.righttriangle.right",
    "arrow.triangle.2.circlepath",
    "arrow.up.and.down.righttriangle.up.righttriangle.down",
    "arrow.up.and.down.square",
    "arrow.up.and.down.text.horizontal",
    "arrow.up.left.and.arrow.down.right",
    "arrow.up.left.and.down.right.and.arrow.up.right.and.down.left",
    "arrow.up.left.and.down.right.magnifyingglass",
    "arrow.up.right",
    "arrow.uturn.backward",
    "arrow.uturn.backward.circle.fill",
    "arrow.uturn.forward",
    "backward.end.fill",
    "camera",
    "camera.viewfinder",
    "checkmark",
    "checkmark.circle",
    "checkmark.circle.fill",
    "chevron.down",
    "circle",
    "circle.fill",
    "circle.slash",
    "clock",
    "command",
    "crop",
    "cursorarrow",
    "cursorarrow.click",
    "cursorarrow.click.2",
    "cursorarrow.slash",
    "display",
    "doc.on.doc",
    "drop.halffull",
    "exclamationmark.triangle",
    "exclamationmark.triangle.fill",
    "eye",
    "eye.slash",
    "eyedropper",
    "film",
    "flashlight.on.fill",
    "folder",
    "forward.end.fill",
    "gearshape",
    "hand.draw",
    "highlighter",
    "info.circle",
    "keyboard",
    "keyboard.fill",
    "line.diagonal",
    "lock.fill",
    "lock.open",
    "lock.shield",
    "macbook",
    "macwindow",
    "mic",
    "mic.fill",
    "mic.slash",
    "mic.slash.fill",
    "minus",
    "paintpalette",
    "pause.fill",
    "pencil.tip",
    "pencil.tip.crop.circle",
    "photo",
    "photo.artframe",
    "photo.stack",
    "photo.stack.fill",
    "pin",
    "play.fill",
    "plus",
    "plus.magnifyingglass",
    "power",
    "qrcode",
    "questionmark.circle",
    "record.circle",
    "record.circle.fill",
    "rectangle",
    "rectangle.dashed",
    "rectangle.fill",
    "rectangle.stack",
    "rotate.right",
    "scissors",
    "slider.horizontal.3",
    "sparkles",
    "speaker.slash",
    "speaker.slash.fill",
    "speaker.wave.2",
    "speaker.wave.2.fill",
    "square",
    "square.and.arrow.down",
    "square.and.arrow.up",
    "squareshape.split.3x3",
    "star",
    "stop.circle",
    "text.viewfinder",
    "textformat",
    "timer",
    "trash",
    "video.fill",
    "video.slash",
    "viewfinder",
    "web.camera",
    "wind",
    "xmark",
    "xmark.circle",
];

#[test]
fn every_symbol_the_swift_ui_draws_has_an_icon() {
    let missing: Vec<_> = SWIFT_SYMBOLS.iter().filter(|n| named(n).is_none()).collect();
    assert!(missing.is_empty(), "no icon for {missing:?}");
}

#[test]
fn every_icon_keeps_the_rule_16_grid_125_stroke_current_color() {
    let families: Vec<&str> = FAMILIES.iter().map(|(f, _)| *f).collect();
    for (family, name, icon) in catalog() {
        assert!(families.contains(&family), "{name}: unknown family {family}");
        assert_eq!(icon.view, 16.0, "{name}: not on the 16 grid");
        assert!(icon.body.contains("currentColor"), "{name}: not drawn in currentColor");
        assert!(!icon.body.contains('#'), "{name}: names a colour of its own");
        for w in icon.body.split(r#"stroke-width=""#).skip(1) {
            assert!(w.starts_with(r#"1.25""#), "{name}: a stroke that is not 1.25 pt");
        }
        let stroked = icon.body.contains(r#"stroke="currentColor""#);
        assert!(!stroked || icon.body.contains(r#"stroke-width="1.25""#), "{name}: stroked without the 1.25 pt width");
    }
}

#[test]
fn the_catalog_draws_what_the_components_name() {
    // Select's chevron, the menu's and the toggle's check.
    for name in ["chevron.down", "checkmark"] {
        assert!(named(name).is_some(), "no glyph {name}");
    }
    assert!(named("not.a.symbol").is_none());
    let mut sorted = names().to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names().len(), "a glyph name is listed twice");
}

#[test]
fn right_to_left_turns_glyphs_that_point_along_the_line() {
    assert_eq!(directional("chevron.right", true), "chevron.left");
    assert_eq!(directional("arrow.uturn.backward", true), "arrow.uturn.forward");
    assert_eq!(directional("arrow.uturn.forward", true), "arrow.uturn.backward");
    // Left to right, nothing changes.
    assert_eq!(directional("chevron.right", false), "chevron.right");
    // A symbol that names both sides is symmetric.
    let both = "arrow.left.and.right.righttriangle.left.righttriangle.right";
    assert_eq!(directional(both, true), both);
    assert_eq!(directional("arrow.up.right", true), "arrow.up.left");
    // Nothing to turn, or no turned glyph: it stays.
    assert_eq!(directional("checkmark", true), "checkmark");
    assert_eq!(directional("rotate.right", true), "rotate.right");
}

#[test]
fn every_key_symbol_a_swift_shortcut_label_writes_is_an_icon() {
    use cornermark_design::glyph::key_symbol;
    // HotKey.keyNames, EditorShortcuts and the modifier symbols, plus Enter and Escape.
    for c in "⌘⌥⌃⇧↩⏎⎋⌫⌦⇥←→↑↓↖↘⇞⇟␣".chars() {
        let name = key_symbol(c).unwrap_or_else(|| panic!("no key glyph for {c}"));
        assert!(named(name).is_some(), "{c}: {name} is not drawn");
    }
    assert_eq!(key_symbol('A'), None);
}
