//! The live source on real Windows (W3, CI's Windows job): the recorder films a window the test
//! opens itself through Windows.Graphics.Capture into an MP4 the system decodes back. No display,
//! camera, microphone or loopback is recorded, and no input hook starts.
#![cfg(windows)]

use std::sync::Arc;
use std::time::Duration;

use cornermark_platform::media;
use cornermark_platform::screen::test_window::{COLOURS, TestWindow};
use cornermark_record::screen::{RecordingTarget, ScreenFrameSource};
use cornermark_record::{Recorder, RecordingError, RecordingOptions, SystemEncoders};

#[test]
fn a_window_recording_is_an_mp4_of_that_window() {
    let window = TestWindow::open("Cornermark recorder test window", 200, 180, 400, 300).expect("the test window opens");
    std::thread::sleep(Duration::from_millis(300));
    let dir = std::env::temp_dir().join(format!("cornermark-w3-recorder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("window.mp4");
    let options = RecordingOptions { fps: 30, ..RecordingOptions::default() };
    let source = ScreenFrameSource::new(RecordingTarget::Window(window.id), options);
    let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &path, 0.2);
    let format = recorder.prepare().expect("the window's format");
    match recorder.start(Arc::new(|e| panic!("the stream failed: {e}"))) {
        Ok(()) => {}
        Err(RecordingError::Source(m)) if m.contains("not available") => {
            return eprintln!("SKIPPED: Windows.Graphics.Capture is not supported here");
        }
        Err(e) => panic!("did not start: {e:?}"),
    }
    std::thread::sleep(Duration::from_millis(1500));
    let report = recorder.stop().expect("recorded");
    assert!(report.video.frames_written >= 1, "{:?}", report.video);
    assert_eq!((report.video.format.width, report.video.format.height), (format.width, format.height));
    let mut first = None;
    let info = media::read_video(&path, &mut |_, f| {
        first.get_or_insert_with(|| f.clone());
    })
    .expect("the MP4 decodes");
    assert_eq!((info.width, info.height), (format.width, format.height));
    let frame = first.expect("a picture");
    let at = |x: u32, y: u32| {
        let p = frame.pixel(x * frame.width / 100, y * frame.height / 100);
        [p[2], p[1], p[0]]
    };
    let samples = [at(25, 45), at(75, 45), at(25, 85), at(75, 85)];
    for (got, want) in samples.iter().zip(COLOURS) {
        assert!((0..3).all(|c| got[c].abs_diff(want[c]) <= 12), "got {samples:?}, want {COLOURS:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
