//! The Swift capture harness's state machine checks, ported: `Sources/HarnessCapture/MachineTests.swift` and the
//! machine-only sections of `RecordOverlayTests.swift` ("state machine", "aspect lock, Option, edge snapping", "the
//! all-in-one Record mode"). Two displays side by side: d1 600×400 at 1x, d2 400×300 at 2x; two windows, B in front of A.

use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_core::selection::*;

fn d1() -> DisplayGeometry {
    DisplayGeometry { id: 1, frame: Rect::new(0.0, 0.0, 600.0, 400.0), scale: 1.0 }
}
fn d2() -> DisplayGeometry {
    DisplayGeometry { id: 2, frame: Rect::new(600.0, 0.0, 400.0, 300.0), scale: 2.0 }
}
fn win_a() -> WindowSnapshot {
    WindowSnapshot { id: 11, title: "Notes".into(), app_name: "Notes".into(), frame: Rect::new(40.0, 60.0, 260.0, 200.0) }
}
fn win_b() -> WindowSnapshot {
    WindowSnapshot { id: 12, title: "Terminal".into(), app_name: "Terminal".into(), frame: Rect::new(200.0, 120.0, 300.0, 200.0) }
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}
fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}
const NO: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const OPTION: Modifiers = Modifiers::OPTION;
const COMMAND: Modifiers = Modifiers::COMMAND;

fn config(flow: Flow, intent: Intent, remembered: Option<Rect>) -> MachineConfig {
    MachineConfig { intent, windows: vec![win_b(), win_a()], remembered, ..MachineConfig::new(flow, vec![d1(), d2()]) }
}

fn machine_at(flow: Flow, intent: Intent, cursor: Point) -> SelectionMachine {
    let mut m = SelectionMachine::new(config(flow, intent, None));
    m.send(Input::Begin { cursor });
    m
}

fn machine(flow: Flow) -> SelectionMachine {
    machine_at(flow, Intent::Area, p(10.0, 10.0))
}

fn record_machine(remembered: Option<Rect>, cursor: Point) -> SelectionMachine {
    let mut m = SelectionMachine::new(config(Flow::Adjustable, Intent::Record, remembered));
    m.send(Input::Begin { cursor });
    m
}

fn down(m: &mut SelectionMachine, x: f64, y: f64, mods: Modifiers) {
    m.send(Input::Down(p(x, y), mods));
}
fn drag(m: &mut SelectionMachine, x: f64, y: f64, mods: Modifiers) {
    m.send(Input::Drag(p(x, y), mods));
}
fn up(m: &mut SelectionMachine, x: f64, y: f64, mods: Modifiers) {
    m.send(Input::Up(p(x, y), mods));
}
fn toolbar(m: &mut SelectionMachine, a: ToolbarAction) {
    m.send(Input::Toolbar(a));
}
fn key(m: &mut SelectionMachine, k: Key, mods: Modifiers) {
    m.send(Input::KeyDown(k, mods));
}

fn finished_capture(m: &SelectionMachine) -> Option<(Target, CaptureKind)> {
    match &m.state {
        OverlayState::Finished(Finish::Capture(t, k)) => Some((t.clone(), *k)),
        _ => None,
    }
}
fn area_rect(m: &SelectionMachine) -> Option<Rect> {
    match &m.state {
        OverlayState::Finished(Finish::Capture(Target::Area(s), _)) => Some(s.rect),
        _ => None,
    }
}
fn adjusting_rect(m: &SelectionMachine) -> Option<Rect> {
    match &m.state {
        OverlayState::Adjusting(s, _) => Some(s.rect),
        _ => None,
    }
}
fn recorded(m: &SelectionMachine) -> Option<(Target, RecordingStyle)> {
    match &m.state {
        OverlayState::Finished(Finish::Record(t, s)) => Some((t.clone(), *s)),
        _ => None,
    }
}

/// The all-in-one selection (100, 100, 200, 100) the adjusting checks start from.
fn adjustable() -> SelectionMachine {
    let mut a = machine(Flow::Adjustable);
    down(&mut a, 100.0, 100.0, NO);
    drag(&mut a, 300.0, 200.0, NO);
    up(&mut a, 300.0, 200.0, NO);
    a
}

#[test]
fn an_area_drag_shows_its_live_rect_and_commits_on_mouse_up() {
    let mut m = machine(Flow::Immediate);
    assert_eq!(m.state, OverlayState::Armed, "begin arms the overlay");
    down(&mut m, 100.0, 80.0, NO);
    drag(&mut m, 200.0, 150.0, NO);
    assert_eq!(m.live_rect(), Some(r(100.0, 80.0, 100.0, 70.0)), "dragging exposes the live rect");
    up(&mut m, 300.0, 200.0, NO);
    assert_eq!(area_rect(&m), Some(r(100.0, 80.0, 200.0, 120.0)), "area mouse-up commits the dragged rect");
}

