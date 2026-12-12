//! What the menu panel lists, how the keyboard walks it and where it opens: the scenarios of the
//! Swift harness (`Sources/HarnessShell/ChecksMenuPanel.swift`, model, focus and placement parts),
//! with its expected values.

use cornermark::actions::{self, ActionId, HotKey, KeyLabels, Shortcuts, modifiers};
use cornermark::menu::focus::{Direction, MenuFocus};
use cornermark::menu::model::{
    MenuPanelModel, PanelInputs, PanelItem, PinSummary, RecentCapture, RecordingPhase, Row, Section, Tile, UpdateState,
};
use cornermark::menu::placement::{self, Edge};
use cornermark_core::document::Uuid;

/// The release build's shortcuts written the Mac way, as the Swift harness (which has no bundle,
/// so it is the production variant) sees them.
fn mac() -> Shortcuts {
    Shortcuts { dev: false, labels: KeyLabels::Mac, ..Shortcuts::default() }
}

fn inputs() -> PanelInputs {
    PanelInputs { shortcuts: mac(), ..PanelInputs::default() }
}

fn make(i: &PanelInputs) -> MenuPanelModel {
    MenuPanelModel::make(i, &|t| format!("on {t}"))
}

fn records(n: usize) -> Vec<RecentCapture> {
    (0..n)
        .map(|i| RecentCapture { id: Uuid(i as u128 + 1), created_at: i as f64 * 60.0, kind_title: "Area".into(), is_recording: false })
        .collect()
}

fn tiles(m: &MenuPanelModel) -> Vec<Tile> {
    m.sections.iter().flat_map(|s| if let Section::Captures(t) = s { t.clone() } else { vec![] }).collect()
}

fn footer(m: &MenuPanelModel) -> Vec<Row> {
    m.sections.iter().flat_map(|s| if let Section::Footer(r) = s { r.clone() } else { vec![] }).collect()
}

fn rows(m: &MenuPanelModel) -> Vec<Row> {
    m.sections.iter().flat_map(|s| if let Section::Rows(r) = s { r.clone() } else { vec![] }).collect()
}

fn row(m: &MenuPanelModel, id: ActionId) -> Option<Row> {
    rows(m).into_iter().chain(footer(m)).find(|r| r.item == PanelItem::Action(id))
}

fn all_items(m: &MenuPanelModel) -> Vec<PanelItem> {
    m.sections
        .iter()
        .flat_map(|s| match s {
            Section::Update(b) => b.button.into_iter().collect::<Vec<_>>(),
            Section::Captures(t) => t.iter().map(|t| t.item).collect(),
            Section::Recent { all, items, .. } => std::iter::once(*all).chain(items.iter().map(|r| r.item)).collect(),
            Section::Rows(r) | Section::Footer(r) => r.iter().map(|r| r.item).collect(),
            Section::Pins { pins, bulk, .. } => {
                pins.iter().flat_map(|p| [p.lock(), p.close()]).chain(bulk.iter().map(|r| r.item)).collect()
            }
        })
        .collect()
}

fn tile(m: &MenuPanelModel, id: ActionId) -> Tile {
    tiles(m).into_iter().find(|t| t.item == PanelItem::Action(id)).unwrap()
}

#[test]
fn the_grid_lists_the_captures_and_record_by_their_short_names_with_shortcuts() {
    let m = make(&inputs());
    let t = tiles(&m);
    assert_eq!(
        t.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["All-in-One", "Area", "Window", "Screen", "Previous", "Scroll", "Text", "Timer", "Record"]
    );
    assert_eq!(
        t.iter().map(|t| t.symbol).collect::<Vec<_>>(),
        actions::specs().iter().filter(|s| s.menu_group == Some(0)).map(|s| s.symbol).collect::<Vec<_>>()
    );
    assert_eq!(tile(&m, ActionId::Area).shortcut.as_deref(), Some("\u{2303}\u{21E7}2"));
    assert_eq!(tile(&m, ActionId::Area).accessibility_label, "Capture Area, Control Shift 2");
    assert_eq!(t.iter().filter(|t| t.shortcut.is_some()).count(), 9);
}

