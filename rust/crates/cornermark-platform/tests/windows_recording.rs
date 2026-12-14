//! Recording on real Windows (W3, CI's Windows job): the screen stream of a window the test opens
//! itself (the agent rules allow no display), the MP4 writer with and without fragments, and the
//! recovery of a fragmented file cut off while it was written. No camera, microphone or loopback
//! is opened here.
#![cfg(windows)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_platform::screen::ScreenError;
use cornermark_platform::screen::test_window::{COLOURS, TestWindow};
use cornermark_platform::stream::{self, Filter, Stream, StreamConfig, StreamTarget};

const TITLE: &str = "Cornermark recording test window";

fn open() -> TestWindow {
    let window = TestWindow::open(TITLE, 160, 160, 400, 300).expect("the test window opens");
    std::thread::sleep(Duration::from_millis(300));
    window
}

/// BGRA at a fraction of the picture, as RGB.
fn rgb(frame: &BgraFrame, x: u32, y: u32) -> [u8; 3] {
    let p = frame.pixel(x * frame.width / 100, y * frame.height / 100);
    [p[2], p[1], p[0]]
}

/// The four quadrant centres of the client area, below the title bar.
fn has_the_colours(frame: &BgraFrame) -> Result<(), String> {
    let samples = [rgb(frame, 25, 45), rgb(frame, 75, 45), rgb(frame, 25, 85), rgb(frame, 75, 85)];
    for (got, want) in samples.iter().zip(COLOURS) {
        if (0..3).any(|c| got[c].abs_diff(want[c]) > 12) {
            return Err(format!("got {samples:?}, want {COLOURS:?}"));
        }
    }
    Ok(())
}

type Frames = Arc<Mutex<Vec<(Pixels, i64)>>>;
type Stops = Arc<Mutex<Vec<String>>>;
/// What a stream handed over, at what size, and why it ended (if it did).
type Filmed = (StreamConfig, Vec<(Pixels, i64)>, Stops);

/// Streams the window for `seconds` at its own pixel size; `None` where Graphics Capture is missing.
fn film(window: &TestWindow, seconds: f64) -> Option<Filmed> {
    let g = stream::window_geometry(window.id).expect("the window's geometry");
    let even = |v: f64| ((v * g.scale).round() as u32) & !1;
    let config = StreamConfig { width: even(g.frame[2]), height: even(g.frame[3]), fps: 30, shows_cursor: false };
    let frames: Frames = Arc::default();
    let stops = Arc::new(Mutex::new(Vec::new()));
    let (keep, ended) = (frames.clone(), stops.clone());
    let started = Stream::start(
        StreamTarget::Window(window.id),
        config,
        &Filter::default(),
        Box::new(move |pixels, time| keep.lock().unwrap().push((pixels, time))),
        Box::new(move |why| ended.lock().unwrap().push(why)),
    );
    let s = match started {
        Ok(s) => s,
        Err(ScreenError::Unsupported) => {
            eprintln!("SKIPPED: Windows.Graphics.Capture is not supported here");
            return None;
        }
        Err(e) => panic!("the stream did not start: {e:?}"),
    };
    std::thread::sleep(Duration::from_secs_f64(seconds));
    s.stop();
    let got = std::mem::take(&mut *frames.lock().unwrap());
    // After `stop` returns, nothing more arrives.
    std::thread::sleep(Duration::from_millis(200));
    assert!(frames.lock().unwrap().is_empty(), "a frame arrived after stop");
    Some((config, got, stops))
}

#[test]
fn a_window_stream_delivers_its_pictures_at_the_asked_size_on_the_host_clock() {
    let window = open();
    let before = cornermark_platform::audio::host_clock_ns();
    let Some((config, frames, stops)) = film(&window, 1.0) else { return };
    let after = cornermark_platform::audio::host_clock_ns();
    assert!(!frames.is_empty(), "the window was composed at least once");
    assert!(stops.lock().unwrap().is_empty(), "{:?}", stops.lock().unwrap());
    for pair in frames.windows(2) {
        assert!(pair[1].1 - pair[0].1 >= 30_000_000, "frames are paced for 30 fps: {} ns apart", pair[1].1 - pair[0].1);
    }
    for (pixels, time) in &frames {
        assert_eq!(pixels.size(), (config.width, config.height));
        assert!(*time > before - 1_000_000_000 && *time < after, "{time} on the host clock ({before}…{after})");
    }
    let first = frames[0].0.to_bgra();
    has_the_colours(&first).unwrap();
}

#[test]
fn a_window_stream_scaled_to_half_keeps_the_window_s_picture() {
    let window = open();
    let g = stream::window_geometry(window.id).unwrap();
    let half = |v: f64| (((v * g.scale) / 2.0).round() as u32) & !1;
    let config = StreamConfig { width: half(g.frame[2]), height: half(g.frame[3]), fps: 30, shows_cursor: false };
    let frames: Frames = Arc::default();
    let keep = frames.clone();
    let s = match Stream::start(
        StreamTarget::Window(window.id),
        config,
        &Filter::default(),
        Box::new(move |pixels, time| keep.lock().unwrap().push((pixels, time))),
        Box::new(|_| {}),
    ) {
        Ok(s) => s,
        Err(ScreenError::Unsupported) => return eprintln!("SKIPPED: Windows.Graphics.Capture is not supported here"),
        Err(e) => panic!("{e:?}"),
    };
    std::thread::sleep(Duration::from_millis(800));
    s.stop();
    let frames = frames.lock().unwrap();
    let (pixels, _) = frames.first().expect("a frame");
    assert_eq!(pixels.size(), (config.width, config.height));
    has_the_colours(&pixels.to_bgra()).unwrap();
}

