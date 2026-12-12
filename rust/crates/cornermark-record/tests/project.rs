//! A Record Project's tracks (R7): the pointer track and the project file a finished recording
//! describes (`fixtures/golden/recording-project/{new-recordings,pointer-tracks,pointer-script}.json`),
//! and the camera written to its own file on the video's timeline instead of into the picture.
//! Only synthetic sources: no screen, pointer, camera or permission is touched.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cornermark_core::camera::{CameraBubble, CameraShape, CameraSize, CameraSpan};
use cornermark_core::geometry::Rect;
use cornermark_core::grid_position::GridPosition;
use cornermark_core::input::{ClickColor, ClickEvent, ClickHighlight, ClickSize, ClickStyle, KeyEvent, KeystrokeDisplay};
use cornermark_core::project::{PointerSample, PointerTrackBuilder, pointer_position};
use cornermark_core::project_json::to_app_json;
use cornermark_platform::media::{self, BgraFrame};
use cornermark_record::camera::{
    CameraLook, CameraManual, CameraPacing, CameraRecording, CameraTrackReport, MARKER, SyntheticCameraSource,
};
use cornermark_record::options::FrameFormat;
use cornermark_record::pointer::{PointerPacing, PointerScript, PointerSource, ScriptedPointerSource};
use cornermark_record::recorder::pointer_on_video;
use cornermark_record::synthetic::{DISPLAY_FRAME, Manual, Pacing, SyntheticFrameSource};
use cornermark_record::writer::{RecordingPause, WriterReport};
use cornermark_record::{AudioTrackReport, Recorder, RecordingError, RecordingOptions, RecordingReport, SystemEncoders, TrackKind};
use serde_json::Value;

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/recording-project").join(name)
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(golden(name)).unwrap()).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn samples(v: &Value) -> Vec<PointerSample> {
    v.as_array().unwrap().iter().map(|s| PointerSample { t: f(&s["t"]), x: f(&s["x"]), y: f(&s["y"]) }).collect()
}

#[test]
fn a_finished_recording_describes_the_project_swift_writes() {
    let cases = json("new-recordings.json");
    for c in cases.as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let folder = PathBuf::from(format!("/Recordings/{name}.cornermarkvideo"));
        let fps = c["fps"].as_u64().unwrap() as u32;
        let a = &c["area"];
        let audio_track = |kind, file: &str, channels| AudioTrackReport {
            kind,
            path: folder.join(file),
            rate: 48_000.0,
            channels,
            frames: 0,
            filled: 0.0,
        };
        let mut audio = Vec::new();
        if c["microphone"].as_bool().unwrap() {
            audio.push(audio_track(TrackKind::Microphone, "mic.m4a", 1));
        }
        if c["system"].as_bool().unwrap() {
            audio.push(audio_track(TrackKind::System, "system.m4a", 2));
        }
        let camera = c["camera"].as_object().map(|b| CameraTrackReport {
            file: Some(folder.join("camera.mp4")),
            pictures: 0,
            filled: 0,
            bubble: CameraBubble {
                is_visible: true,
                shape: CameraShape::from_raw(b["shape"].as_str().unwrap()).unwrap(),
                size: CameraSize::from_raw(b["size"].as_str().unwrap()).unwrap(),
                position: GridPosition::from_raw(b["position"].as_str().unwrap()).unwrap(),
                is_mirrored: b["isMirrored"].as_bool().unwrap(),
                full_screen: b["fullScreen"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| CameraSpan { from: f(&s["from"]), to: f(&s["to"]) })
                    .collect(),
            },
        });
        let report = RecordingReport {
            video: WriterReport {
                path: folder.join("screen.mp4"),
                format: FrameFormat::new(c["width"].as_i64().unwrap(), c["height"].as_i64().unwrap(), i64::from(fps)),
                frames_written: 0,
                frames_dropped: 0,
                duration: f(&c["duration"]),
                file_bytes: 0,
                bit_rate: 0,
                first_frame_time: 0.0,
                pauses: Vec::new(),
            },
            area: Rect::new(f(&a["x"]), f(&a["y"]), f(&a["width"]), f(&a["height"])),
            audio,
            clicks: c["clicks"].as_array().unwrap().iter().map(|e| ClickEvent { t: f(&e["t"]), x: f(&e["x"]), y: f(&e["y"]) }).collect(),
            keys: c["keys"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| KeyEvent {
                    t: f(&e["t"]),
                    label: e["label"].as_str().unwrap().into(),
                    is_command: e["isCommand"].as_bool().unwrap(),
                })
                .collect(),
            camera,
            pointer: samples(&c["pointer"]),
        };
        // `RecordingController.finish`: the panel's settings are the project's first look.
        let mut project = report.project();
        project.edits.cursor.is_visible = c["showCursor"].as_bool().unwrap();
        let k = &c["clicksShown"];
        project.edits.clicks = ClickHighlight {
            is_visible: k["isVisible"].as_bool().unwrap(),
            color: ClickColor::from_raw(k["color"].as_str().unwrap()).unwrap(),
            style: ClickStyle::from_raw(k["style"].as_str().unwrap()).unwrap(),
            size: ClickSize::from_raw(k["size"].as_str().unwrap()).unwrap(),
            animates: k["animates"].as_bool().unwrap(),
        };
        let k = &c["keystrokes"];
        project.edits.keystrokes = KeystrokeDisplay {
            is_visible: k["isVisible"].as_bool().unwrap(),
            keys: cornermark_core::input::KeystrokeKeys::from_raw(k["keys"].as_str().unwrap()).unwrap(),
            position: GridPosition::from_raw(k["position"].as_str().unwrap()).unwrap(),
            size: cornermark_core::input::KeystrokeSize::from_raw(k["size"].as_str().unwrap()).unwrap(),
            theme: cornermark_core::input::KeystrokeTheme::from_raw(k["theme"].as_str().unwrap()).unwrap(),
        };
        let expected = std::fs::read_to_string(golden(c["file"].as_str().unwrap())).unwrap();
        assert_eq!(to_app_json(&project), expected, "{name}");
    }
}