#[test]
fn shift_squares_the_drag_and_space_moves_it() {
    let mut m = machine(Flow::Immediate);
    down(&mut m, 100.0, 100.0, NO);
    drag(&mut m, 300.0, 160.0, SHIFT);
    assert_eq!(m.live_rect(), Some(r(100.0, 100.0, 200.0, 200.0)), "shift constrains the drag to 1:1");
    m.send(Input::Modifiers(NO));
    assert_eq!(m.live_rect(), Some(r(100.0, 100.0, 200.0, 60.0)), "releasing shift frees the drag again");

    let mut m = machine(Flow::Immediate);
    down(&mut m, 100.0, 100.0, NO);
    drag(&mut m, 200.0, 180.0, NO);
    key(&mut m, Key::Space, NO);
    drag(&mut m, 250.0, 230.0, NO);
    assert_eq!(m.live_rect(), Some(r(150.0, 150.0, 100.0, 80.0)), "space-drag moves the rect without resizing");
    m.send(Input::KeyUp(Key::Space));
    drag(&mut m, 300.0, 250.0, NO);
    assert_eq!(m.live_rect(), Some(r(150.0, 150.0, 150.0, 100.0)), "releasing space resumes sizing from the moved anchor");
}

#[test]
fn a_drag_runs_across_displays_and_clamps_to_their_union() {
    let mut m = machine(Flow::Immediate);
    down(&mut m, 550.0, 350.0, NO);
    drag(&mut m, 700.0, 100.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 100.0, 150.0, 250.0)), "a drag leaving the start display continues onto the next one");
    drag(&mut m, 900.0, 900.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 350.0, 350.0, 50.0)), "the drag clamps to the union of the display frames on the top edge");
    drag(&mut m, 2000.0, -50.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 0.0, 450.0, 350.0)), "the drag clamps to the union on the other corner");
    up(&mut m, 2000.0, -50.0, NO);
    assert_eq!(area_rect(&m), Some(r(550.0, 0.0, 450.0, 350.0)), "mouse-up commits a rect spanning both displays");

    let mut m = machine(Flow::Immediate);
    down(&mut m, 550.0, 100.0, NO);
    drag(&mut m, 700.5, 150.5, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 100.0, 150.5, 50.5)), "a spanning drag snaps its far end to the 2x display's half points");
    let mut m = machine(Flow::Immediate);
    down(&mut m, 700.5, 150.5, NO);
    drag(&mut m, 550.0, 100.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 100.0, 150.5, 50.5)), "a right-to-left spanning drag gives the same rect");
    assert_eq!(m.cursor_display(), Some(&d1()));
    assert_eq!(
        machine_at(Flow::Immediate, Intent::Area, p(600.0, 10.0)).cursor_display(),
        Some(&d2()),
        "the cursor belongs to exactly one display, even on the shared edge"
    );
}

#[test]
fn a_scrolling_drag_stays_on_the_display_it_began_on() {
    let mut m = machine_at(Flow::Immediate, Intent::Scrolling, p(10.0, 10.0));
    down(&mut m, 550.0, 350.0, NO);
    drag(&mut m, 700.0, 100.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 100.0, 50.0, 250.0)), "scrolling drag onto another display clamps to the display it began on");
    drag(&mut m, 900.0, 900.0, NO);
    assert_eq!(m.live_rect(), Some(r(550.0, 350.0, 50.0, 50.0)), "scrolling drag clamps on both axes");
    let mut m = machine_at(Flow::Immediate, Intent::Scrolling, p(10.0, 10.0));
    down(&mut m, 700.0, 200.0, NO);
    drag(&mut m, 100.0, 20.0, NO);
    assert_eq!(m.live_rect(), Some(r(600.0, 20.0, 100.0, 180.0)), "scrolling drag begun on the 2x display stays on it");
}

#[test]
fn small_drags_snap_to_half_points_and_a_click_does_not_commit() {
    let mut m = machine(Flow::Immediate);
    down(&mut m, 700.0, 50.0, NO);
    drag(&mut m, 700.5, 50.5, NO);
    drag(&mut m, 800.5, 150.5, NO);
    assert_eq!(m.live_rect(), Some(r(700.0, 50.0, 100.5, 100.5)), "selection on a 2x display snaps to half points");

    let mut m = machine(Flow::Immediate);
    down(&mut m, 100.0, 100.0, NO);
    up(&mut m, 101.0, 101.0, NO);
    assert_eq!(m.state, OverlayState::Armed, "a click without a drag does not commit");
}

