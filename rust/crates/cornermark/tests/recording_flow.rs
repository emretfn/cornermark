//! Area recording end to end through Rune's headless seam (R1): a record link (or the recording
//! overlay's Return) starts a recording of the synthetic display, the countdown runs, the control
//! bar's stop button ends it, and the MP4 in the save folder decodes back to the synthetic frames.
//! No real display is filmed and no permission is read.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::{self, Services as CaptureServices};
use cornermark::hot_keys;
use cornermark::hud::Hud;
use cornermark::recording::{self, Phase, Recordings, Services};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark_capture::{DisplaySnapshot, FakeScreenSource, synthetic as capture_synthetic};
use cornermark_core::geometry::Point;
use cornermark_platform::media;
use cornermark_record::SystemEncoders;
use cornermark_record::synthetic;

struct Run {
    dir: PathBuf,
    recordings: Recordings,
    phases: Arc<Mutex<Vec<Phase>>>,
    huds: Arc<Mutex<Vec<Hud>>>,
    asked: Arc<Mutex<u32>>,
    result: Result<(), String>,
}

/// The fake capture source shows one display the size of the synthetic recording display.
fn capture_source() -> FakeScreenSource {
    let one: Vec<DisplaySnapshot> = capture_synthetic::golden_displays().into_iter().filter(|d| d.geometry.id == 1).collect();
    FakeScreenSource::new(one)
}

fn run(name: &str, countdown: i64, permission: bool, events: &str) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = countdown;
        v.recording.fps = 30;
        // No Quick Access card: the HUD names the saved file (Swift `recordingFinished`).
        v.recording.show_quick_access = false;
    });
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let asked = Arc::new(Mutex::new(0));
    let counter = asked.clone();
    let capture_services = CaptureServices {
        source: Arc::new(capture_source()),
        outputs: Arc::new(NoOutputs(dir.join("Desktop"))),
        screen_permission: Arc::new(move || permission),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| {}),
        desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store.clone(), capture_services);
    let huds = Arc::new(Mutex::new(Vec::new()));
    let heard = huds.clone();
    let folder = dir.join("Desktop");
    let services = Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(move || permission),
        ask_permission: Arc::new(move || *counter.lock().unwrap() += 1),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(150),
        notice: Arc::new(move |h| heard.lock().unwrap().push(h)),
        audio: recording::audio::AudioServices::scripted(),
        input: recording::input::InputServices::scripted(),
    };
    let recordings = recording::install(&mut app, store, services, Some(capturer));
    let phases = Arc::new(Mutex::new(Vec::new()));
    let seen = phases.clone();
    recordings.listen(Arc::new(move |s| {
        let mut p = seen.lock().unwrap();
        if p.last() != Some(&s.phase) {
            p.push(s.phase);
        }
    }));
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    // Real time: the synthetic display films on the real clock, so a take the script stops
    // 0.2 s after the bar shows its time has frames; in script time it could end before the
    // first frame arrives.
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400", "--realtime"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, recordings, phases, huds, asked, result }
}

struct NoOutputs(PathBuf);

impl cornermark::capture::output::Outputs for NoOutputs {
    fn copy_png(&self, _: &[u8]) -> bool {
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 9, 30, 0]
    }
    fn default_save_folder(&self) -> PathBuf {
        self.0.clone()
    }
}

