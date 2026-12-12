//! Clicks and keys while recording (Swift `HarnessCapture/InputTests.swift`): a scripted input
//! source and the synthetic display through the real encoder, then decoded. No real input tap is
//! created and nothing asks for Input Monitoring.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use cornermark_core::document::Rgba;
use cornermark_core::geometry::Rect;
use cornermark_core::input::{ClickHighlight, InputCapture, KeyEvent, KeyLabelStyle, KeystrokeDisplay, KeystrokeKeys};
use cornermark_platform::input::{RawInput, RawKey};
use cornermark_platform::media::{self, BgraFrame};
use cornermark_record::input::{InputMarks, InputPacing, InputReading, InputScript, LiveInputSource, ScriptClick, ScriptedInputSource};
use cornermark_record::synthetic::{DISPLAY_FRAME, Pacing, SyntheticFrameSource};
use cornermark_record::{Recorder, RecordingError, RecordingOptions, RecordingReport, SystemEncoders};
use cornermark_render::input::{InputInk, badge_frame};

const FPS: u32 = 30;
const AREA: Rect = Rect::new(0.0, 360.0, 640.0, 360.0);
const ALL: InputCapture = InputCapture { clicks: true, keys: Some(KeystrokeKeys::All) };

fn script() -> InputScript {
    InputScript {
        clicks: vec![ScriptClick { t: 0.45, x: 0.5, y: 0.2 }, ScriptClick { t: 1.9, x: 0.85, y: 0.2 }],
        keys: vec![
            KeyEvent { t: 0.45, label: "\u{2318}K".into(), is_command: true },
            KeyEvent { t: 1.2, label: "a".into(), is_command: false },
        ],
        period: 0.0,
    }
}

fn ink() -> InputInk {
    let lemon = Rgba::new(0.93, 0.93, 0.25, 1.0);
    InputInk {
        clicks: [lemon; 5],
        halo: Rgba::new(0.0, 0.0, 0.0, 0.45),
        badge_fill: [Rgba::new(0.08, 0.08, 0.08, 0.88), Rgba::new(1.0, 1.0, 1.0, 1.0)],
        badge_text: [Rgba::new(0.95, 0.95, 0.95, 1.0), Rgba::new(0.1, 0.1, 0.1, 1.0)],
        badge_border: [Rgba::new(0.25, 0.25, 0.25, 1.0), Rgba::new(0.8, 0.8, 0.8, 1.0)],
    }
}

fn marks() -> InputMarks {
    InputMarks {
        clicks: ClickHighlight { is_visible: true, ..ClickHighlight::default() },
        keystrokes: KeystrokeDisplay { is_visible: true, keys: KeystrokeKeys::All, ..KeystrokeDisplay::default() },
        ink: ink(),
    }
}

struct Take {
    report: RecordingReport,
    marked: (u32, u32),
}

/// Frames from `origin` seconds on the source clock; the script's zero at `origin - lead`.
fn record(
    path: &Path,
    capture: InputCapture,
    marks: Option<InputMarks>,
    frames: u32,
    skipping: BTreeSet<u32>,
    origin: f64,
    lead: f64,
) -> Result<Take, RecordingError> {
    let pacing = Pacing::Scripted { frames, skipping, origin_ns: (origin * 1e9) as i64 };
    let source =
        SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, Some(AREA), RecordingOptions { fps: FPS, ..RecordingOptions::default() }, pacing);
    let input = ScriptedInputSource::new(script(), capture, InputPacing::Fixed { origin: origin - lead, seconds: 4.0 });
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), path, 0.2).with_input(Box::new(input));
    if let Some(m) = marks {
        recorder = recorder.with_marks(m);
    }
    recorder.start(Arc::new(|e| panic!("the synthetic source failed: {e}")))?;
    let report = recorder.stop()?;
    Ok(Take { report, marked: recorder.marked_frames() })
}

fn frames(path: &Path) -> Vec<BgraFrame> {
    let mut out = Vec::new();
    media::read_video(path, &mut |_, f| out.push(f.clone())).expect("decoded");
    out
}

fn frame_at(frames: &[BgraFrame], seconds: f64) -> &BgraFrame {
    &frames[(seconds * f64::from(FPS)).round() as usize]
}

/// A lemon pixel on the row `y` between `x0` and `x1` points (the frame is 1 pixel per point).
fn lemon(f: &BgraFrame, y: f64, x0: f64, x1: f64) -> bool {
    (x0 as u32..=x1 as u32).any(|x| {
        let [b, g, r, _] = f.pixel(x, y as u32);
        r > 180 && g > 180 && b < 120
    })
}

