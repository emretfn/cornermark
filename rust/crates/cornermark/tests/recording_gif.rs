//! GIF output (R6): a GIF recording leaves one GIF and no video, a GIF that cannot be made keeps
//! the video, and Convert to GIF (the Quick Access card, History) lists the GIF as its own
//! recording. Films the synthetic display only; no real display, input or permission is touched.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::dispatch::Outcome;
use cornermark::hud::Hud;
use cornermark::recording::gif::{self, Convert, Finished, Gifs};
use cornermark::recording::{self, Phase, Recordings, Saved, Services};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::{RecordingStyle, RecordingTarget};
use cornermark_core::capture_store::{CaptureRecord, RecordedVideo, VideoFormat};
use cornermark_core::document::{CaptureKind, Uuid};
use cornermark_core::geometry::{Rect, Size};
use cornermark_platform::media::{BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_record::SystemEncoders;
use cornermark_record::gif::{GifError, GifReport};
use cornermark_record::synthetic;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-gif-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn store() -> SharedStore {
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = 0;
        v.recording.fps = 30;
        v.recording.show_quick_access = false;
    });
    store
}

type Log<T> = Arc<Mutex<Vec<T>>>;

fn controller(dir: &Path) -> (Recordings, Log<Hud>, Log<Saved>) {
    let folder = dir.join("Desktop");
    let huds: Log<Hud> = Arc::default();
    let notices = huds.clone();
    let services = Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(|| true),
        ask_permission: Arc::new(|| {}),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(100),
        notice: Arc::new(move |h| notices.lock().unwrap().push(h)),
        audio: recording::audio::AudioServices::scripted(),
        input: recording::input::InputServices::scripted(),
    };
    let recordings = Recordings::new(store(), services);
    let saved: Log<Saved> = Arc::default();
    let got = saved.clone();
    recordings.on_saved(Arc::new(move |s| got.lock().unwrap().push(s.clone())));
    (recordings, huds, saved)
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    out.sort();
    out
}

/// A short video of flat grey frames; false where this system has no H.264 encoder.
fn write_video(path: &Path) -> bool {
    let settings = VideoSettings { width: 64, height: 48, fps: 10, bit_rate: 200_000, real_time: false, fragment_seconds: None };
    let Ok(mut writer) = Mp4Writer::create(path, &settings) else {
        eprintln!("SKIPPED: no system H.264 encoder here");
        return false;
    };
    for i in 0..10i64 {
        while !writer.is_ready() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let frame = BgraFrame::packed(64, 48, vec![128u8; 64 * 48 * 4]);
        writer.append(&Pixels::Bgra(frame), i * 100_000_000).unwrap();
    }
    writer.finish(1_000_000_000).unwrap();
    true
}

