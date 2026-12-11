//! Every interactive component exposes an accessible role and a label (VoiceOver, Narrator),
//! with its state: checked, selected, expanded, a slider's value.

use rune::Env;
use serde_json::Value;

/// Every node of the tree, flattened.
fn nodes(node: &Value, out: &mut Vec<Value>) {
    out.push(node.clone());
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        nodes(child, out);
    }
}

fn tree() -> Vec<Value> {
    let mut rt = cornermark_design::gallery::app().headless_runtime(cornermark_design::gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    all
}

fn role(n: &Value) -> &str {
    n.get("role").and_then(Value::as_str).unwrap_or("")
}

fn name(n: &Value) -> &str {
    n.get("name").and_then(Value::as_str).unwrap_or("")
}

/// The roles of controls a person operates; each must carry a name.
const INTERACTIVE: [&str; 7] = ["button", "check-box", "radio-button", "slider", "combo-box", "menu-item-radio", "text-input"];

#[test]
fn every_interactive_component_has_a_role_and_a_label() {
    let all = tree();
    for role_name in INTERACTIVE {
        let found: Vec<&Value> = all.iter().filter(|n| role(n) == role_name).collect();
        assert!(!found.is_empty(), "the gallery shows no {role_name}");
        for n in found {
            assert!(!name(n).is_empty(), "a {role_name} has no label: {n}");
        }
    }
}

fn find<'a>(all: &'a [Value], role_name: &str, label: &str) -> Vec<&'a Value> {
    all.iter().filter(|n| role(n) == role_name && name(n) == label).collect()
}

fn has_state(n: &Value, state: &str) -> bool {
    n.get("states").and_then(Value::as_array).is_some_and(|s| s.iter().any(|x| x == state))
}

#[test]
fn state_reaches_assistive_technology() {
    let all = tree();
    // A checkbox says whether it is on, and a disabled control that it is dimmed.
    let boxes = find(&all, "check-box", "Shadow");
    assert!(boxes.iter().any(|n| has_state(n, "checked")) && boxes.iter().any(|n| has_state(n, "unchecked")));
    assert!(boxes.iter().any(|n| has_state(n, "disabled")));
    // A tool or toggle says whether it is selected; a sidebar row too.
    assert!(find(&all, "button", "Microphone").iter().all(|n| has_state(n, "selected")));
    assert!(find(&all, "button", "Keystrokes").iter().all(|n| has_state(n, "unselected")));
    assert!(find(&all, "button", "General").iter().all(|n| has_state(n, "selected")));
    // As in Swift, every icon button and sidebar row reads "Selected" or "Not selected".
    for (role_name, label) in [("button", "Microphone"), ("button", "General"), ("button", "Select")] {
        assert!(find(&all, role_name, label).iter().all(|n| n["value"] == "Selected"), "{label}");
    }
    for (role_name, label) in [("button", "Keystrokes"), ("button", "Shortcuts"), ("button", "Area"), ("button", "Crop")] {
        assert!(find(&all, role_name, label).iter().all(|n| n["value"] == "Not selected"), "{label}");
    }
    // The picked tile of a group is checked.
    assert!(find(&all, "radio-button", "Arrow").iter().any(|n| has_state(n, "checked")));
    // A slider gives its value and range, and the text it writes.
    let padding = find(&all, "slider", "Padding");
    let p = padding.first().expect("a Padding slider");
    assert_eq!(p["range"][0], 48.0);
    assert_eq!(p["range"][2], 200.0);
    assert_eq!(p["value"], "48");
    // A select reads as a pop-up with its value, expanded while its menu is open, and its rows
    // as menu items with the picked one checked.
    let ratio = find(&all, "combo-box", "Ratio");
    assert!(ratio.iter().any(|n| has_state(n, "expanded") && n["description"] == "1:1"));
    assert!(ratio.iter().any(|n| has_state(n, "collapsed")));
    assert!(find(&all, "menu-item-radio", "1:1").iter().all(|n| has_state(n, "checked")));
    // Glyphs and inner text are hidden; the control says it once.
    assert!(all.iter().all(|n| role(n) != "image" && role(n) != "icon"), "a glyph is exposed on its own");
}
