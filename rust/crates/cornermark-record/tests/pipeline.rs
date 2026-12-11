//! The pipeline end to end over the synthetic source: known frames go through the system's own
//! H.264 encoder into an MP4, which the system's decoder then reads back. Nothing here touches the
//! screen or asks for a permission.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use cornermark_core::geometry::Rect;
use cornermark_platform::media::{self, BgraFrame, MediaError};
use cornermark_record::synthetic::{self, DISPLAY_FRAME, Pacing, SyntheticFrameSource};
use cornermark_record::{RecordingError, RecordingOptions, Recorder, RecordingReport, SystemEncoders};

fn options(fps: u32) -> RecordingOptions {
    RecordingOptions { fps, ..RecordingOptions::default() }
}

fn record(path: &Path, area: Option<Rect>, fps: u32, pacing: Pacing) -> Result<RecordingReport, RecordingError> {
    let source = SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, area, options(fps), pacing);
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), path, 0.2);
    recorder.start(Arc::new(|e| panic!("the synthetic source failed: {e}")))?;
    recorder.stop()
}

struct Decoded {
    info: media::VideoInfo,
    numbers: Vec<Option<u32>>,
    first: Option<BgraFrame>,
}

fn decode(path: &Path) -> Result<Decoded, MediaError> {
    let mut numbers = Vec::new();
    let mut first = None;
    let info = media::read_video(path, &mut |_, frame| {
        numbers.push(synthetic::frame_number(frame));
        first.get_or_insert_with(|| frame.clone());
    })?;
    Ok(Decoded { info, numbers, first })
}

/// Skips (with a note) where this system has no encoder, which no supported system lacks.
fn available(result: &Result<RecordingReport, RecordingError>) -> bool {
    if let Err(RecordingError::Writer(m)) = result
        && m == "unsupported"
    {
        eprintln!("SKIPPED: no system H.264 encoder here");
        return false;
    }
    true
}

fn close(a: [u8; 4], b: [u8; 3], tolerance: i32) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= tolerance)
}

#[test]
fn an_area_recording_decodes_to_the_expected_duration_and_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("area.mp4");
    // 640 × 360 points at (100, 200) in global points (y up) on the 1280 × 720 synthetic display.
    let area = Rect::new(100.0, 200.0, 640.0, 360.0);
    let result = record(&path, Some(area), 30, Pacing::scripted(90));
    if !available(&result) {
        return;
    }
    let report = result.expect("recorded");
    assert_eq!((report.video.format.width, report.video.format.height), (640, 360));
    assert_eq!(report.video.frames_written, 90);
    assert_eq!(report.video.frames_dropped, 0);
    assert!((report.video.duration - 89.0 / 30.0).abs() < 1e-6, "first to last frame: {}", report.video.duration);
    assert_eq!(report.area, area);

    let d = decode(&path).expect("decoded");
    assert_eq!((d.info.width, d.info.height), (640, 360));
    assert_eq!(d.numbers, (0..90).map(Some).collect::<Vec<_>>(), "every frame, in order, none repeated");
    for (i, t) in d.info.frame_times_ns.iter().enumerate() {
        let expected = i as i64 * 1_000_000_000 / 30;
        assert!((t - expected).abs() <= 2_000_000, "frame {i} at {t} ns, expected {expected}");
    }
    assert!((d.info.duration_ns - 3_000_000_000).abs() <= 34_000_000, "the video lasts 3 s: {} ns", d.info.duration_ns);
    // The picture is the area, not the whole display: its top-left pixel shows display point
    // (100, 720 − 560 = 160) in top-left coordinates.
    let first = d.first.unwrap();
    let corner = first.pixel(4, 4);
    let expected = synthetic::scene_colour(104.5, 164.5, (1280.0, 720.0));
    assert!(close(corner, expected, 12), "top-left {corner:?}, expected about {expected:?}");
    let far = first.pixel(635, 355);
    let expected = synthetic::scene_colour(735.5, 515.5, (1280.0, 720.0));
    assert!(close(far, expected, 12), "bottom-right {far:?}, expected about {expected:?}");
}

#[test]
fn frames_the_source_skipped_leave_holes_and_count_as_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("holes.mp4");
    let pacing = Pacing::Scripted { frames: 30, skipping: BTreeSet::from([10, 11, 20]), origin_ns: 5_000_000_000 };
    let result = record(&path, None, 30, pacing);
    if !available(&result) {
        return;
    }
    let report = result.unwrap();
    assert_eq!((report.video.format.width, report.video.format.height), (1280, 720));
    assert_eq!(report.video.frames_written, 27);
    assert_eq!(report.video.frames_dropped, 3);
    assert!((report.video.first_frame_time - 5.0).abs() < 1e-6);
    let d = decode(&path).unwrap();
    let expected: Vec<Option<u32>> = (0..30).filter(|i| ![10, 11, 20].contains(i)).map(Some).collect();
    assert_eq!(d.numbers, expected);
    // Frame 12 keeps its place on the timeline: 12/30 s after the first.
    let t12 = d.info.frame_times_ns[10];
    assert!((t12 - 400_000_000).abs() <= 2_000_000, "frame 12 at {t12} ns");
}

#[test]
fn a_real_time_source_is_recorded_until_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.mp4");
    let source = SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, Some(Rect::new(0.0, 0.0, 320.0, 240.0)), options(30), Pacing::Realtime);
    let delivered = source.delivered();
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &path, 0.2);
    let started = recorder.start(Arc::new(|_| {}));
    if let Err(RecordingError::Writer(m)) = &started
        && m == "unsupported"
    {
        return eprintln!("SKIPPED: no system H.264 encoder here");
    }
    started.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let report = recorder.stop().unwrap();
    let sent = delivered.load(std::sync::atomic::Ordering::SeqCst) as usize;
    assert!(sent >= 10, "the source delivered {sent} frames in 0.7 s");
    assert!(report.video.frames_written <= sent && report.video.frames_written + 2 >= sent, "{} of {sent}", report.video.frames_written);
    let d = decode(&path).unwrap();
    assert_eq!(d.numbers.len(), report.video.frames_written);
    // Numbers rise; a frame the encoder was not ready for may be missing, none repeats.
    assert!(d.numbers.windows(2).all(|w| w[0] < w[1]), "{:?}", d.numbers);
}

#[test]
fn stopping_before_any_frame_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.mp4");
    let result = record(&path, None, 30, Pacing::scripted(0));
    if !available(&result) {
        return;
    }
    assert_eq!(result.unwrap_err(), RecordingError::NoFrames);
    assert!(!path.exists());
}

#[test]
fn an_area_off_the_display_does_not_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("off.mp4");
    let result = record(&path, Some(Rect::new(5000.0, 0.0, 100.0, 100.0)), 30, Pacing::scripted(3));
    assert!(matches!(result, Err(RecordingError::Source(_))), "{result:?}");
    assert!(!path.exists());
}