#[test]
fn escape_cancels_in_every_state() {
    let mut armed = machine(Flow::Immediate);
    key(&mut armed, Key::Escape, NO);
    assert_eq!(armed.state, OverlayState::Finished(Finish::Cancelled), "escape cancels while armed");
    let mut dragging = machine(Flow::Immediate);
    down(&mut dragging, 5.0, 5.0, NO);
    drag(&mut dragging, 50.0, 50.0, NO);
    key(&mut dragging, Key::Escape, NO);
    assert_eq!(dragging.state, OverlayState::Finished(Finish::Cancelled), "escape cancels while dragging");

    let mut aio = adjustable();
    assert_eq!(adjusting_rect(&aio), Some(r(100.0, 100.0, 200.0, 100.0)), "all-in-one stays adjustable after mouse-up");
    key(&mut aio, Key::Escape, NO);
    assert_eq!(aio.state, OverlayState::Finished(Finish::Cancelled), "escape cancels while adjusting");
}

#[test]
fn handles_resize_and_flip_and_the_inside_moves() {
    let mut aio = adjustable();
    assert_eq!(aio.hit_zone(p(300.0, 100.0)), HitZone::Handle(Handle::BottomRight), "bottom-right corner hits its handle");
    assert_eq!(aio.hit_zone(p(200.0, 200.0)), HitZone::Handle(Handle::Top), "top edge hits its handle");
    assert_eq!(aio.hit_zone(p(200.0, 150.0)), HitZone::Inside, "centre is inside");
    assert_eq!(aio.hit_zone(p(50.0, 50.0)), HitZone::Outside, "far point is outside");
    down(&mut aio, 300.0, 100.0, NO);
    drag(&mut aio, 350.0, 60.0, NO);
    up(&mut aio, 350.0, 60.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(100.0, 60.0, 250.0, 140.0)), "bottom-right handle resizes");
    down(&mut aio, 100.0, 130.0, NO);
    drag(&mut aio, 70.0, 130.0, NO);
    up(&mut aio, 70.0, 130.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(70.0, 60.0, 280.0, 140.0)), "left edge handle resizes one axis");
    down(&mut aio, 70.0, 130.0, NO);
    drag(&mut aio, 400.0, 130.0, NO);
    up(&mut aio, 400.0, 130.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(350.0, 60.0, 50.0, 140.0)), "dragging an edge past the opposite edge flips");

    let mut aio = adjustable();
    down(&mut aio, 200.0, 150.0, NO);
    drag(&mut aio, 230.0, 170.0, NO);
    up(&mut aio, 230.0, 170.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(130.0, 120.0, 200.0, 100.0)), "dragging inside moves the selection");
    down(&mut aio, 200.0, 150.0, NO);
    drag(&mut aio, 5000.0, 5000.0, NO);
    up(&mut aio, 5000.0, 5000.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(800.0, 300.0, 200.0, 100.0)), "moving is clamped to the union of the displays");
}

#[test]
fn handles_resize_across_the_display_boundary() {
    let mut aio = adjustable();
    down(&mut aio, 300.0, 150.0, NO);
    drag(&mut aio, 750.0, 150.0, NO);
    up(&mut aio, 750.0, 150.0, NO);
    assert_eq!(adjusting_rect(&aio), Some(r(100.0, 100.0, 650.0, 100.0)), "an edge handle resizes across the display boundary");
    down(&mut aio, 750.0, 100.0, NO);
    drag(&mut aio, 900.5, 20.5, NO);
    up(&mut aio, 900.5, 20.5, NO);
    assert_eq!(
        adjusting_rect(&aio),
        Some(r(100.0, 20.5, 800.5, 179.5)),
        "a corner handle resizes across the boundary and snaps to half points"
    );
    down(&mut aio, 900.5, 100.0, NO);
    drag(&mut aio, 5000.0, 100.0, NO);
    up(&mut aio, 5000.0, 100.0, NO);
    assert_eq!(adjusting_rect(&aio).map(|r| r.max_x()), Some(1000.0), "dragging a handle past the last display clamps to its far edge");
}

