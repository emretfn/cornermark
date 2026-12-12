//! The pointer, the camera bubble, click rings and the keystroke badge of every frame (Swift
//! `CursorTrack`, `PointerPath`, `CameraLayout.frame`, `inputOverlay`), against the Swift app's
//! `frameState` in `fixtures/golden/video/tracks`: the cursor-smoothing tracks and the
//! cursor-anchored click rings.

use std::path::{Path, PathBuf};

use cornermark_core::cursor_track::{CursorFrame, CursorTrack};
use cornermark_core::frame_state::frame_state;
use cornermark_core::input::ClickEvent;
use cornermark_core::project::{CursorMotion, CursorStyle, PointerSample, RecordingProject};
use cornermark_core::project_json::from_json_bytes;
use serde_json::Value;

const TRACKS: [&str; 8] = [
    "clips-trimmed",
    "cursor-natural",
    "cursor-smooth",
    "cursor-step",
    "full-features",
    "overlays",
    "zoom-follow",
    "zoom-manual-and-adjacent",
];

fn golden(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/video").join(path)
}

fn project(name: &str) -> RecordingProject {
    from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap()
}

fn samples(name: &str) -> Vec<Value> {
    let track: Value = serde_json::from_slice(&std::fs::read(golden(&format!("tracks/{name}.json"))).unwrap()).unwrap();
    track["samples"].as_array().unwrap().clone()
}

fn close(a: f64, b: &Value, what: &str) {
    let b = b.as_f64().unwrap_or_else(|| panic!("{what}: not a number"));
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} vs {b}");
}

#[test]
fn the_pointer_matches_every_swift_cursor_track() {
    let mut drawn = 0;
    for name in TRACKS {
        let p = project(name);
        for s in samples(name) {
            let t = s["t"].as_f64().unwrap();
            let want = &s["state"]["cursor"];
            let got = frame_state(&p, t).cursor;
            let at = format!("{name} t={t}");
            match got {
                None => assert!(want.is_null(), "{at}: no pointer, Swift draws {want}"),
                Some(c) => {
                    assert!(!want.is_null(), "{at}: a pointer Swift does not draw");
                    close(c.x, &want["x"], &format!("{at} x"));
                    close(c.y, &want["y"], &format!("{at} y"));
                    close(c.scale, &want["scale"], &format!("{at} scale"));
                    close(c.opacity, &want["opacity"], &format!("{at} opacity"));
                    assert_eq!(c.style.raw(), want["style"]["case"].as_str().unwrap(), "{at} style");
                    drawn += 1;
                }
            }
        }
    }
    assert!(drawn > 500, "only {drawn} pointers compared");
}

#[test]
fn click_rings_sit_on_the_drawn_pointer_and_the_badge_matches_swift() {
    let mut rings = 0;
    for name in TRACKS {
        let p = project(name);
        for s in samples(name) {
            let t = s["t"].as_f64().unwrap();
            let want = &s["state"]["input"];
            let got = frame_state(&p, t).input;
            let at = format!("{name} t={t}");
            let theirs = want["rings"].as_array().unwrap();
            assert_eq!(got.rings.len(), theirs.len(), "{at} rings");
            for (r, w) in got.rings.iter().zip(theirs) {
                close(r.x, &w["x"], &format!("{at} ring x"));
                close(r.y, &w["y"], &format!("{at} ring y"));
                close(r.radius, &w["radius"], &format!("{at} ring radius"));
                close(r.opacity, &w["opacity"], &format!("{at} ring opacity"));
                rings += 1;
            }
            match (&got.badge, want["badge"].is_null()) {
                (None, true) => {}
                (Some(b), false) => {
                    assert_eq!(b.text, want["badge"]["text"].as_str().unwrap(), "{at} badge");
                    close(b.scale, &want["badge"]["scale"], &format!("{at} badge scale"));
                    close(b.opacity, &want["badge"]["opacity"], &format!("{at} badge opacity"));
                }
                (b, _) => panic!("{at}: badge {b:?} vs {}", want["badge"]),
            }
        }
    }
    assert!(rings > 20, "only {rings} rings compared");
}

