//! `Tests/CornermarkCoreTests/InputEventsTests.swift`, ported (the project tests belong to R7/V4), and
//! the golden seam: the click rings and keystroke badge of F1's `video/tracks/*.json`, which Swift's
//! `RecordingProject.inputOverlay(at:)` wrote. Ring positions there are anchored to the smoothed
//! cursor (V4), so only their timing (radius, opacity) is compared here.

use std::path::Path;

use cornermark_core::grid_position::GridPosition;
use cornermark_core::input::{
    ClickColor, ClickEvent, ClickHighlight, ClickRing, ClickSize, ClickStyle, InputCapture, InputOverlay, InputOverlayState, KeyEvent,
    KeyLabel, KeyLabelStyle, KeyModifiers, KeystrokeDisplay, KeystrokeKeys, KeystrokeSize, KeystrokeTheme,
};
use serde_json::Value;

fn shown() -> ClickHighlight {
    ClickHighlight { is_visible: true, ..ClickHighlight::default() }
}

fn keys_shown() -> KeystrokeDisplay {
    KeystrokeDisplay { is_visible: true, keys: KeystrokeKeys::All, ..KeystrokeDisplay::default() }
}

fn state(clicks: &[ClickEvent], keys: &[KeyEvent], h: Option<ClickHighlight>, k: Option<KeystrokeDisplay>, t: f64) -> InputOverlayState {
    InputOverlay::state(clicks, keys, &h.unwrap_or_else(shown), &k.unwrap_or_else(keys_shown), t)
}

fn key(t: f64, label: &str, is_command: bool) -> KeyEvent {
    KeyEvent { t, label: label.into(), is_command }
}

fn make(code: u16, base: &str, typed: &str, m: KeyModifiers) -> Option<KeyEvent> {
    KeyLabel::make(KeyLabel::special_mac(code), base, typed, m, KeyLabelStyle::Mac)
}

#[test]
fn shortcut_shows_every_modifier_and_the_base_key() {
    let k = make(21, "4", "$", KeyModifiers::SHIFT | KeyModifiers::COMMAND).unwrap();
    assert_eq!(k.label, "\u{21E7}\u{2318}4");
    assert!(k.is_command);
    assert_eq!(make(0, "a", "\u{01}", KeyModifiers::CONTROL | KeyModifiers::OPTION).unwrap().label, "\u{2303}\u{2325}A");
}

#[test]
fn typing_shows_what_was_typed_and_option_alone_is_not_a_shortcut() {
    assert_eq!(make(0, "a", "A", KeyModifiers::SHIFT), Some(key(0.0, "A", false)));
    assert_eq!(make(12, "q", "@", KeyModifiers::OPTION), Some(key(0.0, "@", false)));
    assert_eq!(make(36, "\r", "\r", KeyModifiers::empty()).unwrap().label, "\u{21A9}");
    assert_eq!(make(49, " ", " ", KeyModifiers::COMMAND).unwrap().label, "\u{2318}\u{2423}");
    assert_eq!(make(32, "u", "", KeyModifiers::OPTION), None, "a dead key shows nothing");
    assert_eq!(make(0, "a", "\u{E000}", KeyModifiers::empty()), None, "a private-use character shows nothing");
}

#[test]
fn windows_labels_name_the_modifiers_the_windows_way() {
    let special = KeyLabel::special_windows(0x0D);
    assert_eq!(special, Some("\u{21A9}"));
    let k = KeyLabel::make(None, "4", "$", KeyModifiers::CONTROL | KeyModifiers::SHIFT, KeyLabelStyle::Windows).unwrap();
    assert_eq!((k.label.as_str(), k.is_command), ("Ctrl+Shift+4", true));
    let win = KeyLabel::make(None, "d", "d", KeyModifiers::COMMAND, KeyLabelStyle::Windows).unwrap();
    assert_eq!(win.label, "Win+D");
    let enter = KeyLabel::make(special, "\r", "\r", KeyModifiers::SHIFT, KeyLabelStyle::Windows).unwrap();
    assert_eq!((enter.label.as_str(), enter.is_command), ("Shift+\u{21A9}", false));
    // AltGr arrives as Ctrl+Alt: what it typed is typing, not a shortcut.
    let altgr = KeyLabel::make(None, "q", "@", KeyModifiers::CONTROL | KeyModifiers::OPTION, KeyLabelStyle::Windows).unwrap();
    assert_eq!((altgr.label.as_str(), altgr.is_command), ("@", false));
    assert_eq!(KeyLabel::special_windows(0x70), Some("F1"));
}

