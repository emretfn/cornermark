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
    // The menu the gallery opened with closed at the first click elsewhere; the field opens it,
    // an item picks and closes it, and the field opens it again.
    assert!(!rt.state.ratio_menu.is_open());
    click(&mut rt, "combo-box", "Ratio", &mut t);
    click(&mut rt, "menu-item-radio", "16:9", &mut t);
    assert_eq!((rt.state.ratio, rt.state.ratio_menu.is_open()), (4, false));
    click(&mut rt, "combo-box", "Ratio", &mut t);
    assert!(rt.state.ratio_menu.is_open());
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

/// The live track's thumb, `[x, width]` as drawn now.
fn thumb(rt: &Runtime<Gallery>) -> [f32; 2] {
    let e = rt.elements().into_iter().find(|e| e.test_id.as_deref() == Some("segments-thumb")).expect("a thumb");
    [e.rect[0], e.rect[2]]
}

#[test]
fn a_click_slides_the_track_thumb_while_keys_and_code_move_it_at_once() {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);
    let medium = thumb(&rt);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    let high = all.iter().find(|n| n["role"] == "radio-button" && n["name"] == "High").unwrap();
    let b: Vec<f32> = high["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    rt.pointer_down(b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    rt.pointer_up(b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    // `frame` takes the time since the last frame.
    rt.frame(1.0 / 60.0);
    rt.frame(0.05);
    let sliding = thumb(&rt);
    assert_eq!(rt.state.quality_pick, 2);
    assert!(sliding[0] > medium[0] + 1.0 && sliding[0] < b[0] - 1.0, "mid-slide at {sliding:?}, from {medium:?} to {b:?}");
    rt.frame(0.5);
    let at_high = thumb(&rt);
    assert!((at_high[0] - b[0]).abs() < 0.5, "{at_high:?} vs {b:?}");

    // Space on the focused choice before it: at once.
    rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { shift: true, ..rune::Mods::default() } });
    rt.frame(1.0 / 60.0);
    rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.quality_pick, 1);
    assert_eq!(thumb(&rt), medium, "keys move it at once");

    // A change from code (nothing in the window asked for it): at once.
    rt.update(|g, _| g.quality_pick = 0);
    rt.frame(1.0 / 60.0);
    assert!(thumb(&rt)[0] < medium[0] - 10.0);
    let low = thumb(&rt);
    rt.frame(0.5);
    assert_eq!(thumb(&rt), low);
}

#[test]
fn arrows_step_a_twentieth_shift_five_times_and_home_and_end_go_to_the_ends() {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    let n = all.iter().find(|n| n["role"] == "slider" && n["name"] == "Padding").unwrap();
    let b: Vec<f32> = n["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    // A press at 50% (100) focuses it.
    let (x, y) = (b[0] + b[2] * 0.5, b[1] + b[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.padding, 100.0);
    let press = |rt: &mut Runtime<Gallery>, key: rune::Key, shift: bool| {
        rt.key(rune::KeyEvent { key, mods: rune::Mods { shift, ..rune::Mods::default() } });
        rt.frame(1.0 / 60.0);
        rt.state.padding
    };
    // 200 / 20 = 10 a step.
    assert_eq!(press(&mut rt, rune::Key::Right, false), 110.0);
    assert_eq!(press(&mut rt, rune::Key::Up, false), 120.0);
    assert_eq!(press(&mut rt, rune::Key::Left, true), 70.0);
    assert_eq!(press(&mut rt, rune::Key::Down, true), 20.0);
    // Keys don't snap to presets (64, 128): 20 + 50 = 70.
    assert_eq!(press(&mut rt, rune::Key::Right, true), 70.0);
    assert_eq!(press(&mut rt, rune::Key::Home, false), 0.0);
    assert_eq!(press(&mut rt, rune::Key::Down, false), 0.0, "clamped");
    assert_eq!(press(&mut rt, rune::Key::End, false), 200.0);
}
