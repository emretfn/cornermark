//! Reduce Motion takes the press feedback away, as in Swift: a pressed control keeps its size.

use cornermark_design::gallery;
use rune::Env;
use serde_json::Value;

fn nodes(node: &Value, out: &mut Vec<Value>) {
    out.push(node.clone());
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        nodes(child, out);
    }
}

/// The widths of the gallery's primary buttons (normal, hover, pressed, disabled).
fn primary_widths(reduced: bool) -> Vec<f64> {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    all.iter().filter(|n| n["role"] == "button" && n["name"] == "Copy").take(4).map(|n| n["bounds"][2].as_f64().unwrap()).collect()
}

#[test]
fn a_pressed_button_shrinks_to_96_percent_except_under_reduce_motion() {
    let normal = primary_widths(false);
    assert!((normal[2] / normal[0] - 0.96).abs() < 0.005, "pressed {} vs {}", normal[2], normal[0]);
    let reduced = primary_widths(true);
    assert_eq!(reduced[2], reduced[0]);
}

/// The select menu's (scale, opacity) a moment after a press opens it.
fn menu_entrance(reduced: bool) -> (f32, f32) {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt.frame(1.0);
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    rt.frame(1.0);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    let field = all.iter().rev().find(|n| n["role"] == "combo-box" && n["name"] == "Ratio").unwrap();
    let (x, y) = (field["bounds"][0].as_f64().unwrap() as f32 + 20.0, field["bounds"][1].as_f64().unwrap() as f32 + 14.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(0.03);
    let e = rt.elements().into_iter().find(|e| e.role == "menu").expect("an open menu");
    (e.scale, e.opacity)
}

#[test]
fn a_select_menu_grows_as_it_fades_in_except_under_reduce_motion_where_it_only_fades() {
    let (scale, opacity) = menu_entrance(false);
    assert!(scale < 1.0 && opacity < 1.0, "{scale} {opacity}");
    let (scale, opacity) = menu_entrance(true);
    assert_eq!(scale, 1.0);
    assert!(opacity < 1.0, "still fades: {opacity}");
}