#[test]
fn arrow_keys_nudge_across_displays_and_stop_at_the_edges() {
    let mut aio = adjustable();
    for _ in 0..25 {
        key(&mut aio, Key::Arrow(Arrow::Right), SHIFT);
    }
    assert_eq!(adjusting_rect(&aio), Some(r(350.0, 100.0, 200.0, 100.0)), "shift+arrow nudges walk the selection toward the next display");
    for _ in 0..12 {
        key(&mut aio, Key::Arrow(Arrow::Right), SHIFT);
    }
    assert_eq!(adjusting_rect(&aio), Some(r(470.0, 100.0, 200.0, 100.0)), "a nudge carries the selection across the boundary");
    for _ in 0..80 {
        key(&mut aio, Key::Arrow(Arrow::Right), SHIFT);
    }
    assert_eq!(adjusting_rect(&aio).map(|r| r.max_x()), Some(1000.0), "nudging stops at the union's far edge");

    let mut aio = adjustable();
    key(&mut aio, Key::Arrow(Arrow::Right), NO);
    assert_eq!(adjusting_rect(&aio), Some(r(101.0, 100.0, 200.0, 100.0)), "arrow nudges 1pt");
    key(&mut aio, Key::Arrow(Arrow::Up), SHIFT);
    assert_eq!(adjusting_rect(&aio), Some(r(101.0, 110.0, 200.0, 100.0)), "shift+arrow nudges 10pt");
    key(&mut aio, Key::Arrow(Arrow::Left), SHIFT);
    key(&mut aio, Key::Arrow(Arrow::Down), NO);
    assert_eq!(adjusting_rect(&aio), Some(r(91.0, 109.0, 200.0, 100.0)), "left and down nudge the other way");
    for _ in 0..20 {
        key(&mut aio, Key::Arrow(Arrow::Left), SHIFT);
    }
    assert_eq!(adjusting_rect(&aio).map(|r| r.min_x()), Some(0.0), "nudging stops at the display edge");
}

#[test]
fn a_typed_size_reaches_across_displays_up_to_their_union() {
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Size { width: Some(700.0), height: Some(150.0) });
    assert_eq!(adjusting_rect(&aio), Some(r(100.0, 50.0, 700.0, 150.0)), "a typed size can reach across displays");
    toolbar(&mut aio, ToolbarAction::Size { width: Some(5000.0), height: None });
    assert_eq!(adjusting_rect(&aio).map(|r| r.width()), Some(1000.0), "a typed size is limited to the union of the displays");
}

#[test]
fn the_display_holding_most_of_a_spanning_selection_carries_the_chrome() {
    let spanning = || {
        let mut m = machine(Flow::Adjustable);
        down(&mut m, 500.0, 100.0, NO);
        drag(&mut m, 800.0, 250.0, NO);
        up(&mut m, 800.0, 250.0, NO);
        m
    };
    let mut span = spanning();
    let rect = adjusting_rect(&span).unwrap();
    assert_eq!(rect, r(500.0, 100.0, 300.0, 150.0), "an all-in-one selection can start on one display and end on another");
    assert_eq!(span.chrome_display(&rect), Some(d2()), "the display holding most of the selection carries the badge and toolbar");
    toolbar(&mut span, ToolbarAction::Mode(ToolbarMode::Scrolling));
    match &span.state {
        OverlayState::ScrollingCapture(area, _) => {
            assert_eq!((area.rect, &area.display), (r(600.0, 100.0, 200.0, 150.0), &d2()), "scrolling is clipped to the dominant display")
        }
        other => panic!("scrolling started from a spanning selection: {other:?}"),
    }
    let mut span = spanning();
    toolbar(&mut span, ToolbarAction::Mode(ToolbarMode::Fullscreen));
    assert_eq!(finished_capture(&span).map(|c| c.0), Some(Target::Fullscreen(d2())), "toolbar Fullscreen captures the dominant display");

    let picked = |a: Point, b: Point| {
        let mut t = machine(Flow::Adjustable);
        t.send(Input::Down(a, NO));
        t.send(Input::Drag(b, NO));
        t.send(Input::Up(b, NO));
        adjusting_rect(&t).and_then(|r| t.chrome_display(&r))
    };
    assert_eq!(
        picked(p(800.0, 250.0), p(500.0, 200.0)),
        Some(d2()),
        "an unequal split picks the larger share even with the cursor elsewhere"
    );
    assert_eq!(picked(p(700.0, 250.0), p(500.0, 200.0)), Some(d1()), "an exact tie goes to the display under the cursor (first)");
    assert_eq!(picked(p(500.0, 200.0), p(700.0, 250.0)), Some(d2()), "an exact tie goes to the display under the cursor (second)");
}