#[test]
fn shortcuts_only_keeps_command_and_control() {
    let capture = InputCapture { clicks: false, keys: Some(KeystrokeKeys::Shortcuts) };
    assert!(capture.admits_key(true));
    assert!(!capture.admits_key(false));
    assert!(!InputCapture { clicks: true, keys: None }.admits_key(true), "keys are not watched unless shown");
    assert!(InputCapture::default().is_empty());
}

#[test]
fn ring_lives_four_tenths_of_a_second_and_grows_then_fades() {
    let click = [ClickEvent { t: 1.0, x: 50.0, y: 60.0 }];
    assert!(state(&click, &[], None, None, 0.99).rings.is_empty());
    let first = state(&click, &[], None, None, 1.0).rings[0];
    assert!((first.radius - 12.0).abs() < 0.001, "starts at 60% of the medium radius");
    assert_eq!(first.opacity, 1.0);
    let late = state(&click, &[], None, None, 1.3).rings[0];
    assert!((late.radius - 20.0).abs() < 0.001);
    assert!(late.opacity < 0.6);
    assert!(state(&click, &[], None, None, 1.41).rings.is_empty(), "gone after 0.4 s");
}

#[test]
fn still_ring_keeps_its_size_and_opacity() {
    let still = ClickHighlight { animates: false, size: ClickSize::Large, ..shown() };
    let r = state(&[ClickEvent { t: 0.0, x: 1.0, y: 1.0 }], &[], Some(still), None, 0.35).rings[0];
    assert_eq!(r, ClickRing { x: 1.0, y: 1.0, radius: 28.0, opacity: 1.0 });
}

#[test]
fn badge_enters_holds_then_fades() {
    let keys = [key(2.0, "\u{2318}S", true)];
    let entering = state(&[], &keys, None, None, 2.05).badge.unwrap();
    assert_eq!(entering.text, "\u{2318}S");
    assert!(entering.scale < 1.0 && entering.scale >= 0.9);
    let held = state(&[], &keys, None, None, 3.5).badge.unwrap();
    assert_eq!((held.opacity, held.scale), (1.0, 1.0));
    assert!((state(&[], &keys, None, None, 3.7).badge.unwrap().opacity - 0.5).abs() < 0.001);
    assert_eq!(state(&[], &keys, None, None, 3.81).badge, None);
}

#[test]
fn typed_keys_join_one_badge_and_a_shortcut_starts_a_new_one() {
    let keys = [key(0.0, "h", false), key(0.2, "i", false), key(1.0, "\u{2318}A", true), key(1.2, "x", false)];
    let text = |keys: &[KeyEvent], k: Option<KeystrokeDisplay>, t: f64| state(&[], keys, None, k, t).badge.map(|b| b.text);
    assert_eq!(text(&keys, None, 0.1).as_deref(), Some("h"), "a key shows from its own moment");
    assert_eq!(text(&keys, None, 0.5).as_deref(), Some("hi"));
    assert_eq!(text(&keys, None, 1.1).as_deref(), Some("\u{2318}A"));
    assert_eq!(text(&keys, None, 1.3).as_deref(), Some("x"));
    let shortcuts = KeystrokeDisplay { keys: KeystrokeKeys::Shortcuts, ..keys_shown() };
    assert_eq!(text(&keys[..2], Some(shortcuts), 0.5), None, "Shortcuts only hides typing");
    assert_eq!(text(&keys, Some(shortcuts), 1.3).as_deref(), Some("\u{2318}A"));
}

#[test]
fn long_typing_keeps_the_newest_characters() {
    let keys: Vec<KeyEvent> = (0..30).map(|i| key(f64::from(i) * 0.1, &char::from(b'a' + (i % 26) as u8).to_string(), false)).collect();
    let text = state(&[], &keys, None, None, 3.0).badge.unwrap().text;
    assert_eq!(text.chars().count(), KeystrokeDisplay::MAX_CHARACTERS);
    assert!(text.ends_with("abcd"));
    // Counted in characters as a person reads them: a flag is one.
    let flags: Vec<KeyEvent> = (0..30).map(|i| key(f64::from(i) * 0.01, "\u{1F1F9}\u{1F1F7}", false)).collect();
    let text = state(&[], &flags, None, None, 0.5).badge.unwrap().text;
    assert_eq!(text.chars().count(), 2 * KeystrokeDisplay::MAX_CHARACTERS);
}

#[test]
fn hidden_marks_draw_nothing() {
    let s = InputOverlay::state(
        &[ClickEvent { t: 0.0, x: 0.0, y: 0.0 }],
        &[key(0.0, "a", false)],
        &ClickHighlight::default(),
        &KeystrokeDisplay::default(),
        0.1,
    );
    assert!(s.is_empty());
}

