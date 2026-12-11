//! The menu panel drawn headless: its layout against Swift's metrics, its keys and presses, and
//! what a screen reader reads (the views, keys and accessibility parts of
//! `Sources/HarnessShell/ChecksMenuPanel.swift`). Nothing is shown on screen.

use cornermark::actions::{ActionId, KeyLabels, Shortcuts};
use cornermark::menu::model::{PanelInputs, PanelItem};
use cornermark::menu::view::{metrics, overlay_size};
use cornermark::menu::{MenuPanel, preview_app, scenes};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

fn release_mac() -> PanelInputs {
    PanelInputs { shortcuts: Shortcuts { dev: false, labels: KeyLabels::Mac, ..Shortcuts::default() }, ..PanelInputs::default() }
}

/// A headless panel open on `inputs`, sized to fit it.
fn panel(inputs: PanelInputs) -> Runtime<MenuPanel> {
    let mut probe = MenuPanel::default();
    probe.open(inputs.clone());
    let size = overlay_size(&probe.model);
    let mut rt = preview_app().headless_runtime(size, Env::new(false, 1.0));
    rt.state.open(inputs);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn find(rt: &Runtime<MenuPanel>, item: PanelItem) -> ElementInfo {
    let key = item.identifier();
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("no part keyed {key}"))
}

fn key(rt: &mut Runtime<MenuPanel>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<MenuPanel>, item: PanelItem) {
    let [x, y, w, h] = find(rt, item).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
}

const A: fn(ActionId) -> PanelItem = PanelItem::Action;
const GRID: [ActionId; 9] = [
    ActionId::AllInOne,
    ActionId::Area,
    ActionId::Window,
    ActionId::Fullscreen,
    ActionId::PreviousArea,
    ActionId::Scrolling,
    ActionId::Ocr,
    ActionId::Timer,
    ActionId::RecordScreen,
];

#[test]
fn the_grid_has_three_rows_of_equal_tiles_filling_the_inner_width() {
    let rt = panel(release_mac());
    let frames: Vec<[f32; 4]> = GRID.iter().map(|id| find(&rt, A(*id)).rect).collect();
    let origin = metrics::SHADOW_MARGIN + metrics::PADDING;
    assert!(frames.iter().all(|f| f[2] == 92.0 && f[3] == 64.0), "tiles are 92 x 64: {frames:?}");
    for r in 0..3 {
        let line = &frames[r * 3..r * 3 + 3];
        assert!(line.iter().all(|f| f[1] == line[0][1]), "a grid row shares one top");
        assert_eq!(line[0][0], origin);
        assert_eq!(line[1][0] - (line[0][0] + line[0][2]), metrics::TILE_GAP);
        assert_eq!(line[2][0] + line[2][2], metrics::SHADOW_MARGIN + metrics::WIDTH - metrics::PADDING);
    }
    assert_eq!(frames[3][1] - (frames[0][1] + 64.0), metrics::TILE_GAP);
    assert_eq!(frames[0][1], origin);
}

#[test]
fn rows_span_the_inner_width_and_every_title_fits() {
    let rt = panel(scenes::full_inputs());
    for id in [ActionId::RestoreOverlay, ActionId::HideOverlays, ActionId::WhatsNew, ActionId::Settings, ActionId::Quit] {
        let r = find(&rt, A(id)).rect;
        assert_eq!((r[0], r[2], r[3]), (metrics::SHADOW_MARGIN + metrics::PADDING, metrics::INNER_WIDTH, metrics::ROW_HEIGHT), "{id:?}");
    }
    let cut: Vec<_> = rt.elements().into_iter().filter(|e| e.text_cut).map(|e| e.text.unwrap_or_default()).collect();
    assert!(cut.is_empty(), "truncated: {cut:?}");
    let panel = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("menu.panel")).unwrap();
    let thumbs: Vec<_> = (10..13).map(|i| find(&rt, PanelItem::Recent(cornermark_core::document::Uuid(i))).rect).collect();
    assert!(thumbs.iter().all(|t| t[2] == 92.0 && t[3] == 58.0), "{thumbs:?}");
    for e in rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("menu.") && k != "menu.panel")) {
        let [x, y, w, h] = e.rect;
        let [px, py, pw, ph] = panel.rect;
        assert!(x >= px + metrics::PADDING && x + w <= px + pw - metrics::PADDING + 0.01, "{:?} leaves the padding", e.key);
        assert!(y >= py + metrics::PADDING && y + h <= py + ph - metrics::PADDING + 0.01, "{:?} leaves the padding", e.key);
    }
}

