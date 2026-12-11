//! The golden seam: every SelectionMachine trace the Swift app wrote (`fixtures/golden/selection`, F1) replayed through
//! the Rust machine. After each input the state, cursor, live rect, recording mode and cursor display must match.

use std::path::{Path, PathBuf};

use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::*;
use serde_json::{Map, Value, json};

/// Doubles agree to this much. The Swift traces are byte-identical run to run; the slack only absorbs libm differences
/// (`hypot`) between platforms.
const TOLERANCE: f64 = 1e-9;

#[test]
fn every_swift_selection_trace_replays_identically() {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    assert_eq!(files.len(), 28, "the F1 fixtures hold 28 scenarios");
    for file in files {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let trace: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mut machine = SelectionMachine::new(config(&trace["config"]));
        for (i, step) in trace["steps"].as_array().unwrap().iter().enumerate() {
            machine.send(input(&step["input"]));
            let got = json!({
                "input": step["input"].clone(),
                "state": state(&machine.state),
                "cursor": point(machine.cursor),
                "liveRect": machine.live_rect().map(rect).unwrap_or(Value::Null),
                "recordingMode": case(mode_name(machine.recording_mode())),
                "cursorDisplay": machine.cursor_display().map(|d| json!(d.id)).unwrap_or(Value::Null),
            });
            assert_same(step, &got, &format!("{name} step {i}"));
        }
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/selection")
}

// MARK: Comparing

fn assert_same(want: &Value, got: &Value, at: &str) {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= TOLERANCE, "{at}: {a} != {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            let (ka, kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
            assert_eq!(ka, kb, "{at}: keys");
            for (k, v) in a {
                assert_same(v, &b[k], &format!("{at}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert_same(x, y, &format!("{at}[{i}]"));
            }
        }
        _ => assert_eq!(want, got, "{at}"),
    }
}

// MARK: Reading the Swift encoding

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

fn read_display(v: &Value) -> DisplayGeometry {
    DisplayGeometry { id: v["id"].as_u64().unwrap() as u32, frame: read_rect(&v["frame"]), scale: f(&v["scale"]) }
}

fn read_window(v: &Value) -> WindowSnapshot {
    WindowSnapshot {
        id: v["id"].as_u64().unwrap() as u32,
        title: v["title"].as_str().unwrap().into(),
        app_name: v["appName"].as_str().unwrap().into(),
        frame: read_rect(&v["frame"]),
    }
}

fn read_aspect(v: &Value) -> AspectLock {
    match name(v) {
        "free" => AspectLock::Free,
        "ratio" => AspectLock::Ratio(v["value0"].as_i64().unwrap() as i32, v["value1"].as_i64().unwrap() as i32),
        other => panic!("aspect {other}"),
    }
}

fn config(v: &Value) -> MachineConfig {
    let flow = match name(&v["flow"]) {
        "immediate" => Flow::Immediate,
        "adjustable" => Flow::Adjustable,
        "window" => Flow::Window,
        "timedFullscreen" => Flow::TimedFullscreen { seconds: v["flow"]["seconds"].as_i64().unwrap() as i32 },
        other => panic!("flow {other}"),
    };
    let intent = match name(&v["intent"]) {
        "area" => Intent::Area,
        "scrolling" => Intent::Scrolling,
        "timer" => Intent::Timer,
        "record" => Intent::Record,
        other => panic!("intent {other}"),
    };
    MachineConfig {
        flow,
        intent,
        aspect: read_aspect(&v["aspect"]),
        timer_seconds: v["timerSeconds"].as_i64().unwrap() as i32,
        displays: v["displays"].as_array().unwrap().iter().map(read_display).collect(),
        windows: v["windows"].as_array().unwrap().iter().map(read_window).collect(),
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
        "arrow" => Key::Arrow(match name(&v["value"]) {
            "left" => Arrow::Left,
            "right" => Arrow::Right,
            "up" => Arrow::Up,
            "down" => Arrow::Down,
            other => panic!("arrow {other}"),
        }),
        other => panic!("key {other}"),
    }
}

fn read_mode(v: &Value) -> ToolbarMode {
    match name(v) {
        "area" => ToolbarMode::Area,
        "window" => ToolbarMode::Window,
        "fullscreen" => ToolbarMode::Fullscreen,
        "scrolling" => ToolbarMode::Scrolling,
        "timer" => ToolbarMode::Timer,
        "record" => ToolbarMode::Record,
        other => panic!("mode {other}"),
    }
}

fn read_style(v: &Value) -> RecordingStyle {
    match name(v) {
        "video" => RecordingStyle::Video,
        "editing" => RecordingStyle::Editing,
        "gif" => RecordingStyle::Gif,
        other => panic!("style {other}"),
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
                "mode" => ToolbarAction::Mode(read_mode(&a["value"])),
                "aspect" => ToolbarAction::Aspect(read_aspect(&a["value"])),
                "size" => ToolbarAction::Size { width: a["width"].as_f64(), height: a["height"].as_f64() },
                "capture" => ToolbarAction::Capture,
                "record" => ToolbarAction::Record(read_style(&a["value"])),
                "done" => ToolbarAction::Done,
                other => panic!("toolbar {other}"),
            }
        }),
        "scroll" => {
            let o = &v["value0"];
            let outcome = match name(o) {
                "started" => ScrollOutcome::Started,
                "appended" => ScrollOutcome::Appended { lines: o["lines"].as_i64().unwrap() as i32 },
                "noMovement" => ScrollOutcome::NoMovement,
                "scrolledBackward" => ScrollOutcome::ScrolledBackward,
                "noOverlap" => ScrollOutcome::NoOverlap,
                "sizeMismatch" => ScrollOutcome::SizeMismatch,
                "unreadable" => ScrollOutcome::Unreadable,
                other => panic!("outcome {other}"),
            };
            Input::Scroll(outcome, v["lines"].as_i64().unwrap() as i32)
        }
        other => panic!("input {other}"),
    }
}