#[test]
fn custom_and_disabled_shortcuts_replace_the_default() {
    let mut i = inputs();
    i.shortcuts.custom.insert(ActionId::Area, HotKey::new(40, modifiers::CONTROL | modifiers::OPTION));
    i.shortcuts.disabled.insert(ActionId::Window);
    let m = make(&i);
    assert_eq!(tile(&m, ActionId::Area).shortcut.as_deref(), Some("\u{2303}\u{2325}K"));
    assert_eq!(tile(&m, ActionId::Area).accessibility_label, "Capture Area, Control Option K");
    assert_eq!(tile(&m, ActionId::Window).shortcut, None);
    assert_eq!(tile(&m, ActionId::Window).accessibility_label, "Capture Window");
}

#[test]
fn the_dev_build_adds_option_and_windows_writes_words() {
    let dev = Shortcuts { dev: true, labels: KeyLabels::Mac, ..Shortcuts::default() };
    assert_eq!(dev.hot_key(ActionId::Area).unwrap().display_string(KeyLabels::Mac), "\u{2303}\u{2325}\u{21E7}2");
    let release = mac().hot_key(ActionId::Area).unwrap();
    assert_eq!(release.display_string(KeyLabels::Windows), "Ctrl+Shift+2");
    assert_eq!(release.spoken_string(KeyLabels::Windows), "Control Shift 2");
    assert_eq!(dev.hot_key(ActionId::Area).unwrap().display_string(KeyLabels::Windows), "Ctrl+Alt+Shift+2");
}

#[test]
fn every_action_with_a_menu_group_is_reachable_and_no_other() {
    for update in [UpdateState::Idle, UpdateState::Checking { manual: true }, UpdateState::Available { version: "0.3.0".into() }] {
        for n in [0, 2] {
            let m = make(&PanelInputs { update: update.clone(), recent: records(n), ..inputs() });
            let items = all_items(&m);
            for spec in actions::specs() {
                let reachable = items.contains(&PanelItem::Action(spec.id));
                assert_eq!(reachable, spec.menu_group.is_some(), "{:?} with {update:?}, {n} recents", spec.id);
            }
        }
    }
}

#[test]
fn recents_are_the_three_newest_and_replace_the_history_row() {
    let none = make(&inputs());
    assert!(!none.sections.iter().any(|s| matches!(s, Section::Recent { .. })));
    assert!(row(&none, ActionId::History).is_some());
    let two = make(&PanelInputs { recent: records(2), ..inputs() });
    assert!(row(&two, ActionId::History).is_none());
    let many = make(&PanelInputs { recent: records(5), ..inputs() });
    let Some(Section::Recent { header, all, items }) = many.sections.iter().find(|s| matches!(s, Section::Recent { .. })) else { panic!() };
    assert_eq!(header, "Recent");
    assert_eq!(*all, PanelItem::Action(ActionId::History));
    assert_eq!(items.iter().map(|r| r.capture.created_at).collect::<Vec<_>>(), [240.0, 180.0, 120.0]);
    assert_eq!(items[0].accessibility_label, "Area capture, on 240");
}

