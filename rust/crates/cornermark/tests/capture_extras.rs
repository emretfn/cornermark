//! The selection extras without windows (C3): the all-in-one overlay's toolbar (exact size,
//! aspect lock), Capture Previous Area, the timer, and Escape. Swift `CaptureSession`,
//! `CaptureController.run/resolve` and `SelectionToolbar`, checked against the F1 SelectionMachine
//! traces and hand-worked examples.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark::capture::overlay::Pane;
use cornermark::capture::session::{self, Outcome, Session};
use cornermark::capture::toolbar;
use cornermark_capture::{Bitmap, DisplaySnapshot, FakeScreenSource, area, synthetic};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::*;
use serde_json::Value;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

// MARK: The F1 traces, replayed through the overlay's panes

/// The traces of the extras this ticket adds: the all-in-one overlay (toolbar, nudges, the
/// remembered area), the aspect lock, and the timer.
const EXTRAS: &[&str] = &[
    "adjustable-arrow-nudges",
    "adjustable-click-outside-redraws",
    "adjustable-confirm",
    "adjustable-mode-switches",
    "adjustable-move-and-clamp",
    "adjustable-remembered",
    "adjustable-remembered-off-screen",
    "adjustable-resize-handles",
    "adjustable-toolbar-aspect-and-size",
    "immediate-aspect-16-9",
    "immediate-escape",
    "timed-fullscreen",
    "timed-fullscreen-gap",
    "timer-intent",
];

#[test]
fn the_extras_traces_replay_through_the_overlay_panes() {
    for name in EXTRAS {
        let path = fixtures().join(format!("{name}.json"));
        let trace: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let config = config(&trace["config"]);
        let steps = trace["steps"].as_array().unwrap();
        let Input::Begin { cursor } = input(&steps[0]["input"]) else { panic!("{name}: a trace begins with begin") };
        let displays: Vec<DisplaySnapshot> = config.displays.iter().map(|d| synthetic::pattern(d.id, d.frame, d.scale)).collect();
        let shared = Arc::new(Mutex::new(Some(Session::new(displays, config.clone(), cursor))));
        let mut panes: Vec<Pane> = config.displays.iter().map(|d| Pane::new(d.clone(), shared.clone(), None)).collect();
        check(name, 0, &steps[0], &shared);
        for (i, step) in steps.iter().enumerate().skip(1) {
            // The pane under the step's point takes it, as the overlay windows would.
            let input = input(&step["input"]);
            let at = point_of(&input);
            let pane = at.and_then(|at| panes.iter().position(|p| p.display.frame.contains(at))).unwrap_or(0);
            panes[pane].send(input);
            check(name, i, step, &shared);
        }
    }
}

fn check(name: &str, i: usize, step: &Value, shared: &Arc<Mutex<Option<Session>>>) {
    let guard = shared.lock().unwrap();
    let m = guard.as_ref().unwrap().machine();
    let want = &step["state"];
    let at = format!("{name} step {i}");
    assert_eq!(state_name(&m.state), want["case"].as_str().unwrap(), "{at}: state");
    match (&m.state, want["case"].as_str().unwrap()) {
        (OverlayState::Countdown { remaining, then }, "countdown") => {
            assert_eq!(i64::from(*remaining), want["remaining"].as_i64().unwrap(), "{at}: remaining");
            let then_case = want["then"]["case"].as_str().unwrap();
            assert_eq!(matches!(then, Target::Fullscreen(_)), then_case == "fullscreen", "{at}: then");
        }
        (OverlayState::Finished(finish), "finished") => assert_eq!(finish_name(finish), want["value"]["case"].as_str().unwrap(), "{at}"),
        _ => {}
    }
    match (m.live_rect(), step["liveRect"].is_null()) {
        (None, true) => {}
        (Some(r), false) => {
            let w = read_rect(&step["liveRect"]);
            for (a, b) in [(r.min_x(), w.min_x()), (r.min_y(), w.min_y()), (r.width(), w.width()), (r.height(), w.height())] {
                assert!((a - b).abs() < 1e-9, "{at}: live rect {r:?} != {w:?}");
            }
        }
        (got, _) => panic!("{at}: live rect {got:?} vs {}", step["liveRect"]),
    }
}

