//! Select behaves as the Swift `Select`: its keys, its menu's placement, how it opens and closes.

use cornermark_design::gallery::{self, Gallery};
use cornermark_design::{OpenedBy, SelectItem, SelectKey, SelectOutcome, SelectState, place_menu};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

fn items() -> Vec<SelectItem> {
    vec![
        SelectItem::new("Auto"),
        SelectItem::Separator,
        SelectItem::new("Square"),
        SelectItem::new("Standard").disabled(),
        SelectItem::new("Wide"),
        SelectItem::Separator,
        SelectItem::new("Tall"),
    ]
}

#[test]
fn closed_space_return_and_the_arrows_open_it_at_once_and_other_keys_pass() {
    for key in [SelectKey::Space, SelectKey::Return, SelectKey::Down, SelectKey::Up] {
        let mut s = SelectState::default();
        assert_eq!(s.key(&items(), 2, key.clone(), 0.0), SelectOutcome::Handled, "{key:?}");
        assert_eq!((s.is_open(), s.opened_by(), s.highlighted()), (true, Some(OpenedBy::Keys), Some(2)));
    }
    let mut s = SelectState::default();
    assert_eq!(s.key(&items(), 2, SelectKey::Escape, 0.0), SelectOutcome::Ignored);
    assert_eq!(s.key(&items(), 2, SelectKey::Text("w".into()), 0.0), SelectOutcome::Ignored);
    assert!(!s.is_open());
}

#[test]
fn the_highlight_starts_on_the_pick_and_moves_over_separators_and_disabled_items() {
    let mut s = SelectState::default();
    // The pick can't be highlighted (a separator): the first item that can is.
    s.open(&items(), 1, OpenedBy::Pointer);
    assert_eq!(s.highlighted(), Some(0));
    s.key(&items(), 1, SelectKey::Down, 0.0);
    assert_eq!(s.highlighted(), Some(2));
    s.key(&items(), 1, SelectKey::Down, 0.0);
    assert_eq!(s.highlighted(), Some(4), "skips the disabled item");
    s.key(&items(), 1, SelectKey::Down, 0.0);
    s.key(&items(), 1, SelectKey::Down, 0.0);
    assert_eq!(s.highlighted(), Some(6), "stops at the end");
    s.key(&items(), 1, SelectKey::Home, 0.0);
    assert_eq!(s.highlighted(), Some(0));
    s.key(&items(), 1, SelectKey::Up, 0.0);
    assert_eq!(s.highlighted(), Some(0), "stops at the start");
    s.key(&items(), 1, SelectKey::End, 0.0);
    assert_eq!(s.highlighted(), Some(6));
}

#[test]
fn letters_jump_to_the_item_they_start_and_are_forgotten_after_a_second() {
    let mut s = SelectState::default();
    s.open(&items(), 0, OpenedBy::Keys);
    s.key(&items(), 0, SelectKey::Text("T".into()), 10.0);
    assert_eq!(s.highlighted(), Some(6));
    // "s" within a second makes "ts", which starts nothing: the highlight stays.
    s.key(&items(), 0, SelectKey::Text("s".into()), 10.5);
    assert_eq!(s.highlighted(), Some(6));
    // After a second, "s" alone: Square ("Standard" can't be picked).
    s.key(&items(), 0, SelectKey::Text("s".into()), 12.0);
    assert_eq!(s.highlighted(), Some(2));
    // Punctuation is taken and does nothing.
    assert_eq!(s.key(&items(), 0, SelectKey::Text("-".into()), 12.1), SelectOutcome::Handled);
    assert_eq!(s.highlighted(), Some(2));
}