#[test]
fn a_window_closing_ends_its_stream() {
    let window = open();
    let id = window.id;
    let stops = Arc::new(Mutex::new(Vec::new()));
    let ended = stops.clone();
    let config = StreamConfig { width: 200, height: 150, fps: 30, shows_cursor: false };
    let s = match Stream::start(
        StreamTarget::Window(id),
        config,
        &Filter::default(),
        Box::new(|_, _| {}),
        Box::new(move |why| ended.lock().unwrap().push(why)),
    ) {
        Ok(s) => s,
        Err(ScreenError::Unsupported) => return eprintln!("SKIPPED: Windows.Graphics.Capture is not supported here"),
        Err(e) => panic!("{e:?}"),
    };
    drop(window);
    let start = Instant::now();
    while stops.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(stops.lock().unwrap().len(), 1, "told once that it ended");
    s.stop();
    assert!(stream::window_geometry(id).is_err());
}

#[test]
fn streamed_frames_become_an_mp4_that_decodes_to_the_window() {
    let window = open();
    let Some((config, frames, _)) = film(&window, 1.0) else { return };
    let dir = tempfile_dir("stream-mp4");
    let path = dir.join("window.mp4");
    let settings = VideoSettings {
        width: config.width,
        height: config.height,
        fps: 30,
        bit_rate: 4_000_000,
        real_time: true,
        fragment_seconds: Some(1.0),
    };
    let mut writer = Mp4Writer::create(&path, &settings).expect("the writer");
    let origin = frames[0].1;
    // A still window is composed once: hold its picture for a second, as the recorder's
    // timeline would show it.
    let mut last = 0;
    for (pixels, time) in &frames {
        last = time - origin;
        writer.append(pixels, last).expect("appended");
    }
    for i in 1..=30i64 {
        let t = last + i * 1_000_000_000 / 30;
        writer.append(&frames.last().unwrap().0, t).expect("appended");
        last = t;
    }
    writer.finish(last + 1_000_000_000 / 30).expect("finished");
    let mut decoded = Vec::new();
    let info = media::read_video(&path, &mut |_, f| decoded.push(f.clone())).expect("decodes");
    assert_eq!((info.width, info.height), (config.width, config.height));
    assert!(info.duration_ns > 900_000_000, "{info:?}");
    has_the_colours(&decoded[0]).unwrap();
    has_the_colours(decoded.last().unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

fn tempfile_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-w3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shade(i: u32, w: u32, h: u32) -> Pixels {
    let v = (i * 3 % 250) as u8;
    Pixels::Bgra(BgraFrame::packed(w, h, vec![v; (w * h * 4) as usize]))
}

#[test]
fn a_fragmented_recording_finishes_into_a_file_every_reader_knows_the_length_of() {
    let dir = tempfile_dir("fragmented");
    let path = dir.join("film.mp4");
    let settings = VideoSettings { width: 160, height: 120, fps: 30, bit_rate: 1_000_000, real_time: false, fragment_seconds: Some(1.0) };
    let mut writer = Mp4Writer::create(&path, &settings).unwrap();
    for i in 0..90 {
        writer.append(&shade(i, 160, 120), i64::from(i) * 1_000_000_000 / 30).unwrap();
    }
    writer.finish(3_000_000_000).unwrap();
    let info = media::video_info(&path).expect("it opens");
    assert!((info.duration_ns - 3_000_000_000).abs() < 50_000_000, "{info:?}");
    let all = media::read_video(&path, &mut |_, _| {}).unwrap();
    assert_eq!(all.frame_times_ns.len(), 90);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fragmented_recording_cut_off_keeps_its_whole_fragments() {
    let dir = tempfile_dir("cut");
    let path = dir.join("film.mp4");
    let settings = VideoSettings { width: 160, height: 120, fps: 30, bit_rate: 1_000_000, real_time: false, fragment_seconds: Some(1.0) };
    let mut writer = Mp4Writer::create(&path, &settings).unwrap();
    for i in 0..75 {
        writer.append(&shade(i, 160, 120), i64::from(i) * 1_000_000_000 / 30).unwrap();
    }
    // What reached the disk while the app ran is all a crash leaves.
    std::thread::sleep(Duration::from_millis(500));
    let cut = dir.join("cut.mp4");
    let copied = std::fs::copy(&path, &cut);
    writer.finish(2_500_000_000).unwrap();
    if let Err(e) = copied {
        // A crash leaves no open handle; only a test running beside the writer meets one.
        return eprintln!("NOTE: the file being written cannot be read beside the writer ({e}); nothing to check");
    }
    let mut file = std::fs::File::open(&cut).unwrap();
    let found = cornermark_platform::windows_record::fragments(&mut file).unwrap();
    drop(file);
    eprintln!("cut-off file: {found:?}");
    assert!(found.has_moov && found.fragments >= 1, "Media Foundation wrote fragments while recording: {found:?}");
    let out = dir.join("recovered.mp4");
    media::remux(&cut, &out).expect("recovered");
    let info = media::read_video(&out, &mut |_, _| {}).expect("the recovered file plays");
    let seconds = info.frame_times_ns.len() as f64 / 30.0;
    assert!((0.9..=2.5).contains(&seconds), "its whole fragments: {seconds} s");
    let _ = std::fs::remove_dir_all(dir);
}
