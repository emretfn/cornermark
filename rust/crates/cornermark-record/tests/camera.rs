//! The camera drawn into a recording, end to end: the synthetic screen and the synthetic camera go
//! through the recorder and the system's H.264 encoder, and the decoded file shows the bubble where
//! `CameraLayout` puts it, mirrored. Nothing here opens a camera or asks for a permission.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use cornermark_core::camera::{CameraBubble, CameraShape, CameraSpan};
use cornermark_core::geometry::Rect;
use cornermark_core::grid_position::GridPosition;
use cornermark_platform::media::{self, BgraFrame};
use cornermark_record::camera::{
    CameraLook, CameraManual, CameraPacing, CameraRecording, CameraSink, CameraSource, CameraUnavailable, MARKER, SyntheticCameraSource,
    spans_on_video, synthetic_picture,
};
use cornermark_record::synthetic::{self, DISPLAY_FRAME, Manual, Pacing, SyntheticFrameSource};
use cornermark_record::writer::RecordingPause;
use cornermark_record::{Recorder, RecordingError, RecordingOptions, SystemEncoders};

/// 640 × 360 points at the display's top-left corner (global points, y up), one pixel a point.
const AREA: Rect = Rect::new(0.0, 360.0, 640.0, 360.0);

fn recorder(path: &Path, pacing: Pacing, camera: Option<CameraRecording>) -> Recorder {
    let source =
        SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, Some(AREA), RecordingOptions { fps: 30, ..RecordingOptions::default() }, pacing);
    let r = Recorder::new(Box::new(source), Arc::new(SystemEncoders), path, 0.2);
    match camera {
        Some(c) => r.with_camera(c),
        None => r,
    }
}

fn decode(path: &Path) -> Vec<BgraFrame> {
    let mut frames = vec![];
    media::read_video(path, &mut |_, f| frames.push(f.clone())).expect("decoded");
    frames
}

fn near(p: [u8; 4], bgr: [u8; 3], tolerance: i32) -> bool {
    (0..3).all(|i| (i32::from(p[i]) - i32::from(bgr[i])).abs() <= tolerance)
}

/// Skips (with a note) where this system has no encoder, which no supported system lacks.
fn unsupported(e: &RecordingError) -> bool {
    if matches!(e, RecordingError::Writer(m) if m == "unsupported") {
        eprintln!("SKIPPED: no system H.264 encoder here");
        return true;
    }
    false
}

#[test]
fn the_synthetic_camera_is_drawn_into_every_frame_as_a_mirrored_bubble() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("camera.mp4");
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let look = CameraLook::new(CameraBubble::default());
    let source = SyntheticCameraSource::new(640, 360, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    let mut rec = recorder(&path, Pacing::Manual(screen.clone()), Some(CameraRecording::new(Box::new(source), look)));
    if let Err(e) = rec.start(Arc::new(|e| panic!("the synthetic source failed: {e}"))) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    assert!(rec.camera_in_picture());
    assert_eq!(rec.camera_kind(), "scripted");
    screen.advance(1); // before any camera picture: no bubble yet
    camera.advance(1);
    screen.advance(29);
    let report = rec.stop().expect("recorded");
    assert_eq!(report.video.frames_written, 30);
    let cam = report.camera.expect("the camera's report");
    assert_eq!((cam.pictures, cam.filled), (1, 0));
    assert_eq!(cam.bubble, CameraBubble::default());

    let frames = decode(&path);
    assert_eq!(frames.len(), 30);
    // CameraLayout: a medium circle in the bottom-left cell of 640 × 360 is (14, 238, 108, 108).
    // The 640 × 360 camera fills it 192 wide; its marker (x 25–31%) lands at x ≈ 20…31, and
    // mirrored at x ≈ 105…116, half-way down the bubble (y ≈ 292).
    let (left, right) = ((25, 292), (110, 292));
    assert!(!near(frames[0].pixel(right.0, right.1), MARKER, 40), "no camera picture yet");
    for (i, f) in frames.iter().enumerate().skip(1) {
        assert!(near(f.pixel(right.0, right.1), MARKER, 40), "frame {i}: mirrored marker on the right {:?}", f.pixel(right.0, right.1));
        assert!(!near(f.pixel(left.0, left.1), MARKER, 40), "frame {i}: no marker on the left");
        assert!(
            near(f.pixel(4, 300), synthetic::scene_colour(4.5, 300.5, (1280.0, 720.0)), 24),
            "frame {i}: the screen outside the bubble"
        );
        assert_eq!(synthetic::frame_number(f), Some(i as u32), "the band above the bubble still reads");
    }
}