#[test]
fn recording_turns_record_into_stop_and_adds_the_control_rows() {
    let base = make(&inputs());
    let rec = make(&PanelInputs { recording: RecordingPhase::Recording, ..inputs() });
    let stop = tiles(&rec).pop().unwrap();
    assert_eq!((stop.item, stop.title.as_str(), stop.symbol), (PanelItem::Action(ActionId::RecordScreen), "Stop", "stop.circle"));
    assert_eq!(stop.shortcut.as_deref(), Some("\u{2303}\u{21E7}9"));
    assert_eq!(stop.accessibility_label, "Stop Recording, Control Shift 9");
    assert_eq!(tiles(&rec)[..8], tiles(&base)[..8]);
    let controls = |m: &MenuPanelModel| {
        rows(m)
            .into_iter()
            .filter(|r| {
                [ActionId::PauseRecording, ActionId::ResumeRecording, ActionId::RestartRecording].map(PanelItem::Action).contains(&r.item)
            })
            .map(|r| r.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(controls(&rec), ["Pause Recording", "Discard and Restart"]);
    assert_eq!(
        controls(&make(&PanelInputs { recording: RecordingPhase::Paused, ..inputs() })),
        ["Resume Recording", "Discard and Restart"]
    );
    assert!(controls(&base).is_empty());
    assert!(controls(&make(&PanelInputs { recording: RecordingPhase::CountingDown(2), ..inputs() })).is_empty());
    assert!(!tile(&make(&PanelInputs { recording: RecordingPhase::Stopping, ..inputs() }), ActionId::RecordScreen).is_enabled);
}

#[test]
fn overlay_rows_and_footer_follow_their_state() {
    let base = make(&inputs());
    assert!(!row(&base, ActionId::RestoreOverlay).unwrap().is_enabled);
    assert!(row(&make(&PanelInputs { can_restore_overlay: true, ..inputs() }), ActionId::RestoreOverlay).unwrap().is_enabled);
    let hide = row(&base, ActionId::HideOverlays).unwrap();
    assert_eq!((hide.title.as_str(), hide.symbol), ("Hide Overlays", "eye.slash"));
    let show = row(&make(&PanelInputs { overlays_hidden: true, ..inputs() }), ActionId::HideOverlays).unwrap();
    assert_eq!((show.title.as_str(), show.symbol), ("Show Overlays", "eye"));
    assert_eq!(
        footer(&base).iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["Capture History\u{2026}", "What's New\u{2026}", "Check for Updates\u{2026}", "Settings\u{2026}", "Quit Cornermark"]
    );
    assert_eq!(
        footer(&make(&PanelInputs { recent: records(2), ..inputs() })).iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["What's New\u{2026}", "Check for Updates\u{2026}", "Settings\u{2026}", "Quit Cornermark"]
    );
    assert!(matches!(base.sections.last(), Some(Section::Footer(_))));
}

#[test]
fn the_update_row_follows_the_updater() {
    let check = |m: &MenuPanelModel| row(m, ActionId::CheckForUpdates);
    let banner = |m: &MenuPanelModel| m.sections.iter().find_map(|s| if let Section::Update(b) = s { Some(b.clone()) } else { None });
    let idle = make(&inputs());
    assert!(banner(&idle).is_none() && check(&idle).unwrap().is_enabled);
    let checking = make(&PanelInputs { update: UpdateState::Checking { manual: true }, ..inputs() });
    let c = check(&checking).unwrap();
    assert!(banner(&checking).is_none() && c.title == "Checking for Updates\u{2026}" && !c.is_enabled);
    let available = make(&PanelInputs { update: UpdateState::Available { version: "0.3.0".into() }, ..inputs() });
    let b = banner(&available).unwrap();
    assert_eq!((b.title.as_str(), b.detail.as_str()), ("Cornermark 0.3.0", "Ready to install"));
    assert_eq!(b.button, Some(PanelItem::Action(ActionId::CheckForUpdates)));
    assert_eq!(b.button_label, "Update to Cornermark 0.3.0");
    assert!(check(&available).is_none());
    assert!(matches!(available.sections.first(), Some(Section::Update(_))));
    let installing = make(&PanelInputs { update: UpdateState::Installing { version: "0.3.0".into() }, ..inputs() });
    let b = banner(&installing).unwrap();
    assert!(b.detail == "Installing\u{2026}" && b.button.is_none() && check(&installing).is_none());
    assert!(!installing.focus_rows().concat().contains(&PanelItem::Action(ActionId::CheckForUpdates)));
    assert_eq!(installing.focus_rows()[0], tiles(&installing)[..3].iter().map(|t| t.item).collect::<Vec<_>>());
}

fn pins() -> [PinSummary; 2] {
    [
        PinSummary { id: Uuid(11), title: "Pin 1 \u{2013} 800 \u{00D7} 600".into(), is_locked: false },
        PinSummary { id: Uuid(12), title: "Pin 2 \u{2013} 400 \u{00D7} 300".into(), is_locked: true },
    ]
}

#[test]
fn pins_have_a_section_with_bulk_rows_from_two() {
    let pin_section = |m: &MenuPanelModel| {
        m.sections.iter().find_map(|s| {
            if let Section::Pins { header, pins, bulk } = s { Some((header.clone(), pins.clone(), bulk.clone())) } else { None }
        })
    };
    assert!(pin_section(&make(&inputs())).is_none());
    let [p1, p2] = pins();
    let (header, one, bulk) = pin_section(&make(&PanelInputs { pins: vec![p1.clone()], ..inputs() })).unwrap();
    assert!(header == "Pinned screenshots" && one.len() == 1 && bulk.is_empty());
    let m = make(&PanelInputs { pins: vec![p1.clone(), p2.clone()], ..inputs() });
    let (_, two, bulk) = pin_section(&m).unwrap();
    assert_eq!(two.iter().map(|p| p.is_locked).collect::<Vec<_>>(), [false, true]);
    assert_eq!(bulk.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Unlock all", "Close all"]);
    let items = m.focus_rows().concat();
    let at = items.iter().position(|i| *i == PanelItem::TogglePinLock(p1.id)).unwrap();
    assert_eq!(items[at + 1..at + 3], [PanelItem::ClosePin(p1.id), PanelItem::TogglePinLock(p2.id)]);
    assert!(items.contains(&PanelItem::UnlockAllPins) && items.contains(&PanelItem::CloseAllPins));
}

#[test]
fn the_keyboard_walks_the_grid_the_recents_and_the_rows() {
    let m = make(&PanelInputs { recent: records(3), ..inputs() });
    let rows = m.focus_rows();
    assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [3, 3, 3, 1, 3, 1, 1, 1, 1, 1]);
    let a = PanelItem::Action;
    let recent: Vec<_> = rows[4].clone();
    let all = a(ActionId::History);

    let mut f = MenuFocus::new(rows.clone());
    assert_eq!(f.current(), None);
    f.move_by(Direction::Down);
    assert_eq!(f.current(), Some(a(ActionId::AllInOne)));
    for d in [Direction::Up, Direction::Left, Direction::Right] {
        let mut g = MenuFocus::new(rows.clone());
        g.move_by(d);
        assert_eq!(g.current(), Some(a(ActionId::AllInOne)));
    }
    fn step_on(f: &mut MenuFocus, d: Direction, expect: PanelItem) {
        f.move_by(d);
        assert_eq!(f.current(), Some(expect), "after {d:?}");
    }
    macro_rules! step {
        ($d:expr, $e:expr) => {
            step_on(&mut f, $d, $e)
        };
    }
    use Direction::*;
    step!(Right, a(ActionId::Area));
    step!(Right, a(ActionId::Window));
    step!(Right, a(ActionId::Window));
    step!(Down, a(ActionId::Scrolling));
    step!(Right, a(ActionId::Scrolling));
    step!(Left, a(ActionId::PreviousArea));
    step!(Left, a(ActionId::Fullscreen));
    step!(Left, a(ActionId::Fullscreen));
    step!(Up, a(ActionId::AllInOne));
    step!(Down, a(ActionId::Fullscreen));
    step!(Down, a(ActionId::Ocr));
    step!(Down, all);
    step!(Left, all);
    step!(Right, all);
    step!(Down, recent[0]);
    step!(Right, recent[1]);
    step!(Right, recent[2]);
    step!(Right, recent[2]);
    step!(Left, recent[1]);
    step!(Up, all);
    step!(Down, recent[0]);
    step!(Right, recent[1]);
    step!(Right, recent[2]);
    step!(Down, a(ActionId::HideOverlays));
    for _ in 0..3 {
        f.move_by(Down);
    }
    step!(Down, a(ActionId::Quit));
    step!(Down, a(ActionId::AllInOne));
    step!(Up, a(ActionId::Quit));
    for _ in 0..rows.len() {
        f.move_by(Down);
    }
    assert_eq!(f.current(), Some(a(ActionId::Quit)));

    let mut h = MenuFocus::with_current(rows.clone(), recent[1]);
    h.rebase(rows[4..].to_vec());
    assert_eq!(h.current(), Some(recent[1]));
    h.rebase(rows[5..].to_vec());
    assert_eq!(h.current(), None);
    let mut empty = MenuFocus::new(vec![]);
    empty.move_by(Down);
    assert_eq!(empty.current(), None);
}

/// Swift's frames, turned to y-down: a 1280 x 800 display with a 25 pt menu bar.
const VISIBLE: [f32; 4] = [0.0, 25.0, 1280.0, 775.0];
const BUTTON: [f32; 4] = [1100.0, 0.0, 28.0, 25.0];

#[test]
fn the_panel_opens_under_the_status_item_and_stays_on_its_display() {
    let size = (300.0, 420.0);
    let f = placement::menu_bar_frame(size, BUTTON, VISIBLE);
    assert_eq!(f, [828.0, 29.0, 300.0, 420.0], "right edge level with the button, 4 pt under it");
    let f = placement::menu_bar_frame(size, [1270.0, 0.0, 28.0, 25.0], VISIBLE);
    assert_eq!(f[0] + f[2], 1280.0 - placement::MARGIN);
    let f = placement::menu_bar_frame(size, [4.0, 0.0, 28.0, 25.0], VISIBLE);
    assert_eq!(f[0], placement::MARGIN);
    let f = placement::menu_bar_frame((300.0, 900.0), BUTTON, VISIBLE);
    assert_eq!(f[1] + f[3], 800.0, "a panel taller than the display keeps its bottom on it");
    let second = [1280.0, 25.0, 1920.0, 1055.0];
    let f = placement::menu_bar_frame(size, [2000.0, 0.0, 28.0, 25.0], second);
    assert_eq!(f[0] + f[2], 2028.0);
}

#[test]
fn on_windows_the_panel_opens_beside_the_tray_icon_on_any_taskbar_edge() {
    let d = [0.0, 0.0, 1920.0, 1080.0];
    let size = (300.0, 400.0);
    let bottom = placement::tray_frame(size, d, [0.0, 0.0, 1920.0, 1032.0], Some([1500.0, 1040.0, 32.0, 32.0]));
    assert_eq!(placement::bar_edge(d, [0.0, 0.0, 1920.0, 1032.0], Some([1500.0, 1040.0, 32.0, 32.0])), Edge::Bottom);
    assert_eq!(bottom, [1366.0, 1032.0 - 400.0 - 8.0, 300.0, 400.0]);
    let top = placement::tray_frame(size, d, [0.0, 48.0, 1920.0, 1032.0], Some([1500.0, 8.0, 32.0, 32.0]));
    assert_eq!(top[1], 48.0 + 8.0);
    let left = placement::tray_frame(size, d, [48.0, 0.0, 1872.0, 1080.0], Some([8.0, 900.0, 32.0, 32.0]));
    assert_eq!((left[0], left[1]), (56.0, 1080.0 - 400.0 - 8.0));
    let right = placement::tray_frame(size, d, [0.0, 0.0, 1872.0, 1080.0], Some([1880.0, 500.0, 32.0, 32.0]));
    assert_eq!(right[0], 1872.0 - 300.0 - 8.0);
    let corner = placement::tray_frame(size, d, [0.0, 0.0, 1920.0, 1032.0], None);
    assert_eq!(corner, [1920.0 - 308.0, 1032.0 - 408.0, 300.0, 400.0]);
}