#[test]
fn the_pointer_track_keeps_what_swift_keeps() {
    for c in json("pointer-tracks.json").as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let mut builder = PointerTrackBuilder::default();
        for r in c["readings"].as_array().unwrap() {
            builder.add(f(&r[0]), f(&r[1]), f(&r[2]));
        }
        let pauses: Vec<RecordingPause> =
            c["pauses"].as_array().unwrap().iter().map(|p| RecordingPause { from: f(&p["from"]), to: f(&p["to"]) }).collect();
        let first = f(&c["firstFrameTime"]);
        let paused: f64 = pauses.iter().map(|p| p.to - p.from).sum();
        let end = f(&c["duration"]) + paused;
        assert_eq!(builder.samples(first, first + end), samples(&c["samples"]), "{name}: samples");
        assert_eq!(pointer_on_video(&builder, first, end, &pauses), samples(&c["pointer"]), "{name}: on the video");
    }
}

#[test]
fn the_scripted_pointer_tours_the_area_as_swift_s_does() {
    let fixture = json("pointer-script.json");
    let tour = PointerScript::tour();
    for p in fixture["tour"]["positions"].as_array().unwrap() {
        let (x, y) = tour.position(f(&p[0])).unwrap();
        assert!((x - f(&p[1])).abs() < 1e-12 && (y - f(&p[2])).abs() < 1e-12, "t={}", f(&p[0]));
    }
    let fixed = &fixture["fixed"];
    let a = &fixed["area"];
    let area = Rect::new(f(&a["x"]), f(&a["y"]), f(&a["width"]), f(&a["height"]));
    let readings = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = readings.clone();
    let mut source = ScriptedPointerSource::new(
        tour,
        fixed["rate"].as_u64().unwrap() as u32,
        PointerPacing::Fixed { origin: f(&fixed["origin"]), count: fixed["count"].as_u64().unwrap() as u32 },
    );
    source.start(area, Arc::new(move |r| seen.lock().unwrap().push(r)));
    source.stop();
    let readings = readings.lock().unwrap();
    let expected = fixed["readings"].as_array().unwrap();
    assert_eq!(readings.len(), expected.len());
    for (r, e) in readings.iter().zip(expected) {
        assert!((r.time - f(&e[0])).abs() < 1e-9 && (r.x - f(&e[1])).abs() < 1e-9 && (r.y - f(&e[2])).abs() < 1e-9, "{r:?} {e:?}");
    }
    let s = samples(&fixture["position"]["samples"]);
    for p in fixture["position"]["at"].as_array().unwrap() {
        let (x, y) = pointer_position(&s, f(&p[0])).unwrap();
        assert!((x - f(&p[1])).abs() < 1e-12 && (y - f(&p[2])).abs() < 1e-12, "t={}", f(&p[0]));
    }
}

/// 640 × 360 points at the display's top-left corner (global points, y up), one pixel a point.
const AREA: Rect = Rect::new(0.0, 360.0, 640.0, 360.0);

fn decode(path: &Path) -> Vec<(i64, BgraFrame)> {
    let mut frames = vec![];
    media::read_video(path, &mut |t, f| frames.push((t, f.clone()))).expect("decoded");
    frames
}

fn unsupported(e: &RecordingError) -> bool {
    if matches!(e, RecordingError::Writer(m) if m == "unsupported") {
        eprintln!("SKIPPED: no system H.264 encoder here");
        return true;
    }
    false
}

