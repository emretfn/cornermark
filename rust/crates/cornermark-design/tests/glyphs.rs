//! Glyphs: the catalog draws every symbol the components name, and a right-to-left language
//! turns the ones that point along the line (Swift `Glyph.directional`).

use cornermark_design::glyph::{directional, named, names};

#[test]
fn the_catalog_draws_what_the_components_name() {
    // Select's chevron, the menu's and the toggle's check, Checkbox's mark.
    for name in ["chevron.down", "checkmark", "checkbox.mark"] {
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