#[test]
fn arrows_move_the_focus_and_return_or_space_press_it() {
    let mut rt = panel(release_mac());
    key(&mut rt, Key::Text("a".into()));
    key(&mut rt, Key::Enter);
    assert!(rt.state.chosen.is_empty(), "Return with nothing focused does nothing");
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.focus.current(), Some(A(ActionId::AllInOne)));
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.focus.current(), Some(A(ActionId::Area)));
    assert!(rt.state.is_open());
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.chosen, [A(ActionId::Area)]);
    assert!(!rt.state.is_open(), "choosing closes the panel");

    let mut rt = panel(release_mac());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.chosen, [A(ActionId::AllInOne)]);

    let mut rt = panel(release_mac());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Escape);
    assert!(!rt.state.is_open() && rt.state.chosen.is_empty(), "Escape closes without running anything");
}

#[test]
fn clicking_a_part_chooses_it_and_a_disabled_row_does_nothing() {
    let mut rt = panel(release_mac());
    click(&mut rt, A(ActionId::RestoreOverlay));
    assert!(rt.state.chosen.is_empty() && rt.state.is_open(), "Restore is disabled while nothing was closed");
    click(&mut rt, A(ActionId::Timer));
    assert_eq!(rt.state.chosen, [A(ActionId::Timer)]);
    assert!(!rt.state.is_open());

    let mut rt = panel(release_mac());
    click(&mut rt, A(ActionId::Quit));
    assert_eq!(rt.state.chosen, [A(ActionId::Quit)]);
    let mut rt = panel(release_mac());
    click(&mut rt, A(ActionId::Settings));
    assert_eq!(rt.state.chosen, [A(ActionId::Settings)]);
}

#[test]
fn every_part_is_a_labelled_button_for_screen_readers() {
    let rt = panel(scenes::full_inputs());
    let area = find(&rt, A(ActionId::Area));
    assert_eq!(area.role, "button");
    assert!(area.label.as_deref().is_some_and(|l| l.starts_with("Capture Area, Control ")), "{:?}", area.label);
    assert_eq!(find(&rt, A(ActionId::CheckForUpdates)).label.as_deref(), Some("Update to Cornermark 0.3.0"));
    assert_eq!(find(&rt, A(ActionId::History)).label.as_deref(), Some("All captures"));
    assert_eq!(find(&rt, A(ActionId::Settings)).label.as_deref(), Some("Settings"));
    assert_eq!(find(&rt, A(ActionId::HideOverlays)).label.as_deref(), Some("Show Overlays"));
    let lock = find(&rt, PanelItem::TogglePinLock(cornermark_core::document::Uuid(2)));
    assert!(lock.label.as_deref().is_some_and(|l| l.starts_with("Unlock Pin 2")), "{:?}", lock.label);
    let thumb = find(&rt, PanelItem::Recent(cornermark_core::document::Uuid(12)));
    assert!(thumb.label.as_deref().is_some_and(|l| l.starts_with("Area capture,")), "{:?}", thumb.label);
    assert!(!find(&rt, A(ActionId::RestoreOverlay)).disabled, "Restore is enabled once something was closed");
}

#[test]
fn an_update_arriving_while_open_adds_its_row_and_keeps_the_focus() {
    let mut rt = panel(release_mac());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Right);
    let mut inputs = rt.state.inputs.clone();
    inputs.update = cornermark::menu::model::UpdateState::Available { version: "0.3.0".into() };
    rt.state.refresh(inputs);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.focus.current(), Some(A(ActionId::Area)));
    assert!(rt.state.model.focus_rows()[0] == [A(ActionId::CheckForUpdates)]);
}

#[test]
fn with_windows_labels_shortcuts_read_ctrl_alt_and_win_and_no_mac_symbols() {
    use cornermark::actions::{HotKey, modifiers};
    let mut shortcuts = Shortcuts { dev: true, labels: KeyLabels::Windows, ..Shortcuts::default() };
    // Area: the dev default (Control Option Shift 2); Window: one with the Windows key.
    shortcuts.custom.insert(ActionId::Window, HotKey::new(19, modifiers::CONTROL | modifiers::COMMAND));
    let rt = panel(PanelInputs { shortcuts, ..PanelInputs::default() });
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Ctrl+Alt+Shift+2"), "no Ctrl+Alt+Shift+2 in {texts:?}");
    assert!(texts.iter().any(|t| t == "Ctrl+Win+2"), "no Ctrl+Win+2 in {texts:?}");
    assert!(!texts.iter().any(|t| t.contains(['\u{2303}', '\u{2325}', '\u{21E7}', '\u{2318}'])), "a Mac symbol in {texts:?}");
    let area = find(&rt, A(ActionId::Area)).label.unwrap_or_default();
    assert!(area.ends_with("Control Alt Shift 2"), "spoken: {area}");
}