#[test]
fn a_project_writes_the_camera_to_its_own_file_and_keeps_the_pointer_as_a_track() {
    let dir = tempfile::tempdir().unwrap();
    let (video, camera_file) = (dir.path().join("screen.mp4"), dir.path().join("camera.mp4"));
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let source = SyntheticFrameSource::new(
        DISPLAY_FRAME,
        1.0,
        Some(AREA),
        RecordingOptions { fps: 30, ..RecordingOptions::default() },
        Pacing::Manual(screen.clone()),
    );
    let look = CameraLook::new(CameraBubble::default());
    let cam = SyntheticCameraSource::new(320, 180, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    let pointer = ScriptedPointerSource::new(PointerScript::tour(), 120, PointerPacing::Fixed { origin: 0.0, count: 240 });
    let mut rec = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &video, 0.2)
        .with_camera(CameraRecording::new(Box::new(cam), look).output(&camera_file))
        .with_pointer(Box::new(pointer));
    if let Err(e) = rec.start(Arc::new(|e| panic!("the synthetic source failed: {e}"))) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    assert!(!rec.camera_in_picture(), "a project keeps the camera out of the picture");
    assert_eq!(rec.pointer_kind(), "scripted");
    screen.advance(5); // before the camera's first picture: blank camera frames
    camera.advance(1);
    screen.advance(25);
    rec.pause();
    screen.advance(10); // left out of both files
    rec.resume();
    screen.advance(15);
    let report = rec.stop().expect("recorded");
    assert_eq!(report.video.frames_written, 45);
    let cam = report.camera.clone().expect("the camera's report");
    assert_eq!(cam.file.as_deref(), Some(camera_file.as_path()));
    assert_eq!(cam.pictures, 1);

    // The screen carries no bubble; the camera's file has a frame for every screen frame, at the
    // same times, blank before the camera's first picture.
    let screens = decode(&video);
    let cameras = decode(&camera_file);
    assert_eq!(screens.len(), 45);
    assert_eq!(cameras.len(), 45);
    for ((ts, _), (tc, _)) in screens.iter().zip(&cameras) {
        assert!((ts - tc).abs() < 2_000_000, "same timeline: {ts} vs {tc}");
    }
    assert_eq!((cameras[0].1.width, cameras[0].1.height), (320, 180));
    let marker = |f: &BgraFrame| {
        let p = f.pixel(80 + 9, 72 + 18);
        (0..3).all(|i| (i32::from(p[i]) - i32::from(MARKER[i])).abs() <= 40)
    };
    assert!(cameras[..5].iter().all(|(_, f)| f.pixel(160, 90)[..3].iter().all(|c| *c < 24)), "blank before the first picture");
    assert!(cameras[5..].iter().all(|(_, f)| marker(f)), "the camera's picture from then on");

    // The pointer track: on the video's timeline, the paused stretch taken out, in area points.
    // It runs to the first kept reading at or after the end, which a still pointer can leave well
    // past it (Swift `PointerTrackBuilder.samples`).
    assert!(!report.pointer.is_empty());
    assert_eq!(report.pointer[0].t, 0.0);
    let inside = |s: &PointerSample| s.t >= 0.0 && (0.0..=640.0).contains(&s.x) && (0.0..=360.0).contains(&s.y);
    assert!(report.pointer.iter().all(inside), "{:?}", report.pointer.iter().find(|s| !inside(s)));
    assert!(report.pointer.windows(2).all(|w| w[0].t <= w[1].t));
    assert!(report.pointer.iter().filter(|s| s.t > report.video.duration).count() <= 1);
    assert_eq!(report.video.pauses.len(), 1);

    let project = report.project();
    assert_eq!(project.source.video, "screen.mp4");
    assert_eq!(project.source.camera.as_deref(), Some("camera.mp4"));
    assert_eq!((project.source.pixel_width, project.source.pixel_height, project.source.fps), (640, 360, 30));
    assert_eq!((project.source.point_width, project.source.point_height), (640.0, 360.0));
    assert!((project.source.duration - 1.5).abs() < 1e-6, "45 frames at 30 fps: {}", project.source.duration);
    assert_eq!(project.events.pointer, report.pointer);
}

#[test]
fn a_cancelled_project_leaves_no_camera_file() {
    let dir = tempfile::tempdir().unwrap();
    let (video, camera_file) = (dir.path().join("screen.mp4"), dir.path().join("camera.mp4"));
    let screen = Manual::default();
    let source = SyntheticFrameSource::new(
        DISPLAY_FRAME,
        1.0,
        Some(AREA),
        RecordingOptions { fps: 30, ..RecordingOptions::default() },
        Pacing::Manual(screen.clone()),
    );
    let cam = SyntheticCameraSource::new(320, 180, CameraPacing::Manual { origin_ns: 0, handle: CameraManual::default() });
    let mut rec = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &video, 0.2)
        .with_camera(CameraRecording::new(Box::new(cam), CameraLook::new(CameraBubble::default())).output(&camera_file));
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    screen.advance(10);
    rec.cancel();
    assert!(!video.exists() && !camera_file.exists());
}