#[test]
fn defaults_match_swift() {
    let h = ClickHighlight::default();
    assert_eq!(
        (h.is_visible, h.color, h.style, h.size, h.animates),
        (false, ClickColor::Lemon, ClickStyle::Outline, ClickSize::Medium, true)
    );
    let k = KeystrokeDisplay::default();
    assert_eq!(
        (k.is_visible, k.keys, k.position, k.size, k.theme),
        (false, KeystrokeKeys::Shortcuts, GridPosition::BottomCenter, KeystrokeSize::Medium, KeystrokeTheme::Dark)
    );
    assert_eq!([KeystrokeSize::Small.font_size(), KeystrokeSize::Medium.font_size(), KeystrokeSize::Large.font_size()], [18.0, 24.0, 34.0]);
    assert_eq!([ClickSize::Small.radius(), ClickSize::Medium.radius(), ClickSize::Large.radius()], [14.0, 20.0, 28.0]);
}

/// The project's marks as the golden track's input states, sampled where Swift sampled them.
fn check_track(name: &str) -> usize {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/video");
    let project: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join(format!("projects/{name}.project.json"))).unwrap()).unwrap();
    let track: Value = serde_json::from_str(&std::fs::read_to_string(root.join(format!("tracks/{name}.json"))).unwrap()).unwrap();
    let f = |v: &Value| v.as_f64().unwrap();
    let clicks: Vec<ClickEvent> = project["events"]["clicks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| ClickEvent { t: f(&c["t"]), x: f(&c["x"]), y: f(&c["y"]) })
        .collect();
    let keys: Vec<KeyEvent> = project["events"]["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| key(f(&k["t"]), k["label"].as_str().unwrap(), k["isCommand"].as_bool().unwrap()))
        .collect();
    let edits = &project["edits"];
    let h = &edits["clicks"];
    let highlight = ClickHighlight {
        is_visible: h["isVisible"].as_bool().unwrap(),
        color: ClickColor::from_raw(h["color"].as_str().unwrap()).unwrap(),
        style: ClickStyle::from_raw(h["style"].as_str().unwrap()).unwrap(),
        size: ClickSize::from_raw(h["size"].as_str().unwrap()).unwrap(),
        animates: h["animates"].as_bool().unwrap(),
    };
    let k = &edits["keystrokes"];
    let keystrokes = KeystrokeDisplay {
        is_visible: k["isVisible"].as_bool().unwrap(),
        keys: KeystrokeKeys::from_raw(k["keys"].as_str().unwrap()).unwrap(),
        position: GridPosition::from_raw(k["position"].as_str().unwrap()).unwrap(),
        size: KeystrokeSize::from_raw(k["size"].as_str().unwrap()).unwrap(),
        theme: KeystrokeTheme::from_raw(k["theme"].as_str().unwrap()).unwrap(),
    };
    let mut marked = 0;
    for sample in track["samples"].as_array().unwrap() {
        let st = &sample["state"];
        let t = f(&st["sourceTime"]);
        let ours = InputOverlay::state(&clicks, &keys, &highlight, &keystrokes, t);
        let input = &st["input"];
        match input["badge"].as_object() {
            None => assert_eq!(ours.badge, None, "{name} at {t}: no badge"),
            Some(b) => {
                let o = ours.badge.clone().unwrap_or_else(|| panic!("{name} at {t}: badge missing"));
                assert_eq!(o.text, b["text"].as_str().unwrap(), "{name} at {t}");
                assert!((o.opacity - f(&b["opacity"])).abs() < 1e-9, "{name} at {t}: opacity {} vs {}", o.opacity, b["opacity"]);
                assert!((o.scale - f(&b["scale"])).abs() < 1e-9, "{name} at {t}: scale");
                marked += 1;
            }
        }
        let rings = input["rings"].as_array().unwrap();
        assert_eq!(ours.rings.len(), rings.len(), "{name} at {t}: ring count");
        for (o, r) in ours.rings.iter().zip(rings) {
            assert!((o.radius - f(&r["radius"])).abs() < 1e-9, "{name} at {t}: radius {} vs {}", o.radius, r["radius"]);
            assert!((o.opacity - f(&r["opacity"])).abs() < 1e-9, "{name} at {t}: ring opacity");
            marked += 1;
        }
    }
    marked
}

#[test]
fn rings_and_badges_match_the_golden_tracks() {
    let mut marked = 0;
    for name in ["overlays", "full-features", "cursor-smooth", "clips-trimmed", "zoom-follow"] {
        marked += check_track(name);
    }
    assert!(marked > 150, "the fixtures hold marks to compare ({marked})");
}