#[test]
fn clicks_and_keys_land_on_the_video_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let take = record(&dir.path().join("project.mp4"), ALL, None, 75, BTreeSet::new(), 5.0, 0.2).expect("recorded");
    let r = &take.report;
    let times: Vec<f64> = r.clicks.iter().map(|c| (c.t * 1e6).round() / 1e6).collect();
    assert_eq!(times, [0.25, 1.7], "measured from the first frame: {:?}", r.clicks);
    assert_eq!((r.clicks[0].x, r.clicks[0].y), (320.0, 72.0), "in points of the area, top-left origin");
    assert_eq!(r.keys.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(), ["\u{2318}K", "a"]);
    assert!((r.keys[0].t - 0.25).abs() < 1e-9);
    assert_eq!(take.marked, (0, 0), "without marks nothing is drawn: the tracks stay editable");

    let early = record(&dir.path().join("early.mp4"), ALL, None, 75, BTreeSet::new(), 5.0, 0.6).expect("recorded");
    assert_eq!((early.report.clicks.len(), early.report.keys.len()), (1, 1), "an event before the first frame is left out");

    let shortcuts = InputCapture { clicks: false, keys: Some(KeystrokeKeys::Shortcuts) };
    let s = record(&dir.path().join("shortcuts.mp4"), shortcuts, None, 75, BTreeSet::new(), 0.0, 0.0).expect("recorded");
    assert!(s.report.clicks.is_empty(), "clicks off stores no click");
    assert_eq!(
        s.report.keys.iter().map(|k| k.label.as_str()).collect::<Vec<_>>(),
        ["\u{2318}K"],
        "Shortcuts only never stores a typed key"
    );
}

#[test]
fn a_video_draws_its_marks_into_its_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("video.mp4");
    let take = record(&path, ALL, Some(marks()), 100, BTreeSet::new(), 0.0, 0.0).expect("recorded");
    assert!(take.marked.0 > 0 && take.marked.1 == 0, "marks drawn, and a steady stream needs no filled slots: {:?}", take.marked);
    assert_eq!(take.report.clicks.len(), 2, "the recorder still keeps the clicks it drew");
    let f = frames(&path);
    let (ring_x, ring_y) = (320.0, 72.0);
    assert!(!lemon(frame_at(&f, 0.4), ring_y, ring_x + 8.0, ring_x + 22.0), "no ring before the click");
    assert!(lemon(frame_at(&f, 0.5), ring_y, ring_x + 8.0, ring_x + 22.0), "a lemon ring around the click just after it");
    assert!(!lemon(frame_at(&f, 0.9), ring_y, ring_x + 8.0, ring_x + 22.0), "and none past its 0.4 s life");

    let badge = badge_frame("\u{2318}K", AREA.size, &marks().keystrokes);
    let shown = frame_at(&f, 1.0).pixel(badge.mid_x() as u32, (badge.min_y() + 3.0) as u32);
    assert!(shown[..3].iter().all(|v| *v < 60), "the dark badge at the bottom centre after the shortcut: {shown:?} in {badge:?}");
    // The shortcut's badge gives way to the typed "a" at 1.2 s, which has faded by 3.0 s.
    let later = frame_at(&f, 3.1).pixel(badge.mid_x() as u32, (badge.min_y() + 3.0) as u32);
    assert!(later[..3].iter().any(|v| *v > 80), "and is gone once its hold and fade pass: {later:?}");
}

#[test]
fn a_still_screen_still_shows_its_marks_grow_and_fade() {
    let dir = tempfile::tempdir().unwrap();
    // No picture from 0.5 s to 1.5 s, as a live stream sends none while the screen is still.
    let gap: BTreeSet<u32> = (15..45).collect();
    let plain = record(&dir.path().join("plain.mp4"), ALL, None, 75, gap.clone(), 0.0, 0.0).expect("recorded");
    assert_eq!(plain.report.video.frames_written, 45, "without marks only the pictures that came");
    let path = dir.path().join("gap.mp4");
    let take = record(&path, ALL, Some(marks()), 75, gap, 0.0, 0.0).expect("recorded");
    let filled = take.marked.1 as usize;
    assert!(filled > 5, "the slots in the gap where a mark changed are filled: {:?}", take.marked);
    assert_eq!(take.report.video.frames_written, 45 + filled);
    let f = frames(&path);
    assert_eq!(f.len(), 45 + filled);
    // 0.6 s: the ring (0.45 s) still shows in a filled picture.
    let times = media::read_video(&path, &mut |_, _| {}).unwrap().frame_times_ns;
    // The picture showing at `s`: the last one at or before it.
    let index = |s: f64| times.iter().rposition(|t| (*t as f64 / 1e9) <= s + 1e-3).unwrap();
    assert!(lemon(&f[index(0.6)], 72.0, 328.0, 342.0), "the ring still grows and fades while the screen is still");
    assert!(!lemon(&f[index(1.0)], 72.0, 328.0, 342.0), "and a clean picture follows once it is gone");
}

fn key(code: u32, command: bool, repeat: bool, secure: bool) -> RawInput {
    RawInput::Key(RawKey { code, base: "s".into(), typed: "s".into(), command, repeat, secure, ..RawKey::default() })
}