/// Waits for the recording to be saved and idle again.
fn saved(run: &Run) -> Option<PathBuf> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if run.recordings.status().phase == Phase::Idle
            && let Some(path) = run.recordings.last_saved()
        {
            return Some(path);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn link(query: &str) -> String {
    format!("{}://record?{query}", cornermark::identity::current().url_scheme)
}

/// Decoded frame numbers of the file.
fn frames(path: &std::path::Path) -> (media::VideoInfo, Vec<Option<u32>>) {
    let mut numbers = Vec::new();
    let info = media::read_video(path, &mut |_, f| numbers.push(synthetic::frame_number(f))).expect("the file decodes");
    (info, numbers)
}

#[test]
fn a_record_link_counts_down_records_the_area_and_the_control_bar_stops_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    // 640 × 360 points at (100, 200), y up, on the synthetic 1280 × 720 display.
    let url = link("display=1&x=100&y=200&width=640&height=360&style=video");
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.5, "key": "recording.stop", "type": "click"}},
            {{"t": 0.7, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = run("link", 3, true, &events);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    assert_eq!(path, run.dir.join("Desktop").join("Cornermark Recording 2026-12-12 at 09.30.00.mp4"));
    let phases = run.phases.lock().unwrap().clone();
    assert_eq!(
        phases,
        [
            Phase::Starting,
            Phase::CountingDown(3),
            Phase::CountingDown(2),
            Phase::CountingDown(1),
            Phase::Recording,
            Phase::Stopping,
            Phase::Idle
        ],
        "countdown from 3, then recording until the stop button"
    );
    let (info, numbers) = frames(&path);
    assert_eq!((info.width, info.height), (640, 360), "the area at its own size");
    assert!(!numbers.is_empty(), "the frames filmed until the stop button");
    assert!(numbers.iter().all(Option::is_some), "every frame is a synthetic frame: {numbers:?}");
    assert!(numbers.windows(2).all(|w| w[0] < w[1]), "in order, none repeated: {numbers:?}");
    let last = *info.frame_times_ns.last().unwrap();
    assert!((info.duration_ns - last - 33_333_333).abs() < 5_000_000, "the file ends one frame after its last frame");
    // The HUD follows delivery, which reads the poster frame after the recorder is idle again.
    let start = Instant::now();
    while run.huds.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let huds = run.huds.lock().unwrap().clone();
    assert_eq!(huds.last().map(|h| h.message.clone()), Some("Saved Cornermark Recording 2026-12-12 at 09.30.00.mp4".into()));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn stopping_during_the_countdown_cancels_and_keeps_nothing() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let url = link("display=1&x=0&y=0&width=320&height=240&style=video");
    // The bar's stop button reads Cancel while the countdown runs.
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "key": "recording.stop", "wait_s": 10, "type": "move"}},
            {{"t": 0.4, "key": "recording.stop", "type": "click"}},
            {{"t": 0.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = run("cancel", 10, true, &events);
    run.result.as_ref().unwrap();
    let start = Instant::now();
    while run.recordings.status().phase != Phase::Idle && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(run.recordings.status().phase, Phase::Idle);
    let phases = run.phases.lock().unwrap().clone();
    assert!(!phases.contains(&Phase::Recording), "{phases:?}");
    assert_eq!(phases.last(), Some(&Phase::Idle));
    assert!(!run.dir.join("Desktop").exists() || std::fs::read_dir(run.dir.join("Desktop")).unwrap().count() == 0, "no file");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_recording_overlay_records_the_area_picked_with_return() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let link = format!("{}://record-screen", cornermark::identity::current().url_scheme);
    // A drag on display 1's pane from (100, 50) to (420, 230) in its top-left points: the area
    // 100, 540 − 50 − 180 … in global y-up points; Return records it as a video.
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 320, "dy": 180, "dur": 0.2}},
            {{"t": 1.0, "window": "capture-1", "type": "key", "name": "Enter"}},
            {{"t": 1.2, "window": "recording-controls"}},
            {{"t": 1.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 1.4, "key": "recording.stop", "type": "click"}},
            {{"t": 1.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = run("overlay", 0, true, &events);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    let (info, numbers) = frames(&path);
    assert_eq!((info.width, info.height), (320, 180), "the dragged area");
    assert!(!numbers.is_empty() && numbers.iter().all(Option::is_some));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn without_screen_recording_the_permission_is_explained_and_nothing_is_filmed() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let url = link("display=1&x=0&y=0&width=320&height=240&style=video");
    let events = format!(r#"[{{"t": 0.1, "open_url": "{url}"}}, {{"t": 0.5, "type": "move", "x": 10, "y": 10}}]"#);
    let run = run("denied", 0, false, &events);
    run.result.as_ref().unwrap();
    assert_eq!(*run.asked.lock().unwrap(), 1, "the permission window was asked for");
    assert!(run.phases.lock().unwrap().is_empty(), "nothing started");
    std::fs::remove_dir_all(&run.dir).unwrap();
}