#[test]
fn an_aspect_lock_reshapes_with_the_top_left_pinned_and_drives_typed_sizes() {
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Aspect(AspectLock::Ratio(16, 9)));
    let rect = adjusting_rect(&aio).unwrap();
    assert!(
        (rect.width() / rect.height() - 16.0 / 9.0).abs() < 0.01 && rect.min_x() == 100.0 && rect.max_y() == 200.0,
        "16:9 pins the top-left: {rect:?}"
    );
    toolbar(&mut aio, ToolbarAction::Size { width: Some(320.0), height: None });
    assert_eq!(adjusting_rect(&aio).map(|r| r.size), Some(Size::new(320.0, 180.0)), "typed width drives height under the lock");
    toolbar(&mut aio, ToolbarAction::Size { width: None, height: Some(90.0) });
    assert_eq!(adjusting_rect(&aio).map(|r| r.size), Some(Size::new(160.0, 90.0)), "typed height drives width under the lock");
    let rect = adjusting_rect(&aio).unwrap();
    down(&mut aio, rect.max_x(), rect.min_y(), NO);
    drag(&mut aio, 340.0, 10.0, NO);
    up(&mut aio, 340.0, 10.0, NO);
    let rect = adjusting_rect(&aio).unwrap();
    assert!(
        (rect.width() / rect.height() - 16.0 / 9.0).abs() < 0.01 && rect.min_x() == 100.0 && rect.max_y() == 200.0,
        "corner resize holds 16:9 from the opposite corner: {rect:?}"
    );
    toolbar(&mut aio, ToolbarAction::Aspect(AspectLock::Free));
    toolbar(&mut aio, ToolbarAction::Size { width: Some(300.0), height: Some(77.0) });
    assert_eq!(adjusting_rect(&aio).map(|r| r.size), Some(Size::new(300.0, 77.0)), "free lock accepts any typed size");
}

#[test]
fn the_toolbar_and_return_finish_an_adjusted_selection() {
    let mut aio = adjustable();
    key(&mut aio, Key::Confirm, NO);
    assert_eq!(area_rect(&aio), Some(r(100.0, 100.0, 200.0, 100.0)), "return commits the adjusted selection");
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Capture);
    assert!(area_rect(&aio).is_some(), "toolbar Capture commits");
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Mode(ToolbarMode::Timer));
    assert_eq!(
        aio.state,
        OverlayState::Countdown { remaining: 3, then: Target::Area(Selection { rect: r(100.0, 100.0, 200.0, 100.0) }) },
        "toolbar Timer counts down on the selection"
    );
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Mode(ToolbarMode::Scrolling));
    assert!(matches!(aio.state, OverlayState::ScrollingCapture(..)), "toolbar Scrolling starts scrolling capture on the selection");
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Mode(ToolbarMode::Fullscreen));
    assert_eq!(finished_capture(&aio).map(|c| c.1), Some(CaptureKind::Fullscreen), "toolbar Fullscreen captures the display");
    let mut aio = adjustable();
    toolbar(&mut aio, ToolbarAction::Mode(ToolbarMode::Window));
    assert_eq!(aio.state, OverlayState::WindowHover(Some(win_b())), "toolbar Window hovers the window under the cursor");
}

#[test]
fn window_mode_hovers_and_picks_windows_and_space_switches_modes() {
    let mut w = machine_at(Flow::Window, Intent::Area, p(250.0, 150.0));
    assert_eq!(w.state, OverlayState::WindowHover(Some(win_b())), "window flow starts hovering the front window");
    w.send(Input::Move(p(60.0, 80.0)));
    assert_eq!(w.state, OverlayState::WindowHover(Some(win_a())), "hover follows the cursor to the window underneath");
    w.send(Input::Move(p(550.0, 380.0)));
    assert_eq!(w.state, OverlayState::WindowHover(None), "hover over bare desktop highlights nothing");
    key(&mut w, Key::Space, NO);
    assert_eq!(w.state, OverlayState::Armed, "space switches window mode to area");
    key(&mut w, Key::Space, NO);
    w.send(Input::Move(p(250.0, 150.0)));
    down(&mut w, 250.0, 150.0, OPTION);
    assert_eq!(finished_capture(&w).map(|c| c.0), Some(Target::Window(win_b(), true)), "option-click asks for the inverted shadow");

    let mut a = machine_at(Flow::Immediate, Intent::Area, p(250.0, 150.0));
    key(&mut a, Key::Space, NO);
    assert_eq!(a.state, OverlayState::WindowHover(Some(win_b())), "space switches area mode to window");
    down(&mut a, 250.0, 150.0, NO);
    assert_eq!(finished_capture(&a), Some((Target::Window(win_b(), false), CaptureKind::Window)), "clicking picks the hovered window");
}