#[test]
fn the_camera_bubble_matches_every_swift_track() {
    let mut placed = 0;
    for name in TRACKS {
        let p = project(name);
        for s in samples(name) {
            let t = s["t"].as_f64().unwrap();
            let want = &s["state"]["camera"];
            let at = format!("{name} t={t}");
            match frame_state(&p, t).camera {
                None => assert!(want.is_null(), "{at}: no camera, Swift has {want}"),
                Some(c) => {
                    let r = &want["rect"];
                    close(c.rect.min_x(), &r["x"], &format!("{at} x"));
                    close(c.rect.min_y(), &r["y"], &format!("{at} y"));
                    close(c.rect.width(), &r["width"], &format!("{at} w"));
                    close(c.rect.height(), &r["height"], &format!("{at} h"));
                    close(c.corner_radius, &want["cornerRadius"], &format!("{at} radius"));
                    close(c.fill, &want["fill"], &format!("{at} fill"));
                    assert_eq!(c.is_mirrored, want["isMirrored"].as_bool().unwrap(), "{at} mirrored");
                    placed += 1;
                }
            }
        }
    }
    assert!(placed > 50, "only {placed} cameras compared");
}

fn still_then_move() -> RecordingProject {
    let mut p = RecordingProject::default();
    p.source.point_width = 800.0;
    p.source.point_height = 600.0;
    p.events.pointer = vec![
        PointerSample { t: 0.0, x: 100.0, y: 100.0 },
        PointerSample { t: 3.0, x: 100.0, y: 100.0 },
        PointerSample { t: 3.5, x: 300.0, y: 100.0 },
    ];
    p
}

#[test]
fn a_hidden_pointer_or_a_recording_without_one_draws_nothing() {
    let mut p = still_then_move();
    p.edits.cursor.is_visible = false;
    assert_eq!(CursorTrack::frame(&p, 1.0), None);
    let mut empty = still_then_move();
    empty.events.pointer.clear();
    assert_eq!(CursorTrack::frame(&empty, 1.0), None);
}

#[test]
fn hide_when_not_moving_fades_out_after_the_delay_and_is_back_before_the_move() {
    let mut p = still_then_move();
    p.edits.cursor.hides_when_idle = true;
    // Still from 0 to 3 s: full until 1.5 s, gone by 1.8 s, back in full by 3 s.
    assert_eq!(CursorTrack::frame(&p, 1.0).map(|c| c.opacity), Some(1.0));
    assert_eq!(CursorTrack::frame(&p, 2.5), None);
    let back = CursorTrack::frame(&p, 2.925).expect("fading back in").opacity;
    assert!((back - 0.5).abs() < 1e-9, "{back}");
    assert_eq!(CursorTrack::frame(&p, 3.0).map(|c| c.opacity), Some(1.0));
}

#[test]
fn a_click_presses_the_pointer_to_80_percent_and_lets_it_back() {
    let mut p = still_then_move();
    p.edits.cursor.presses_on_click = true;
    p.edits.cursor.scale = 2.0;
    p.events.clicks = vec![ClickEvent { t: 1.0, x: 100.0, y: 100.0 }];
    let scale = |t: f64| CursorTrack::frame(&p, t).unwrap().scale;
    assert_eq!(scale(0.9), 2.0);
    assert!((scale(1.05) - 1.6).abs() < 1e-12);
    assert_eq!(scale(1.3), 2.0);
}

#[test]
fn smooth_motion_lags_a_moving_pointer_and_never_passes_a_stop() {
    let mut p = still_then_move();
    p.edits.cursor.motion = CursorMotion::Smooth;
    p.edits.cursor.style = CursorStyle::Dot;
    let at = |t: f64| CursorTrack::frame(&p, t).unwrap();
    let CursorFrame { x, style, .. } = at(3.25);
    assert!(x < 200.0 && x > 100.0, "{x}");
    assert_eq!(style, CursorStyle::Dot);
    let mut last = 0.0;
    for k in 0..200 {
        let x = at(3.0 + f64::from(k) * 0.02).x;
        assert!(x <= 300.0 + 1e-9 && x >= last, "{x}");
        last = x;
    }
    assert!((at(6.0).x - 300.0).abs() < 0.01);
}