fn state_name(s: &OverlayState) -> &'static str {
    match s {
        OverlayState::Idle => "idle",
        OverlayState::Armed => "armed",
        OverlayState::Dragging(_) => "dragging",
        OverlayState::Adjusting(..) => "adjusting",
        OverlayState::WindowHover(_) => "windowHover",
        OverlayState::WindowPicked(_) => "windowPicked",
        OverlayState::Countdown { .. } => "countdown",
        OverlayState::ScrollingCapture(..) => "scrollingCapture",
        OverlayState::Finished(_) => "finished",
    }
}

fn finish_name(f: &Finish) -> &'static str {
    match f {
        Finish::Capture(..) => "capture",
        Finish::Record(..) => "record",
        Finish::Scrolled => "scrolled",
        Finish::Cancelled => "cancelled",
    }
}

fn point_of(i: &Input) -> Option<Point> {
    match i {
        Input::Move(p) | Input::Down(p, _) | Input::Drag(p, _) | Input::Up(p, _) => Some(*p),
        _ => None,
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/selection")
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn read_point(v: &Value) -> Point {
    Point::new(f(&v["x"]), f(&v["y"]))
}

fn read_rect(v: &Value) -> Rect {
    Rect::new(f(&v["x"]), f(&v["y"]), f(&v["width"]), f(&v["height"]))
}

fn name(v: &Value) -> &str {
    v["case"].as_str().unwrap_or_else(|| panic!("not an enum: {v}"))
}

fn read_aspect(v: &Value) -> AspectLock {
    match name(v) {
        "free" => AspectLock::Free,
        _ => AspectLock::Ratio(v["value0"].as_i64().unwrap() as i32, v["value1"].as_i64().unwrap() as i32),
    }
}

fn config(v: &Value) -> MachineConfig {
    let flow = match name(&v["flow"]) {
        "immediate" => Flow::Immediate,
        "adjustable" => Flow::Adjustable,
        "window" => Flow::Window,
        _ => Flow::TimedFullscreen { seconds: v["flow"]["seconds"].as_i64().unwrap() as i32 },
    };
    let intent = match name(&v["intent"]) {
        "area" => Intent::Area,
        "scrolling" => Intent::Scrolling,
        "timer" => Intent::Timer,
        _ => Intent::Record,
    };
    let window = |w: &Value| WindowSnapshot {
        id: w["id"].as_u64().unwrap() as u32,
        title: w["title"].as_str().unwrap().into(),
        app_name: w["appName"].as_str().unwrap().into(),
        frame: read_rect(&w["frame"]),
    };
    MachineConfig {
        flow,
        intent,
        aspect: read_aspect(&v["aspect"]),
        timer_seconds: v["timerSeconds"].as_i64().unwrap() as i32,
        displays: v["displays"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| DisplayGeometry { id: d["id"].as_u64().unwrap() as u32, frame: read_rect(&d["frame"]), scale: f(&d["scale"]) })
            .collect(),
        windows: v["windows"].as_array().unwrap().iter().map(window).collect(),
        remembered: (!v["remembered"].is_null()).then(|| read_rect(&v["remembered"])),
    }
}

fn modifiers(v: &Value) -> Modifiers {
    Modifiers::from_bits(v["rawValue"].as_u64().unwrap() as u8)
}

fn key(v: &Value) -> Key {
    match name(v) {
        "escape" => Key::Escape,
        "confirm" => Key::Confirm,
        "space" => Key::Space,
        _ => Key::Arrow(match name(&v["value"]) {
            "left" => Arrow::Left,
            "right" => Arrow::Right,
            "up" => Arrow::Up,
            _ => Arrow::Down,
        }),
    }
}

fn mode(v: &Value) -> ToolbarMode {
    match name(v) {
        "area" => ToolbarMode::Area,
        "window" => ToolbarMode::Window,
        "fullscreen" => ToolbarMode::Fullscreen,
        "scrolling" => ToolbarMode::Scrolling,
        "timer" => ToolbarMode::Timer,
        _ => ToolbarMode::Record,
    }
}

fn input(v: &Value) -> Input {
    match name(v) {
        "begin" => Input::Begin { cursor: read_point(&v["cursor"]) },
        "move" => Input::Move(read_point(&v["value"])),
        "down" => Input::Down(read_point(&v["value0"]), modifiers(&v["value1"])),
        "drag" => Input::Drag(read_point(&v["value0"]), modifiers(&v["value1"])),
        "up" => Input::Up(read_point(&v["value0"]), modifiers(&v["value1"])),
        "keyDown" => Input::KeyDown(key(&v["value0"]), modifiers(&v["value1"])),
        "keyUp" => Input::KeyUp(key(&v["value"])),
        "modifiers" => Input::Modifiers(modifiers(&v["value"])),
        "tick" => Input::Tick,
        "toolbar" => Input::Toolbar({
            let a = &v["value"];
            match name(a) {
                "mode" => ToolbarAction::Mode(mode(&a["value"])),
                "aspect" => ToolbarAction::Aspect(read_aspect(&a["value"])),
                "size" => ToolbarAction::Size { width: a["width"].as_f64(), height: a["height"].as_f64() },
                "capture" => ToolbarAction::Capture,
                "done" => ToolbarAction::Done,
                other => panic!("toolbar {other}"),
            }
        }),
        other => panic!("input {other}"),
    }
}

// MARK: The toolbar's size fields

#[test]
fn a_size_typed_into_the_toolbar_resizes_the_selection_like_the_trace() {
    // adjustable-toolbar-aspect-and-size, on its displays: 200 × 120 at (100, 80), then W = 640
    // with 1:1 locked.
    let displays = vec![
        synthetic::pattern(1, Rect::new(0.0, 0.0, 600.0, 400.0), 1.0),
        synthetic::pattern(2, Rect::new(600.0, 0.0, 400.0, 300.0), 2.0),
    ];
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
    let shared = Arc::new(Mutex::new(Some(Session::new(displays.clone(), MachineConfig::new(Flow::Adjustable, geometry), p(10.0, 10.0)))));
    let mut pane = Pane::new(displays[0].geometry.clone(), shared.clone(), None);
    pane.send(Input::Down(p(100.0, 80.0), Modifiers::NONE));
    pane.send(Input::Drag(p(200.0, 150.0), Modifiers::NONE));
    pane.send(Input::Up(p(300.0, 200.0), Modifiers::NONE));
    assert_eq!((pane.width_edit.text.as_str(), pane.height_edit.text.as_str()), ("200", "120"), "the fields show the selection");
    pane.send(Input::Toolbar(ToolbarAction::Aspect(AspectLock::Ratio(1, 1))));
    pane.width_edit = rune::TextEdit::new("640");
    pane.commit_field(toolbar::Field::Width);
    let live = shared.lock().unwrap().as_ref().unwrap().machine().live_rect().unwrap();
    assert_eq!(live, Rect::new(100.0, 0.0, 400.0, 400.0), "clamped to the display, square");
    assert_eq!(pane.width_edit.text, "400", "the field shows what the machine made of it");

    // Something that is not a number changes nothing and the field shows the size again.
    pane.height_edit = rune::TextEdit::new("abc");
    pane.commit_field(toolbar::Field::Height);
    assert_eq!(shared.lock().unwrap().as_ref().unwrap().machine().live_rect().unwrap(), live);
    assert_eq!(pane.height_edit.text, "400");
}

#[test]
fn size_fields_read_digits_of_any_script() {
    assert_eq!(toolbar::parse("640"), Some(640.0));
    assert_eq!(toolbar::parse(" 12 "), Some(12.0));
    assert_eq!(toolbar::parse("56.7"), Some(56.7));
    assert_eq!(toolbar::parse("٦٤٠"), Some(640.0), "Arabic-Indic");
    assert_eq!(toolbar::parse("۱۲"), Some(12.0), "Persian");
    assert_eq!(toolbar::parse("१२"), Some(12.0), "Devanagari");
    assert_eq!(toolbar::parse(""), None);
    assert_eq!(toolbar::parse("12px"), None);
}

#[test]
fn the_toolbar_floats_under_the_selection_or_where_there_is_room() {
    let displays = synthetic::golden_displays();
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
    let d1 = geometry[0].frame;
    let pill = (400.0, 44.0);
    let mut m = SelectionMachine::new(MachineConfig::new(Flow::Adjustable, geometry.clone()));
    m.send(Input::Begin { cursor: p(100.0, 100.0) });
    // Nothing selected: centred, 90 pt above the bottom of the pointer's display.
    let (d, r) = toolbar::place(&m, pill).unwrap();
    assert_eq!(d.id, geometry[0].id);
    assert_eq!(r, Rect::new((d1.mid_x() - 200.0).round().max(d1.min_x() + 8.0), d1.min_y() + 90.0, 400.0, 44.0));

    // Under a selection with room below it; kept 8 pt inside the display.
    m.send(Input::Down(p(100.0, 300.0), Modifiers::NONE));
    m.send(Input::Drag(p(300.0, 200.0), Modifiers::NONE));
    m.send(Input::Up(p(300.0, 200.0), Modifiers::NONE));
    let (_, r) = toolbar::place(&m, pill).unwrap();
    assert_eq!(r, Rect::new(d1.min_x() + 8.0, 200.0 - 12.0 - 44.0, 400.0, 44.0));

    // No room below: above it.
    let mut m = SelectionMachine::new(MachineConfig::new(Flow::Adjustable, geometry.clone()));
    m.send(Input::Begin { cursor: p(100.0, 100.0) });
    m.send(Input::Down(p(100.0, d1.min_y() + 60.0), Modifiers::NONE));
    m.send(Input::Drag(p(300.0, d1.min_y() + 10.0), Modifiers::NONE));
    m.send(Input::Up(p(300.0, d1.min_y() + 10.0), Modifiers::NONE));
    let (_, r) = toolbar::place(&m, pill).unwrap();
    assert_eq!(r.min_y(), d1.min_y() + 60.0 + 12.0);

    // An area capture has no toolbar.
    let mut m = SelectionMachine::new(MachineConfig::new(Flow::Immediate, geometry));
    m.send(Input::Begin { cursor: p(100.0, 100.0) });
    assert_eq!(toolbar::place(&m, pill), None);
}

// MARK: The timer

fn live_frames(snapshots: &[DisplaySnapshot]) -> FakeScreenSource {
    // Every fresh capture shows a display filled with one colour: the screen changed.
    let sizes: Vec<(u32, u32, u32)> = snapshots.iter().map(|d| (d.geometry.id, d.image.width(), d.image.height())).collect();
    FakeScreenSource::new(snapshots.to_vec()).with_live_frames(Box::new(move |id, _| {
        sizes.iter().find(|s| s.0 == id).map(|&(_, w, h)| Bitmap::filled(w, h, [10, 200, 30, 255]))
    }))
}

#[test]
fn a_timed_capture_counts_down_and_pictures_the_display_under_the_pointer_afresh() {
    let displays = synthetic::golden_displays();
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
    let second = geometry[1].clone();
    let cursor = p(second.frame.mid_x(), second.frame.mid_y());
    let mut session = Session::new(displays.clone(), MachineConfig::new(Flow::TimedFullscreen { seconds: 3 }, geometry), cursor);
    assert_eq!(session.countdown(), Some(3));
    assert!(session.send(Input::Tick).is_none());
    assert_eq!(session.countdown(), Some(2));
    assert!(session.send(Input::Tick).is_none());
    let finish = session.send(Input::Tick).expect("the capture fires at zero");
    assert_eq!(finish, Finish::Capture(Target::Fullscreen(second.clone()), CaptureKind::Timed));
    let source = live_frames(&displays);
    let Outcome::Captured(shot) = session.resolve_with(&finish, &source) else { panic!("not captured") };
    assert_eq!(shot.kind, CaptureKind::Timed);
    assert_eq!(shot.point_scale, second.scale);
    let (w, h) = ((second.frame.width() * second.scale) as u32, (second.frame.height() * second.scale) as u32);
    assert_eq!(shot.image, Bitmap::filled(w, h, [10, 200, 30, 255]), "what the display shows now, not the frozen picture");
    assert_eq!(source.calls(), vec![format!("display {}", second.id)]);
}

#[test]
fn escape_during_the_countdown_cancels_it() {
    let displays = synthetic::golden_displays();
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
    let mut session = Session::new(displays, MachineConfig::new(Flow::TimedFullscreen { seconds: 5 }, geometry), p(10.0, 10.0));
    session.send(Input::Tick);
    let finish = session.send(Input::KeyDown(Key::Escape, Modifiers::NONE)).unwrap();
    assert_eq!(finish, Finish::Cancelled);
    assert_eq!(session.resolve_with(&finish, &FakeScreenSource::default()), Outcome::Cancelled);
}

#[test]
fn the_toolbars_timer_counts_down_then_captures_the_selected_area_afresh() {
    let displays = synthetic::golden_displays();
    let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
    let config = MachineConfig { timer_seconds: 2, ..MachineConfig::new(Flow::Adjustable, geometry) };
    let mut session = Session::new(displays.clone(), config, p(10.0, 10.0));
    session.send(Input::Down(p(100.0, 300.0), Modifiers::NONE));
    session.send(Input::Drag(p(300.0, 200.0), Modifiers::NONE));
    session.send(Input::Up(p(300.0, 200.0), Modifiers::NONE));
    assert!(session.send(Input::Toolbar(ToolbarAction::Mode(ToolbarMode::Timer))).is_none());
    assert_eq!(session.countdown(), Some(2));
    session.send(Input::Tick);
    let finish = session.send(Input::Tick).unwrap();
    let source = live_frames(&displays);
    let Outcome::Captured(shot) = session.resolve_with(&finish, &source) else { panic!("not captured") };
    let rect = Rect::new(100.0, 200.0, 200.0, 100.0);
    let fresh: Vec<DisplaySnapshot> =
        displays.iter().map(|d| cornermark_capture::ScreenSource::display(&source, d.geometry.id).unwrap()).collect();
    assert_eq!(shot.image, area::composite(&rect, &fresh).unwrap().image);
    assert_ne!(shot.image, area::composite(&rect, &displays).unwrap().image, "not the frozen pixels");
    assert_eq!(session.last_selection(), Some(rect), "Capture Previous Area takes this area next");
}

// MARK: Capture Previous Area

#[test]
fn the_previous_area_is_cut_again_from_the_screen_as_it_is_now() {
    let displays = synthetic::golden_displays();
    let rect = Rect::new(100.0, 200.0, 200.0, 150.0);
    let shot = session::previous_area(&rect, &displays).unwrap();
    assert_eq!(shot.kind, CaptureKind::Area);
    assert_eq!(shot.image, area::composite(&rect, &displays).unwrap().image);

    // Only the part still on a display is taken; nothing on any display means pick anew.
    let screen = displays.iter().fold(Rect::NULL, |a, d| a.union(&d.geometry.frame));
    let hanging = Rect::new(screen.max_x() - 50.0, screen.min_y() + 10.0, 200.0, 40.0);
    assert_eq!(session::recapturable(&hanging, &displays), Some(Rect::new(screen.max_x() - 50.0, screen.min_y() + 10.0, 50.0, 40.0)));
    let gone = Rect::new(screen.max_x() + 10.0, 0.0, 100.0, 100.0);
    assert_eq!(session::recapturable(&gone, &displays), None);
    assert!(session::previous_area(&gone, &displays).is_none());
}

#[test]
fn the_hud_sits_a_fifth_of_the_way_up_the_pointers_visible_display() {
    // A 1440 × 900 display with a 70 pt Dock: 70 + 18% of 805 = 214.9 above the bottom edge.
    let margin = cornermark::hud::bottom_margin([0.0, 0.0, 1440.0, 900.0], [0.0, 70.0, 1440.0, 805.0]);
    assert!((margin - 214.9).abs() < 1e-3, "{margin}");
    // A display left of the main one, with no Dock.
    assert!((cornermark::hud::bottom_margin([-1920.0, 0.0, 1920.0, 1080.0], [-1920.0, 0.0, 1920.0, 1055.0]) - 189.9).abs() < 1e-3);
}

// MARK: The toolbar, pressed and typed into headless

fn toolbar_runtime() -> rune::Runtime<Pane> {
    let mut rt = cornermark::capture::overlay::preview_app().headless_runtime((600.0, 400.0), rune::Env::new(true, 1.0));
    let scene = cornermark::capture::overlay::SCENES.iter().find(|s| s.0 == "capture-all-in-one").unwrap().1;
    scene(&mut rt.state);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn centre(rt: &rune::Runtime<Pane>, key: &str) -> (f32, f32) {
    let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no part keyed {key}"));
    let [x, y, w, h] = e.rect;
    (x + w / 2.0, y + h / 2.0)
}

fn click(rt: &mut rune::Runtime<Pane>, key: &str) {
    let (x, y) = centre(rt, key);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn live(rt: &rune::Runtime<Pane>) -> Option<Rect> {
    rt.state.session.lock().unwrap().as_ref().unwrap().machine().live_rect()
}

#[test]
fn typing_a_width_and_pressing_return_resizes_the_selection_and_capture_takes_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut rt = toolbar_runtime();
    assert_eq!(live(&rt), Some(Rect::new(150.0, 170.0, 300.0, 160.0)));
    click(&mut rt, "capture.toolbar.width");
    for key in [rune::Key::End, rune::Key::Backspace, rune::Key::Backspace, rune::Key::Backspace] {
        rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
    }
    for c in "120".chars() {
        rt.key(rune::KeyEvent { key: rune::Key::Text(c.to_string()), mods: rune::Mods::default() });
    }
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    // Return in the field sets the size; it does not capture.
    assert_eq!(live(&rt), Some(Rect::new(150.0, 170.0, 120.0, 160.0)));
    assert_eq!(rt.state.width_edit.text, "120");

    click(&mut rt, "capture.toolbar.mode.timer");
    let guard = rt.state.session.lock().unwrap();
    let OverlayState::Countdown { remaining, then: Target::Area(sel) } = &guard.as_ref().unwrap().machine().state else {
        panic!("Timer starts the countdown over the selection")
    };
    assert_eq!((*remaining, sel.rect), (3, Rect::new(150.0, 170.0, 120.0, 160.0)));
}

#[test]
fn the_capture_button_ends_the_overlay_with_the_selected_area() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut rt = toolbar_runtime();
    click(&mut rt, "capture.toolbar.capture");
    let guard = rt.state.session.lock().unwrap();
    assert!(matches!(
        &guard.as_ref().unwrap().machine().state,
        OverlayState::Finished(Finish::Capture(Target::Area(sel), CaptureKind::Area)) if sel.rect == Rect::new(150.0, 170.0, 300.0, 160.0)
    ));
}

#[test]
fn return_in_the_permission_window_opens_system_settings() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut rt = cornermark::permission::app().headless_runtime((520.0, 400.0), rune::Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.pressed, vec!["open"], "Return presses the default button, as Swift's keyEquivalent \\r does");
}

// MARK: Snapshots (`tests/snapshots/<name>.macos.png`; a platform without goldens says SKIPPED)

mod common;

fn snapshot<S: 'static>(name: &str, app: impl FnOnce() -> rune::App<S>, args: &[&str]) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let mut all = vec!["--snap", out.to_str().unwrap(), "--scale", "2"];
    all.extend_from_slice(args);
    app().args(all.into_iter().map(String::from)).try_run().unwrap();
    let platform_name = format!("{name}.{}", std::env::consts::OS);
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{platform_name}.png"));
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_none() && !golden.exists() {
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden.display());
    } else {
        common::assert_matches_golden(&out, &platform_name);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_all_in_one_toolbar_floats_under_the_selection() {
    snapshot("capture-all-in-one", cornermark::capture::overlay::preview_app, &["--scene", "capture-all-in-one", "--size", "600x400"]);
}

#[test]
fn the_countdown_shows_large_digits_and_how_to_cancel() {
    snapshot("capture-countdown", cornermark::capture::countdown::preview_app, &["--size", "224x224"]);
}