#[test]
fn a_timed_fullscreen_counts_down_and_a_finished_machine_ignores_input() {
    let mut t = machine_at(Flow::TimedFullscreen { seconds: 3 }, Intent::Area, p(800.0, 100.0));
    assert_eq!(
        t.state,
        OverlayState::Countdown { remaining: 3, then: Target::Fullscreen(d2()) },
        "timer counts on the display under the cursor"
    );
    t.send(Input::Tick);
    t.send(Input::Tick);
    assert_eq!(t.state, OverlayState::Countdown { remaining: 1, then: Target::Fullscreen(d2()) }, "ticks count down");
    t.send(Input::Tick);
    assert_eq!(finished_capture(&t), Some((Target::Fullscreen(d2()), CaptureKind::Timed)), "countdown ends in a timed fullscreen capture");
    let mut t = machine(Flow::TimedFullscreen { seconds: 3 });
    key(&mut t, Key::Escape, NO);
    assert_eq!(t.state, OverlayState::Finished(Finish::Cancelled), "escape cancels the countdown");
    t.send(Input::Tick);
    assert_eq!(t.state, OverlayState::Finished(Finish::Cancelled), "a finished machine ignores late input");
}

#[test]
fn scrolling_capture_shows_its_progress_and_hints() {
    let mut s = machine_at(Flow::Immediate, Intent::Scrolling, p(10.0, 10.0));
    down(&mut s, 50.0, 100.0, NO);
    drag(&mut s, 350.0, 400.0, NO);
    up(&mut s, 350.0, 400.0, NO);
    match &s.state {
        OverlayState::ScrollingCapture(sel, progress) => {
            assert_eq!(
                (sel.rect, *progress),
                (r(50.0, 100.0, 300.0, 300.0), ScrollProgress::default()),
                "scrolling area pick enters scrollingCapture"
            )
        }
        other => panic!("scrolling area pick: {other:?}"),
    }
    let progress = |s: &SelectionMachine| match &s.state {
        OverlayState::ScrollingCapture(_, p) => *p,
        other => panic!("not scrolling: {other:?}"),
    };
    s.send(Input::Scroll(ScrollOutcome::Started, 300));
    s.send(Input::Scroll(ScrollOutcome::Appended { lines: 80 }, 380));
    s.send(Input::Scroll(ScrollOutcome::NoOverlap, 380));
    assert_eq!(progress(&s), ScrollProgress { lines: 380, hint: ScrollHint::ScrollSlower }, "noOverlap raises the scroll-slower hint");
    s.send(Input::Scroll(ScrollOutcome::NoMovement, 380));
    assert_eq!(progress(&s).hint, ScrollHint::ScrollSlower, "noMovement keeps the hint");
    s.send(Input::Scroll(ScrollOutcome::Appended { lines: 40 }, 420));
    assert_eq!(progress(&s), ScrollProgress { lines: 420, hint: ScrollHint::Clear }, "appending clears the hint and updates the height");
    toolbar(&mut s, ToolbarAction::Done);
    assert_eq!(s.state, OverlayState::Finished(Finish::Scrolled), "Done finishes scrolling capture");
}

// MARK: Recording overlay (RecordOverlayTests.swift)

#[test]
fn a_recording_selects_an_area_and_the_keys_and_buttons_pick_the_style() {
    let remembered = Some(r(100.0, 100.0, 200.0, 120.0));
    let at = p(10.0, 10.0);
    let mut m = record_machine(None, at);
    assert!(m.state == OverlayState::Armed && m.recording_mode() == ToolbarMode::Area, "a recording opens armed, on the Area target");
    down(&mut m, 100.0, 100.0, NO);
    up(&mut m, 300.0, 220.0, NO);
    assert_eq!(adjusting_rect(&m), Some(r(100.0, 100.0, 200.0, 120.0)), "mouse-up leaves an adjustable selection, never a capture");
    key(&mut m, Key::Confirm, NO);
    assert_eq!(
        recorded(&m),
        Some((Target::Area(Selection { rect: r(100.0, 100.0, 200.0, 120.0) }), RecordingStyle::Video)),
        "Return records a video"
    );

    let mut m = record_machine(remembered, at);
    key(&mut m, Key::Confirm, SHIFT);
    assert_eq!(recorded(&m).map(|r| r.1), Some(RecordingStyle::Editing), "Shift-Return records it for editing");
    let mut m = record_machine(remembered, at);
    key(&mut m, Key::Confirm, OPTION);
    assert_eq!(recorded(&m).map(|r| r.1), Some(RecordingStyle::Gif), "Option-Return records it as a GIF");
    let mut m = record_machine(remembered, at);
    toolbar(&mut m, ToolbarAction::Record(RecordingStyle::Gif));
    assert_eq!(recorded(&m).map(|r| r.1), Some(RecordingStyle::Gif), "the Record GIF button records it as a GIF");

    let mut m = record_machine(remembered, at);
    assert_eq!(adjusting_rect(&m), remembered, "a remembered area opens already selected");
    toolbar(&mut m, ToolbarAction::Record(RecordingStyle::Editing));
    assert_eq!(recorded(&m).map(|r| r.1), Some(RecordingStyle::Editing), "the Record Project button records it as a project");
    let m = record_machine(Some(r(500.0, 100.0, 200.0, 100.0)), at);
    assert_eq!(adjusting_rect(&m), Some(r(500.0, 100.0, 100.0, 100.0)), "a remembered area across two displays keeps one display's part");
    let m = record_machine(Some(r(5000.0, 5000.0, 100.0, 100.0)), at);
    assert_eq!(m.state, OverlayState::Armed, "a remembered area on no display opens armed");
    let mut still = SelectionMachine::new(MachineConfig::new(Flow::Adjustable, vec![d1(), d2()]));
    toolbar(&mut still, ToolbarAction::Record(RecordingStyle::Video));
    assert_eq!(still.state, OverlayState::Idle, "the record action does nothing outside a recording");

    let mut m = record_machine(None, at);
    down(&mut m, 500.0, 100.0, NO);
    up(&mut m, 700.0, 200.0, NO);
    assert_eq!(adjusting_rect(&m).map(|r| r.max_x()), Some(600.0), "a recording's drag stays on the display it began on");
}