#[test]
fn an_unmirrored_square_bubble_in_the_top_right_corner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("square.mp4");
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let bubble =
        CameraBubble { shape: CameraShape::Square, position: GridPosition::TopRight, is_mirrored: false, ..CameraBubble::default() };
    let source = SyntheticCameraSource::new(640, 360, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    let mut rec = recorder(&path, Pacing::Manual(screen.clone()), Some(CameraRecording::new(Box::new(source), CameraLook::new(bubble))));
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    camera.advance(1);
    screen.advance(5);
    rec.stop().expect("recorded");
    let f = decode(&path).pop().unwrap();
    // A medium square at the top right: (518, 14, 108, 108); the marker unmirrored near x ≈ 524…535.
    assert!(near(f.pixel(530, 68), MARKER, 40), "{:?}", f.pixel(530, 68));
    assert!(!near(f.pixel(612, 68), MARKER, 40));
}

#[test]
fn a_still_screen_still_shows_a_moving_camera() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("still.mp4");
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let source = SyntheticCameraSource::new(320, 180, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    let mut rec = recorder(
        &path,
        Pacing::Manual(screen.clone()),
        Some(CameraRecording::new(Box::new(source), CameraLook::new(CameraBubble::default()))),
    );
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    camera.advance(1); // t = 0
    screen.advance(10); // t = 0 … 0.3
    // Camera pictures at 1/30 … 20/30 s: those more than 0.1 s after the last screen picture
    // (from 13/30 s on) make frames of their own.
    camera.advance(20);
    let report = rec.stop().expect("recorded");
    let cam = report.camera.unwrap();
    assert_eq!((cam.pictures, cam.filled), (21, 8));
    assert_eq!(report.video.frames_written, 18);
    assert_eq!(rec.camera_frames(), 18);
}

#[test]
fn full_screen_spans_land_on_the_video_timeline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("full.mp4");
    let (screen, camera) = (Manual::default(), CameraManual::default());
    let look = CameraLook::new(CameraBubble::default());
    let source = SyntheticCameraSource::new(320, 180, CameraPacing::Manual { origin_ns: 0, handle: camera.clone() });
    let mut rec = recorder(&path, Pacing::Manual(screen.clone()), Some(CameraRecording::new(Box::new(source), look.clone())));
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    camera.advance(1);
    look.set_full_screen(true, 0.1);
    assert!(look.is_full_screen());
    screen.advance(30);
    look.set_full_screen(false, 0.5);
    look.update(|b| b.position = GridPosition::TopLeft);
    let report = rec.stop().expect("recorded");
    let bubble = report.camera.unwrap().bubble;
    assert_eq!(bubble.full_screen, [CameraSpan { from: 0.1, to: 0.5 }]);
    assert_eq!(bubble.position, GridPosition::TopLeft);
    let frames = decode(&path);
    // At 0.4 s + the transition the camera fills the picture: the screen's gradient is gone.
    let full = &frames[13];
    assert!(!near(full.pixel(600, 20), synthetic::scene_colour(600.5, 20.5, (1280.0, 720.0)), 24), "{:?}", full.pixel(600, 20));
    assert!(near(frames[0].pixel(600, 20), synthetic::scene_colour(600.5, 20.5, (1280.0, 720.0)), 24));
}