// MARK: Writing the Swift encoding

fn case(name: &str) -> Value {
    json!({ "case": name })
}

fn case_with(name: &str, fields: Value) -> Value {
    let mut m = Map::new();
    m.insert("case".into(), json!(name));
    if let Value::Object(f) = fields {
        m.extend(f);
    }
    Value::Object(m)
}

fn point(p: Point) -> Value {
    json!({ "x": p.x, "y": p.y })
}

fn rect(r: Rect) -> Value {
    json!({ "x": r.origin.x, "y": r.origin.y, "width": r.size.width, "height": r.size.height })
}

fn opt_point(p: Option<Point>) -> Value {
    p.map(point).unwrap_or(Value::Null)
}

fn display(d: &DisplayGeometry) -> Value {
    json!({ "id": d.id, "frame": rect(d.frame), "scale": d.scale })
}

fn window(w: &WindowSnapshot) -> Value {
    json!({ "id": w.id, "title": w.title, "appName": w.app_name, "frame": rect(w.frame) })
}

fn aspect(a: AspectLock) -> Value {
    match a {
        AspectLock::Free => case("free"),
        AspectLock::Ratio(w, h) => case_with("ratio", json!({ "value0": w, "value1": h })),
    }
}

fn mode_name(m: ToolbarMode) -> &'static str {
    match m {
        ToolbarMode::Area => "area",
        ToolbarMode::Window => "window",
        ToolbarMode::Fullscreen => "fullscreen",
        ToolbarMode::Scrolling => "scrolling",
        ToolbarMode::Timer => "timer",
        ToolbarMode::Record => "record",
    }
}

fn handle_name(h: Handle) -> &'static str {
    match h {
        Handle::TopLeft => "topLeft",
        Handle::Top => "top",
        Handle::TopRight => "topRight",
        Handle::Right => "right",
        Handle::BottomRight => "bottomRight",
        Handle::Bottom => "bottom",
        Handle::BottomLeft => "bottomLeft",
        Handle::Left => "left",
    }
}

fn selection(s: &Selection) -> Value {
    json!({ "rect": rect(s.rect) })
}

fn target(t: &Target) -> Value {
    match t {
        Target::Area(s) => case_with("area", json!({ "value": selection(s) })),
        Target::Window(w, toggle_shadow) => case_with("window", json!({ "value0": window(w), "toggleShadow": toggle_shadow })),
        Target::Fullscreen(d) => case_with("fullscreen", json!({ "value": display(d) })),
    }
}

fn kind_name(k: CaptureKind) -> &'static str {
    match k {
        CaptureKind::Area => "area",
        CaptureKind::Window => "window",
        CaptureKind::Fullscreen => "fullscreen",
        CaptureKind::Scrolling => "scrolling",
        CaptureKind::Timed => "timed",
        CaptureKind::Imported => "imported",
    }
}

fn style_name(s: RecordingStyle) -> &'static str {
    match s {
        RecordingStyle::Video => "video",
        RecordingStyle::Editing => "editing",
        RecordingStyle::Gif => "gif",
    }
}

fn state(s: &OverlayState) -> Value {
    match s {
        OverlayState::Idle => case("idle"),
        OverlayState::Armed => case("armed"),
        OverlayState::Dragging(d) => case_with(
            "dragging",
            json!({ "value": {
                "space": { "displays": d.space.displays.iter().map(display).collect::<Vec<_>>(), "bounds": rect(d.space.bounds) },
                "start": point(d.start),
                "current": point(d.current),
                "aspect": aspect(d.aspect),
                "movingFrom": opt_point(d.moving_from),
                "fromCenter": d.from_center,
            }}),
        ),
        OverlayState::Adjusting(sel, gesture) => case_with(
            "adjusting",
            json!({
                "value0": selection(sel),
                "value1": match gesture {
                    None => Value::Null,
                    Some(Gesture::Resize(h, original)) => case_with("resize", json!({ "value0": case(handle_name(*h)), "original": rect(*original) })),
                    Some(Gesture::Move { grab }) => case_with("move", json!({ "grab": point(*grab) })),
                },
            }),
        ),
        OverlayState::WindowHover(w) => case_with("windowHover", json!({ "value": w.as_ref().map(window).unwrap_or(Value::Null) })),
        OverlayState::WindowPicked(w) => case_with("windowPicked", json!({ "value": window(w) })),
        OverlayState::Countdown { remaining, then } => case_with("countdown", json!({ "remaining": remaining, "then": target(then) })),
        OverlayState::ScrollingCapture(area, progress) => case_with(
            "scrollingCapture",
            json!({
                "value0": { "rect": rect(area.rect), "display": display(&area.display) },
                "value1": { "lines": progress.lines, "hint": case(match progress.hint {
                    ScrollHint::Clear => "clear",
                    ScrollHint::ScrollSlower => "scrollSlower",
                }) },
            }),
        ),
        OverlayState::Finished(finish) => case_with(
            "finished",
            json!({ "value": match finish {
                Finish::Capture(t, k) => case_with("capture", json!({ "value0": target(t), "value1": case(kind_name(*k)) })),
                Finish::Record(t, s) => case_with("record", json!({ "value0": target(t), "value1": case(style_name(*s)) })),
                Finish::Scrolled => case("scrolled"),
                Finish::Cancelled => case("cancelled"),
            }}),
        ),
    }
}