#[test]
fn return_or_space_picks_escape_and_tab_close_and_a_command_shortcut_closes_and_goes_on() {
    let mut s = SelectState::default();
    s.open(&items(), 0, OpenedBy::Keys);
    s.key(&items(), 0, SelectKey::Down, 0.0);
    assert_eq!(s.key(&items(), 0, SelectKey::Return, 0.0), SelectOutcome::Picked(2));
    assert!(!s.is_open());
    s.open(&items(), 0, OpenedBy::Keys);
    assert_eq!(s.key(&items(), 0, SelectKey::Space, 0.0), SelectOutcome::Picked(0));
    for key in [SelectKey::Escape, SelectKey::Tab] {
        s.open(&items(), 0, OpenedBy::Keys);
        assert_eq!(s.key(&items(), 0, key, 0.0), SelectOutcome::Handled);
        assert!(!s.is_open());
    }
    s.open(&items(), 0, OpenedBy::Keys);
    assert_eq!(s.key(&items(), 0, SelectKey::Command, 0.0), SelectOutcome::Ignored);
    assert!(!s.is_open());
    // A disabled item can't be picked.
    s.open(&items(), 0, OpenedBy::Keys);
    assert_eq!(s.pick(&items(), 3), SelectOutcome::Handled);
    assert!(s.is_open());
}

#[test]
fn the_menu_hangs_under_the_field_and_flips_above_where_there_is_no_room_below() {
    let screen = [0.0, 0.0, 1000.0, 800.0];
    // Room below: under the field, 4 points down, leading edges aligned.
    assert_eq!(place_menu([150.0, 200.0], [100.0, 100.0, 120.0, 28.0], screen, false), ([100.0, 132.0, 150.0, 200.0], false));
    // Right to left: right edges aligned.
    assert_eq!(place_menu([150.0, 200.0], [100.0, 100.0, 120.0, 28.0], screen, true), ([70.0, 132.0, 150.0, 200.0], false));
    // No room below, room above: above, 4 points up.
    assert_eq!(place_menu([150.0, 200.0], [100.0, 700.0, 120.0, 28.0], screen, false), ([100.0, 496.0, 150.0, 200.0], true));
    // Room on neither side: the side with more room, clamped inside the screen.
    assert_eq!(place_menu([150.0, 700.0], [100.0, 300.0, 120.0, 28.0], screen, false), ([100.0, 100.0, 150.0, 700.0], false));
    assert_eq!(place_menu([150.0, 700.0], [100.0, 500.0, 120.0, 28.0], screen, false), ([100.0, 0.0, 150.0, 700.0], true));
    // Never past the screen's side.
    assert_eq!(place_menu([150.0, 200.0], [900.0, 100.0, 80.0, 28.0], screen, false).0[0], 850.0);
}

fn nodes(node: &Value, out: &mut Vec<Value>) {
    out.push(node.clone());
    for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
        nodes(child, out);
    }
}

fn find(rt: &Runtime<Gallery>, role: &str, name: &str) -> Option<[f32; 4]> {
    let mut all = Vec::new();
    nodes(&rt.accessibility_json(), &mut all);
    all.iter()
        .rev()
        .filter(|n| !n["states"].as_array().is_some_and(|s| s.iter().any(|x| x == "disabled")))
        .find(|n| n["role"] == role && n["name"] == name)
        .map(|n| {
            let b: Vec<f32> = n["bounds"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            [b[0], b[1], b[2], b[3]]
        })
}

/// The open menu's scale and opacity as drawn now.
fn menu(rt: &Runtime<Gallery>) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.role == "menu" && !e.exiting).expect("an open menu");
    (e.scale, e.opacity)
}

fn key(rt: &mut Runtime<Gallery>, key: Key, t: &mut f64) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    *t += 1.0;
    rt.frame(*t);
}

fn runtime() -> (Runtime<Gallery>, f64) {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0);
    // The gallery starts with the menu open (from keys); Escape closes it.
    let mut t = 1.0;
    key(&mut rt, Key::Escape, &mut t);
    assert!(!rt.state.ratio_menu.is_open());
    (rt, t)
}