struct Refused;

impl CameraSource for Refused {
    fn pixel_size(&self) -> (u32, u32) {
        (640, 360)
    }
    fn start(&mut self, _: CameraSink) -> Result<(), CameraUnavailable> {
        Err(CameraUnavailable::NotPermitted)
    }
    fn stop(&mut self) {
        panic!("a camera that never started is not stopped");
    }
    fn kind(&self) -> &'static str {
        "live"
    }
}

#[test]
fn a_camera_that_cannot_start_leaves_a_recording_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("refused.mp4");
    let screen = Manual::default();
    let mut rec = recorder(
        &path,
        Pacing::Manual(screen.clone()),
        Some(CameraRecording::new(Box::new(Refused), CameraLook::new(CameraBubble::default()))),
    );
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    assert_eq!(rec.camera_failure(), Some(&CameraUnavailable::NotPermitted));
    assert_eq!(rec.camera_failure().unwrap().to_string(), "notPermitted");
    assert!(!rec.camera_in_picture());
    screen.advance(3);
    let report = rec.stop().expect("recorded");
    assert_eq!(report.video.frames_written, 3);
    assert!(report.camera.is_none());
}

#[test]
fn a_realtime_camera_over_a_realtime_screen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("realtime.mp4");
    let source = SyntheticCameraSource::new(320, 180, CameraPacing::Realtime);
    let delivered = source.delivered();
    let seen = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let s = seen.clone();
    let camera = CameraRecording::new(Box::new(source), CameraLook::new(CameraBubble::default())).preview(Arc::new(move |p| {
        assert_eq!((p.width, p.height), (320, 180));
        s.fetch_add(1, Ordering::SeqCst);
    }));
    let mut rec = recorder(&path, Pacing::Realtime, Some(camera));
    if let Err(e) = rec.start(Arc::new(|_| {})) {
        assert!(unsupported(&e), "{e}");
        return;
    }
    std::thread::sleep(Duration::from_millis(700));
    let report = rec.stop().expect("recorded");
    let cam = report.camera.unwrap();
    assert!(cam.pictures >= 10, "{cam:?}");
    assert_eq!(cam.pictures, delivered.load(Ordering::SeqCst));
    assert_eq!(seen.load(Ordering::SeqCst), cam.pictures, "the preview saw every picture");
    let delivered_then = delivered.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(delivered.load(Ordering::SeqCst), delivered_then, "nothing after stop");
}

#[test]
fn the_synthetic_picture_moves_and_marks_its_left_edge() {
    let (a, b) = (synthetic_picture(640, 360, 0.0), synthetic_picture(640, 360, 0.75));
    assert_ne!(a.data, b.data, "the picture moves");
    assert!(near(a.pixel(170, 180), MARKER, 0), "the marker, left of centre");
    assert!(!near(a.pixel(470, 180), MARKER, 40));
}

#[test]
fn spans_move_onto_the_video_and_skip_pauses() {
    let pauses = [RecordingPause { from: 2.0, to: 3.0 }];
    let spans = [
        CameraSpan { from: 10.5, to: 11.5 },          // 0.5 … 1.5 after the first frame at 10
        CameraSpan { from: 11.75, to: 12.5 },         // ends inside the pause: at its start
        CameraSpan { from: 12.2, to: 12.8 },          // all inside the pause: dropped
        CameraSpan { from: 13.5, to: f64::INFINITY }, // open: to the end
        CameraSpan { from: 9.0, to: 9.5 },            // before the first frame: dropped
    ];
    let got = spans_on_video(&spans, 10.0, 5.0, &pauses);
    assert_eq!(got, [CameraSpan { from: 0.5, to: 1.5 }, CameraSpan { from: 1.75, to: 2.0 }, CameraSpan { from: 2.5, to: 4.0 }]);
}
