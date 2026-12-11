//! The live components act through the pointer: a click picks a tile, flips a checkbox, picks a
//! place and an item of an open select. Synthetic pointer events in a headless runtime only.

use cornermark_design::gallery::{self, Gallery};
use rune::{Env, Runtime};
use serde_json::Value;

fn nodes(node: &Value, out: &mut Vec<Value>) {
    out.push(node.clone());
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        nodes(child, out);
    }
}

/// Clicks the centre of the last enabled node with `role` and `name` (the live one, after the
/// pinned specimens).
fn click(rt: &mut Runtime<Gallery>, role: &str, name: &str, t: &mut f64) {
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    let n = all
        .iter()
        .rev()
        .filter(|n| !n["states"].as_array().is_some_and(|s| s.iter().any(|x| x == "disabled")))
        .find(|n| n["role"] == role && n["name"] == name)
        .unwrap_or_else(|| panic!("no {role} {name}"));
    let b: Vec<f32> = n["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    *t += 0.5;
    rt.frame(*t);
}

#[test]
fn a_click_picks_and_toggles() {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    let mut t = 0.0;
    rt.frame(t);
    click(&mut rt, "radio-button", "Tapered", &mut t);
    assert_eq!(rt.state.style, 1);
    click(&mut rt, "radio-button", "Line", &mut t);
    assert_eq!(rt.state.tool, 2);
    assert!(rt.state.shadow);
    click(&mut rt, "check-box", "Shadow", &mut t);
    assert!(!rt.state.shadow);
    click(&mut rt, "radio-button", "Bottom center", &mut t);
    assert_eq!(rt.state.position, 7);
    click(&mut rt, "button", "Shortcuts", &mut t);
    assert_eq!(rt.state.section, 1);
    // An item of the open menu picks and closes it; the trigger opens it again.
    click(&mut rt, "menu-item-radio", "16:9", &mut t);
    assert_eq!((rt.state.ratio, rt.state.ratio_open), (4, false));
    click(&mut rt, "combo-box", "Ratio", &mut t);
    assert!(rt.state.ratio_open);
}

#[test]
fn a_press_anywhere_on_a_field_slider_sets_the_value_and_snaps_to_a_preset() {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    let n = all.iter().find(|n| n["role"] == "slider" && n["name"] == "Padding").unwrap();
    let b: Vec<f32> = n["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let y = b[1] + b[3] / 2.0;
    // 75% of 0…200 is 150; a press there sets it, with no handle to aim at.
    rt.pointer_down(b[0] + b[2] * 0.75, y);
    rt.pointer_move(b[0] + b[2] * 0.75 + 1.0, y);
    rt.pointer_up(b[0] + b[2] * 0.75 + 1.0, y);
    rt.frame(0.5);
    assert!((rt.state.padding - 151.0).abs() <= 1.0, "padding {}", rt.state.padding);
    // Within 2% of the range (4) of the 128 preset, it lands on the preset.
    rt.pointer_down(b[0] + b[2] * (130.0 / 200.0), y);
    rt.pointer_move(b[0] + b[2] * (131.0 / 200.0), y);
    rt.pointer_up(b[0] + b[2] * (131.0 / 200.0), y);
    rt.frame(1.0);
    assert_eq!(rt.state.padding, 128.0);
}