#[test]
fn a_gif_recording_leaves_one_gif_of_the_filmed_frames() {
    let dir = dir("record");
    let (r, _, saved) = controller(&dir);
    let area = RecordingTarget::Display { display: Some(1), area: Some(Rect::new(0.0, 0.0, 320.0, 180.0)) };
    assert_eq!(r.start(area, RecordingStyle::Gif), Outcome::Done);
    wait("recording", || r.status().phase == Phase::Recording);
    std::thread::sleep(Duration::from_millis(800));
    r.stop();
    wait("saved", || !saved.lock().unwrap().is_empty());
    let s = saved.lock().unwrap()[0].clone();
    let folder = dir.join("Desktop");
    assert_eq!(names(&folder), ["Cornermark Recording 2026-12-12 at 09.30.00.gif"], "the hidden video is gone");
    assert_eq!(s.path, folder.join("Cornermark Recording 2026-12-12 at 09.30.00.gif"));
    assert_eq!(r.last_saved(), Some(s.path.clone()));
    assert_eq!(s.style, RecordingStyle::Gif);
    assert_eq!(s.kind, CaptureKind::Area);
    assert_eq!(s.pixel_size, (320, 180));
    let read = cornermark_record::gif::read(&s.path).unwrap();
    assert_eq!((read.width, read.height), (320, 180));
    let total: u32 = read.frames.iter().map(|f| u32::from(f.delay)).sum();
    assert!((f64::from(total) / 100.0 - s.duration).abs() < 1e-9, "the duration is the delays' sum");
    assert!(s.duration > 0.5, "{}", s.duration);
    // The synthetic frames, in order, at most 15 a second (every second frame of 30).
    let numbers: Vec<u32> = read
        .frames
        .iter()
        .map(|f| {
            let bgra: Vec<u8> = f.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            synthetic::frame_number(&BgraFrame::packed(read.width, read.height, bgra)).expect("a numbered frame")
        })
        .collect();
    assert!(numbers.windows(2).all(|w| w[1] > w[0]), "{numbers:?}");
    let poster = s.poster();
    assert_eq!((poster.width(), poster.height()), (320, 180), "the poster is the GIF's first frame");
    assert_eq!(r.status().phase, Phase::Idle);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_gif_that_cannot_be_made_keeps_the_filmed_video() {
    let dir = dir("kept");
    let out = dir.join("Cornermark Recording 2026-12-12 at 09.30.00.gif");
    let film = gif::film_of(&out);
    assert_eq!(film, dir.join(".Cornermark Recording 2026-12-12 at 09.30.00.gif.mp4"));
    if !write_video(&film) {
        return;
    }
    // A video of that name is already there, so the kept one takes " 2".
    std::fs::write(dir.join("Cornermark Recording 2026-12-12 at 09.30.00.mp4"), b"taken").unwrap();
    let failing: Convert = Arc::new(|_, out| {
        std::fs::write(out, b"partial").unwrap();
        Err(GifError::Encoder("no".into()))
    });
    let kept = dir.join("Cornermark Recording 2026-12-12 at 09.30.00 2.mp4");
    match gif::finish_gif(&failing, &out) {
        Finished::KeptVideo { path, duration, pixel_size } => {
            assert_eq!(path, kept);
            assert!((duration - 1.0).abs() < 0.05, "{duration}");
            assert_eq!(pixel_size, (64, 48));
        }
        other => panic!("{other:?}"),
    }
    assert!(!out.exists() && !film.exists());
    assert!(kept.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Gifs with a delivery log and a HUD log.
fn gifs(convert: Convert) -> (Gifs, Log<Saved>, Log<Hud>) {
    let (saved, huds): (Log<Saved>, Log<Hud>) = Default::default();
    let (s, h) = (saved.clone(), huds.clone());
    let gifs = Gifs::new(Arc::new(move |hud| h.lock().unwrap().push(hud)), Arc::new(move |x| s.lock().unwrap().push(x.clone())), convert);
    (gifs, saved, huds)
}

#[test]
fn convert_to_gif_lists_the_gif_beside_the_video_as_its_own_recording() {
    let dir = dir("convert");
    let video = dir.join("Clip.mp4");
    if !write_video(&video) {
        return;
    }
    std::fs::write(dir.join("Clip.gif"), b"taken").unwrap();
    // Held until released, so a second request arrives while the first runs.
    let gate = Arc::new(Mutex::new(()));
    let held = gate.lock().unwrap();
    let wait_on = gate.clone();
    let calls = Arc::new(Mutex::new(0));
    let counted = calls.clone();
    let convert: Convert = Arc::new(move |v, o| {
        *counted.lock().unwrap() += 1;
        drop(wait_on.lock().unwrap());
        gif::live_convert()(v, o)
    });
    let (g, saved, huds) = gifs(convert);
    assert_eq!(g.make(&video, CaptureKind::Window), Outcome::Done);
    assert_eq!(g.make(&video, CaptureKind::Window), Outcome::Done, "a second request is ignored");
    assert!(g.is_busy());
    drop(held);
    wait("converted", || !g.is_busy());
    assert_eq!(*calls.lock().unwrap(), 1);
    assert_eq!(huds.lock().unwrap()[0].message, "Converting to GIF");
    let s = saved.lock().unwrap()[0].clone();
    assert_eq!(s.path, dir.join("Clip 2.gif"), "beside the video, never overwriting");
    assert_eq!((s.style, s.kind, s.pixel_size), (RecordingStyle::Gif, CaptureKind::Window, (64, 48)));
    assert!((s.duration - 1.0).abs() < 1e-9, "{}", s.duration);
    assert!((s.point_scale() - 1.0).abs() < 1e-9, "listed at one pixel a point, as Swift does");
    assert!(video.exists(), "the video stays");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn convert_to_gif_says_when_it_fails_or_the_video_is_gone() {
    let dir = dir("convert-fails");
    let failing: Convert = Arc::new(|_, _| Err(GifError::Unreadable("no".into())));
    let (g, saved, huds) = gifs(failing);
    g.make(&dir.join("gone.mp4"), CaptureKind::Area);
    assert_eq!(huds.lock().unwrap()[0].message, "Recording not found. Look for it in the save folder.");
    let video = dir.join("Clip.mp4");
    std::fs::write(&video, b"not a video").unwrap();
    g.make(&video, CaptureKind::Area);
    wait("failed", || huds.lock().unwrap().len() == 3);
    assert_eq!(huds.lock().unwrap()[2].message, "Could not convert to GIF. Check that the video plays, then try again.");
    assert!(saved.lock().unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn record(video: Option<RecordedVideo>) -> CaptureRecord {
    CaptureRecord {
        id: Uuid(7),
        created_at: 818_778_615.0,
        kind: CaptureKind::Fullscreen,
        pixel_size: Size { width: 64.0, height: 48.0 },
        directory_name: "x".into(),
        point_scale: 1.0,
        video,
    }
}

#[test]
fn history_and_the_card_convert_through_the_same_gifs() {
    use cornermark::history::Seams as _;
    use cornermark::quick_access::Seams as _;
    let dir = dir("seams");
    let video = dir.join("Clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    let seen: Log<(PathBuf, PathBuf)> = Arc::default();
    let log = seen.clone();
    let convert: Convert = Arc::new(move |v, o| {
        log.lock().unwrap().push((v.to_path_buf(), o.to_path_buf()));
        Ok(GifReport { path: o.to_path_buf(), width: 8, height: 8, frames: 1, duration: 0.07, bytes: 1 })
    });
    let (g, saved, _) = gifs(convert);
    let history = gif::HistorySeams { gifs: g.clone(), others: Arc::new(cornermark::history::NotYet) };
    assert_eq!(history.make_gif(&record(None)), Outcome::Done, "a picture makes no GIF");
    assert_eq!(history.make_gif(&record(Some(RecordedVideo::at(&video, VideoFormat::Gif, 1.0)))), Outcome::Done);
    assert!(seen.lock().unwrap().is_empty(), "nor does a GIF");
    history.make_gif(&record(Some(RecordedVideo::at(&video, VideoFormat::Video, 1.0))));
    wait("history converted", || saved.lock().unwrap().len() == 1);
    assert_eq!(saved.lock().unwrap()[0].kind, CaptureKind::Fullscreen, "the record's kind");
    let card = gif::CardSeams { gifs: g.clone(), others: Arc::new(cornermark::quick_access::NotYet) };
    let delivered = cornermark::capture::output::DeliveredRecording {
        path: video.clone(),
        format: cornermark::quick_access::model::RecordingFormat::Video,
        duration: Duration::from_secs(1),
        kind: CaptureKind::Window,
    };
    card.make_gif(&delivered);
    wait("card converted", || saved.lock().unwrap().len() == 2);
    assert_eq!(saved.lock().unwrap()[1].kind, CaptureKind::Window, "the card's recording's kind");
    assert_eq!(seen.lock().unwrap()[0], (video.clone(), dir.join("Clip.gif")));
    std::fs::remove_dir_all(&dir).unwrap();
}