#[test]
fn a_recording_targets_a_whole_display_or_a_window() {
    let mut m = record_machine(None, p(300.0, 200.0));
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Fullscreen));
    assert!(
        adjusting_rect(&m) == Some(d1().frame) && m.recording_mode() == ToolbarMode::Fullscreen,
        "Fullscreen selects the display and waits"
    );
    let mut back = m.clone();
    toolbar(&mut back, ToolbarAction::Mode(ToolbarMode::Area));
    assert!(back.state == OverlayState::Armed && back.recording_mode() == ToolbarMode::Area, "Area after Fullscreen goes back to drawing");
    key(&mut m, Key::Confirm, NO);
    assert_eq!(recorded(&m).map(|r| r.0), Some(Target::Fullscreen(d1())), "a selection that fills a display records that display");
    let mut m = record_machine(Some(r(650.0, 50.0, 100.0, 100.0)), p(10.0, 10.0));
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Fullscreen));
    assert_eq!(adjusting_rect(&m), Some(d2().frame), "Fullscreen from a selection picks the selection's display");

    let mut m = record_machine(None, p(100.0, 100.0));
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Window));
    assert!(m.state == OverlayState::WindowHover(Some(win_a())) && m.recording_mode() == ToolbarMode::Window, "Window hovers the window");
    down(&mut m, 100.0, 100.0, NO);
    assert_eq!(m.state, OverlayState::WindowPicked(win_a()), "a click picks it and waits");
    m.send(Input::Move(p(400.0, 300.0)));
    assert_eq!(m.state, OverlayState::WindowPicked(win_a()), "moving the pointer keeps the pick");
    down(&mut m, 450.0, 250.0, NO);
    assert_eq!(m.state, OverlayState::WindowPicked(win_b()), "clicking another window picks that one");
    toolbar(&mut m, ToolbarAction::Record(RecordingStyle::Video));
    assert_eq!(recorded(&m), Some((Target::Window(win_b(), false), RecordingStyle::Video)), "Record MP4 records just that window");

    let mut m = record_machine(None, p(100.0, 100.0));
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Window));
    down(&mut m, 100.0, 100.0, NO);
    down(&mut m, 580.0, 380.0, NO);
    assert_eq!(m.state, OverlayState::WindowHover(None), "clicking past every window drops the pick");
    m.send(Input::Move(p(100.0, 100.0)));
    key(&mut m, Key::Confirm, SHIFT);
    assert_eq!(
        recorded(&m),
        Some((Target::Window(win_a(), false), RecordingStyle::Editing)),
        "Shift-Return on a hovered window records it"
    );
    let mut m = record_machine(None, p(100.0, 100.0));
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Window));
    down(&mut m, 100.0, 100.0, NO);
    toolbar(&mut m, ToolbarAction::Mode(ToolbarMode::Area));
    assert!(
        m.state == OverlayState::Armed && m.config.intent == Intent::Record,
        "Area from a picked window goes back to drawing, still recording"
    );
}