#[test]
fn a_press_opens_the_menu_growing_and_fading_while_keys_open_it_at_once() {
    let (mut rt, mut t) = runtime();
    let field = find(&rt, "combo-box", "Ratio").unwrap();
    let (x, y) = (field[0] + 20.0, field[1] + 14.0);
    rt.pointer_down(x, y);
    // `frame` takes the time since the last frame.
    rt.frame(1.0 / 60.0);
    rt.frame(0.03);
    assert_eq!(rt.state.ratio_menu.opened_by(), Some(OpenedBy::Pointer), "the press opens it, before release");
    let early = menu(&rt);
    rt.frame(0.6);
    let settled = menu(&rt);
    assert!(early.0 < 1.0 && early.0 >= 0.96 && early.1 < 1.0, "grows from 96% and fades in: {early:?}");
    assert_eq!(settled, (1.0, 1.0));
    rt.pointer_up(x, y);
    t += 1.0;
    rt.frame(t);
    assert!(rt.state.ratio_menu.is_open(), "a plain click leaves it open");
    // A press on the field closes it.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    t += 1.0;
    rt.frame(t);
    assert!(!rt.state.ratio_menu.is_open());

    // Keys: the menu is whole in the first frame.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    t += 1.0;
    rt.frame(t);
    key(&mut rt, Key::Escape, &mut t);
    rt.state.ratio_menu.close();
    rt.update(|_, tx| tx.focus("ratio", true));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ratio_menu.opened_by(), Some(OpenedBy::Keys));
    assert_eq!(menu(&rt), (1.0, 1.0), "no animation from keys");
}

#[test]
fn keys_move_through_the_open_menu_and_pick() {
    let (mut rt, mut t) = runtime();
    rt.update(|_, tx| tx.focus("ratio", true));
    t += 1.0;
    rt.frame(t);
    key(&mut rt, Key::Text(" ".into()), &mut t);
    assert!(rt.state.ratio_menu.is_open());
    // The pick (1:1, index 2) is highlighted; Down twice lands on 16:9.
    key(&mut rt, Key::Down, &mut t);
    key(&mut rt, Key::Down, &mut t);
    key(&mut rt, Key::Enter, &mut t);
    assert_eq!((rt.state.ratio, rt.state.ratio_menu.is_open()), (4, false));
    key(&mut rt, Key::Down, &mut t);
    key(&mut rt, Key::Text("a".into()), &mut t);
    key(&mut rt, Key::Text(" ".into()), &mut t);
    assert_eq!(rt.state.ratio, 0, "typing jumps to Auto");
}

#[test]
fn a_press_outside_closes_the_menu_and_still_reaches_what_it_hit() {
    let (mut rt, mut t) = runtime();
    let field = find(&rt, "combo-box", "Ratio").unwrap();
    rt.pointer_down(field[0] + 20.0, field[1] + 14.0);
    rt.pointer_up(field[0] + 20.0, field[1] + 14.0);
    t += 1.0;
    rt.frame(t);
    assert!(rt.state.ratio_menu.is_open());
    let shadow = find(&rt, "check-box", "Shadow").unwrap();
    let before = rt.state.shadow;
    rt.pointer_down(shadow[0] + 8.0, shadow[1] + 11.0);
    rt.pointer_up(shadow[0] + 8.0, shadow[1] + 11.0);
    t += 1.0;
    rt.frame(t);
    assert!(!rt.state.ratio_menu.is_open());
    assert_ne!(rt.state.shadow, before, "the press went on to the checkbox");
}

#[test]
fn a_press_dragged_onto_an_item_picks_it_on_release() {
    let (mut rt, mut t) = runtime();
    let field = find(&rt, "combo-box", "Ratio").unwrap();
    let (x, y) = (field[0] + 20.0, field[1] + 14.0);
    rt.pointer_down(x, y);
    t += 0.05;
    rt.frame(t);
    t += 1.0;
    rt.frame(t);
    let wide = find(&rt, "menu-item-radio", "16:9").unwrap();
    let (wx, wy) = (wide[0] + 10.0, wide[1] + wide[3] / 2.0);
    rt.pointer_move(x, (y + wy) / 2.0);
    rt.pointer_move(wx, wy);
    rt.pointer_up(wx, wy);
    t += 1.0;
    rt.frame(t);
    assert_eq!((rt.state.ratio, rt.state.ratio_menu.is_open()), (4, false));
}