#[test]
fn the_live_boundary_keeps_what_swift_keeps() {
    let area = Rect::new(0.0, 0.0, 800.0, 600.0);
    let read = |raw: &RawInput, capture: InputCapture| LiveInputSource::reading(raw, &capture, area, KeyLabelStyle::Mac, 3.0);
    match read(&key(1, true, false, false), ALL) {
        Some(InputReading::Key(k)) => assert_eq!((k.label.as_str(), k.is_command, k.t), ("\u{2318}S", true, 3.0)),
        other => panic!("a Command key press becomes a shortcut label: {other:?}"),
    }
    assert_eq!(read(&key(1, true, false, true), ALL), None, "no key is kept while secure input is on");
    assert_eq!(read(&key(1, true, true, false), ALL), None, "a held key's repeats are left out");
    assert_eq!(
        read(&key(1, false, false, false), InputCapture { clicks: true, keys: Some(KeystrokeKeys::Shortcuts) }),
        None,
        "Shortcuts only leaves out typing"
    );
    assert_eq!(read(&key(1, true, false, false), InputCapture { clicks: true, keys: None }), None, "keys off keeps no key");
    // Global points, y up: 500 up from the bottom of a 600-point area is 100 down from its top.
    match read(&RawInput::Press { x: 100.0, y: 500.0 }, ALL) {
        Some(InputReading::Click(c)) => assert_eq!((c.x, c.y, c.t), (100.0, 100.0, 3.0)),
        other => panic!("a click inside the area: {other:?}"),
    }
    assert_eq!(read(&RawInput::Press { x: 900.0, y: 500.0 }, ALL), None, "a click outside the area is left out");
    let windows = LiveInputSource::reading(&key(0x53, false, false, false), &ALL, area, KeyLabelStyle::Windows, 0.0);
    assert!(matches!(windows, Some(InputReading::Key(k)) if k.label == "s"));
    assert_eq!(cornermark_platform::input::watches_started(), 0, "no tap or hook was created in this run");
}

#[test]
fn a_scripted_source_replays_its_tour_as_time_passes() {
    let area = Rect::new(0.0, 0.0, 1000.0, 500.0);
    let events = InputScript::tour().events(0.0, 7.5, area.size);
    assert_eq!(events.len(), 13, "one lap and the first click of the next: {events:?}");
    match &events[0] {
        InputReading::Click(c) => assert_eq!((c.t, c.x, c.y), (0.3, 150.0, 100.0)),
        other => panic!("{other:?}"),
    }
    assert!((events[12].t() - 7.3).abs() < 1e-9, "the tour starts over after 7 s");
}

/// Swift's order: the camera is drawn into the screen's picture first, the marks over it.
#[test]
fn a_click_on_the_camera_bubble_rings_over_the_camera() {
    use cornermark_core::camera::CameraBubble;
    use cornermark_record::camera::{CameraLook, CameraManual, CameraPacing, CameraRecording, SyntheticCameraSource};
    use cornermark_record::synthetic::{Manual, scene_colour};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("camera-marks.mp4");
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let source = SyntheticFrameSource::new(
        DISPLAY_FRAME,
        1.0,
        Some(AREA),
        RecordingOptions { fps: FPS, ..RecordingOptions::default() },
        Pacing::Manual(screen.clone()),
    );
    let cam = SyntheticCameraSource::new(640, 360, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    // The default bubble: a medium circle in the bottom-left cell, (14, 238, 108, 108); the click at its middle.
    let script = InputScript { clicks: vec![ScriptClick { t: 0.45, x: 0.1, y: 0.8 }], keys: vec![], period: 0.0 };
    let input = ScriptedInputSource::new(script, ALL, InputPacing::Fixed { origin: 0.0, seconds: 2.0 });
    let mut rec = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &path, 0.2)
        .with_camera(CameraRecording::new(Box::new(cam), CameraLook::new(CameraBubble::default())))
        .with_input(Box::new(input))
        .with_marks(marks());
    rec.start(Arc::new(|e| panic!("the synthetic source failed: {e}"))).expect("started");
    assert!(rec.camera_in_picture() && rec.marks_in_picture());
    camera.advance(1);
    screen.advance(30);
    rec.stop().expect("recorded");
    let f = frames(&path);
    let at = frame_at(&f, 0.5);
    assert!(lemon(at, 288.0, 72.0, 86.0), "the ring shows over the bubble");
    let inside = at.pixel(40, 320);
    let scene = scene_colour(40.0, 320.0, (DISPLAY_FRAME.width(), DISPLAY_FRAME.height()));
    let differs = (0..3).any(|i| (i32::from(inside[i]) - i32::from(scene[i])).abs() > 24);
    assert!(differs, "the camera is in the picture under it: {inside:?} vs the screen's {scene:?}");
    assert!(!lemon(frame_at(&f, 0.95), 288.0, 72.0, 86.0), "and the ring is gone after its life, the camera still there");
}