#[test]
fn aspect_lock_option_and_edge_snapping() {
    let mut m = record_machine(None, p(10.0, 10.0));
    toolbar(&mut m, ToolbarAction::Aspect(AspectLock::Ratio(16, 9)));
    down(&mut m, 100.0, 100.0, NO);
    up(&mut m, 260.0, 120.0, NO);
    let rect = adjusting_rect(&m).unwrap();
    assert!((rect.width() / rect.height() - 16.0 / 9.0).abs() < 0.02, "the aspect lock holds the drag to 16:9: {rect:?}");
    toolbar(&mut m, ToolbarAction::Size { width: Some(320.0), height: None });
    assert_eq!(adjusting_rect(&m).map(|r| r.size), Some(Size::new(320.0, 180.0)), "a typed width keeps the ratio");

    let mut c = machine(Flow::Immediate);
    down(&mut c, 200.0, 200.0, OPTION);
    drag(&mut c, 260.0, 240.0, OPTION);
    assert_eq!(c.live_rect(), Some(r(140.0, 160.0, 120.0, 80.0)), "Option grows the drag from its centre");
    c.send(Input::Modifiers(NO));
    assert_eq!(c.live_rect(), Some(r(200.0, 200.0, 60.0, 40.0)), "releasing Option grows it from the corner again");
    let mut c = machine(Flow::Immediate);
    down(&mut c, 50.0, 50.0, OPTION);
    drag(&mut c, 200.0, 120.0, OPTION);
    assert_eq!(
        c.live_rect(),
        Some(r(0.0, 0.0, 100.0, 100.0)),
        "a centred drag stops at the nearest display edge without moving its centre"
    );
    let mut c = machine(Flow::Adjustable);
    down(&mut c, 100.0, 100.0, NO);
    up(&mut c, 300.0, 200.0, NO);
    down(&mut c, 300.0, 200.0, OPTION);
    up(&mut c, 320.0, 210.0, OPTION);
    assert_eq!(adjusting_rect(&c), Some(r(80.0, 90.0, 240.0, 120.0)), "an Option handle drag moves the opposite edges too");
    down(&mut c, 320.0, 150.0, OPTION);
    up(&mut c, 330.0, 170.0, OPTION);
    assert_eq!(adjusting_rect(&c), Some(r(70.0, 90.0, 260.0, 120.0)), "an Option edge drag keeps the other side's size");

    let mut m = record_machine(None, p(10.0, 10.0));
    down(&mut m, 45.0, 120.0, NO);
    up(&mut m, 205.0, 254.0, NO);
    assert_eq!(adjusting_rect(&m), Some(r(40.0, 120.0, 160.0, 140.0)), "a recording's drag snaps onto window edges within 8 points");
    let mut m = record_machine(None, p(10.0, 10.0));
    down(&mut m, 45.0, 120.0, COMMAND);
    up(&mut m, 205.0, 254.0, COMMAND);
    assert_eq!(adjusting_rect(&m), Some(r(45.0, 120.0, 160.0, 134.0)), "Command holds the snapping off");
    let mut c = machine(Flow::Adjustable);
    down(&mut c, 45.0, 120.0, NO);
    up(&mut c, 205.0, 254.0, NO);
    assert_eq!(adjusting_rect(&c), Some(r(45.0, 120.0, 160.0, 134.0)), "a still capture never snaps");
    let mut m = record_machine(None, p(10.0, 10.0));
    down(&mut m, 330.0, 340.0, NO);
    up(&mut m, 360.0, 395.0, NO);
    assert_eq!(adjusting_rect(&m).map(|r| r.max_y()), Some(400.0), "the top edge snaps to the display edge");
    let mut m = record_machine(Some(r(520.0, 20.0, 40.0, 40.0)), p(10.0, 10.0));
    down(&mut m, 540.0, 40.0, NO);
    up(&mut m, 575.0, 40.0, NO);
    assert_eq!(adjusting_rect(&m).map(|r| r.max_x()), Some(600.0), "moving a selection snaps its edge to the display edge");
    let mut m = record_machine(None, p(10.0, 10.0));
    down(&mut m, 100.0, 10.0, NO);
    up(&mut m, 204.0, 30.0, NO);
    assert_eq!(
        adjusting_rect(&m),
        Some(r(100.0, 10.0, 104.0, 20.0)),
        "a window edge does not pull a pointer far above or below the window"
    );
}

#[test]
fn the_all_in_one_record_mode_keeps_the_selection_on_one_display() {
    let mut a = machine(Flow::Adjustable);
    down(&mut a, 450.0, 100.0, NO);
    up(&mut a, 650.0, 200.0, NO);
    toolbar(&mut a, ToolbarAction::Mode(ToolbarMode::Record));
    assert!(
        a.config.intent == Intent::Record && adjusting_rect(&a) == Some(r(450.0, 100.0, 150.0, 100.0)),
        "Record keeps the selection, cut to the display holding most of it"
    );
    toolbar(&mut a, ToolbarAction::Mode(ToolbarMode::Area));
    assert_eq!(a.config.intent, Intent::Record, "Area inside a recording changes the target, not the mode");
    key(&mut a, Key::Confirm, NO);
    assert_eq!(recorded(&a).map(|r| r.1), Some(RecordingStyle::Video), "and Return records");
}
