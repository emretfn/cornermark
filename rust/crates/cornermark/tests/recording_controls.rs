//! Pause, resume, restart and delete (R2), through the recording controller and through the
//! control bar's buttons, and what a recording shows elsewhere: the menu bar's time, the menu
//! panel's rows, and the Quick Access card a saved recording gets. Films the synthetic display
//! only; no real display, input or permission is touched.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::{self, Services as CaptureServices};
use cornermark::dispatch::Outcome;
use cornermark::hot_keys;
use cornermark::hud::Hud;
use cornermark::quick_access::{self, model::CardAction};
use cornermark::recording::{self, Phase, Recordings, Services, Status};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::{RecordingStyle, RecordingTarget};
use cornermark_capture::{DisplaySnapshot, FakeScreenSource, synthetic as capture_synthetic};
use cornermark_core::geometry::{Point, Rect};
use cornermark_platform::media;
use cornermark_record::SystemEncoders;
use cornermark_record::synthetic;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-controls-{name}-{}", std::process::id()));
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

fn services(dir: &Path, huds: Arc<Mutex<Vec<Hud>>>) -> Services {
    let folder = dir.join("Desktop");
    Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(|| true),
        ask_permission: Arc::new(|| {}),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(100),
        notice: Arc::new(move |h| huds.lock().unwrap().push(h)),
        audio: recording::audio::AudioServices::scripted(),
        input: recording::input::InputServices::scripted(),
    }
}

/// A controller alone, with every phase it went through.
type Log<T> = Arc<Mutex<Vec<T>>>;

fn controller(name: &str) -> (PathBuf, Recordings, Log<Phase>, Log<Hud>) {
    let dir = dir(name);
    let huds = Arc::new(Mutex::new(Vec::new()));
    let recordings = Recordings::new(store(), services(&dir, huds.clone()));
    let phases = Arc::new(Mutex::new(Vec::new()));
    let seen = phases.clone();
    recordings.listen(Arc::new(move |s| {
        let mut p = seen.lock().unwrap();
        if p.last() != Some(&s.phase) {
            p.push(s.phase);
        }
    }));
    (dir, recordings, phases, huds)
}

fn wait_for(recordings: &Recordings, phase: Phase) {
    let start = Instant::now();
    while recordings.status().phase != phase {
        assert!(start.elapsed() < Duration::from_secs(10), "never reached {phase:?}: {:?}", recordings.status().phase);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn area() -> RecordingTarget {
    RecordingTarget::Display { display: Some(1), area: Some(Rect::new(0.0, 0.0, 320.0, 180.0)) }
}

fn mp4s(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        read.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "mp4")).collect();
    files.sort();
    files
}

fn frames(path: &Path) -> (media::VideoInfo, Vec<u32>) {
    let mut numbers = Vec::new();
    let info = media::read_video(path, &mut |_, f| numbers.push(synthetic::frame_number(f).expect("a synthetic frame"))).unwrap();
    (info, numbers)
}

#[test]
fn pause_and_resume_make_one_continuous_file_without_the_paused_time() {
    let (dir, r, phases, _) = controller("pause");
    assert_eq!(r.start(area(), RecordingStyle::Video), Outcome::Done);
    wait_for(&r, Phase::Recording);
    // What really passed, since a busy machine (CI) oversleeps.
    let filming = Instant::now();
    std::thread::sleep(Duration::from_millis(500));
    r.pause();
    let first = filming.elapsed();
    assert_eq!(r.status().phase, Phase::Paused);
    let held = r.status().seconds;
    let pausing = Instant::now();
    std::thread::sleep(Duration::from_millis(700));
    assert!((r.status().seconds - held).abs() < 0.05, "a pause does not grow the video: {held} → {}", r.status().seconds);
    r.pause();
    assert_eq!(r.status().phase, Phase::Paused, "a second pause does nothing");
    r.resume();
    let paused = pausing.elapsed();
    assert_eq!(r.status().phase, Phase::Recording);
    let filming = Instant::now();
    std::thread::sleep(Duration::from_millis(500));
    r.stop();
    let filmed = (first + filming.elapsed()).as_secs_f64();
    wait_for(&r, Phase::Idle);
    let files = mp4s(&dir.join("Desktop"));
    assert_eq!(files.len(), 1, "one file");
    let (info, numbers) = frames(&files[0]);
    let gaps: Vec<i64> = info.frame_times_ns.windows(2).map(|w| w[1] - w[0]).collect();
    // Real-time frames arrive with jitter, and a busy machine (CI) holds the source back for well
    // over 100 ms now and then; the 0.7 s pause must not show as a gap, so no gap reaches half of it.
    assert!(gaps.iter().all(|g| *g > 0 && *g < 350_000_000), "frames follow each other, the pause left out: {gaps:?}");
    let jump = numbers.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(jump >= 15, "the frames filmed while paused are not in the file (largest jump {jump}): {numbers:?}");
    assert!(numbers.windows(2).all(|w| w[0] < w[1]), "in order: {numbers:?}");
    let seconds = info.duration_ns as f64 / 1e9;
    // As long as the time filmed (about a second), give or take a frame or two of start and stop,
    // and nowhere near that plus the pause.
    let paused = paused.as_secs_f64();
    assert!(
        (seconds - filmed).abs() < 0.25 && seconds < filmed + paused / 2.0,
        "about the {filmed:.3} s filmed, not {:.3} with the pause: {seconds}",
        filmed + paused
    );
    assert_eq!(*phases.lock().unwrap(), [Phase::Starting, Phase::Recording, Phase::Paused, Phase::Recording, Phase::Stopping, Phase::Idle]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_paused_recording_stops_and_saves() {
    let (dir, r, _, huds) = controller("paused-stop");
    r.start(area(), RecordingStyle::Video);
    wait_for(&r, Phase::Recording);
    std::thread::sleep(Duration::from_millis(300));
    r.pause();
    r.stop();
    wait_for(&r, Phase::Idle);
    assert_eq!(mp4s(&dir.join("Desktop")).len(), 1);
    assert_eq!(
        huds.lock().unwrap().last().map(|h| h.message.clone()),
        Some("Saved Cornermark Recording 2026-12-12 at 09.30.00.mp4".into())
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restart_discards_the_take_and_films_again_into_the_same_file() {
    let (dir, r, phases, _) = controller("restart");
    r.start(area(), RecordingStyle::Video);
    wait_for(&r, Phase::Recording);
    std::thread::sleep(Duration::from_millis(1000));
    let first = r.status().seconds;
    assert!(first > 0.5, "the first take ran: {first}");
    r.restart();
    let start = Instant::now();
    while !(r.status().phase == Phase::Recording && phases.lock().unwrap().iter().filter(|p| **p == Phase::Recording).count() == 2) {
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", phases.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(r.status().seconds < first, "the new take starts from nothing");
    std::thread::sleep(Duration::from_millis(300));
    r.stop();
    wait_for(&r, Phase::Idle);
    let files = mp4s(&dir.join("Desktop"));
    assert_eq!(files.len(), 1, "one file: the first take is gone");
    assert_eq!(files[0].file_name().unwrap(), "Cornermark Recording 2026-12-12 at 09.30.00.mp4", "the take's name is kept");
    let (info, numbers) = frames(&files[0]);
    assert_eq!(numbers.first(), Some(&0), "the second take films from its own first frame");
    assert!((info.duration_ns as f64) < 0.8e9, "only the second take: {} ns", info.duration_ns);
    assert_eq!(
        *phases.lock().unwrap(),
        [Phase::Starting, Phase::Recording, Phase::Stopping, Phase::Starting, Phase::Recording, Phase::Stopping, Phase::Idle]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn delete_ends_the_recording_and_keeps_nothing() {
    let (dir, r, phases, huds) = controller("delete");
    let saved = Arc::new(Mutex::new(0));
    let count = saved.clone();
    r.on_saved(Arc::new(move |_| *count.lock().unwrap() += 1));
    r.start(area(), RecordingStyle::Video);
    wait_for(&r, Phase::Recording);
    std::thread::sleep(Duration::from_millis(300));
    r.pause();
    r.discard();
    wait_for(&r, Phase::Idle);
    assert!(mp4s(&dir.join("Desktop")).is_empty(), "no file is left");
    assert_eq!(*saved.lock().unwrap(), 0, "nothing reaches Quick Access or History");
    assert!(huds.lock().unwrap().is_empty(), "no notice");
    assert_eq!(r.last_saved(), None);
    assert_eq!(phases.lock().unwrap().last(), Some(&Phase::Idle));
    // Nothing to restart, pause or delete now.
    r.restart();
    r.pause();
    r.discard();
    assert_eq!(r.status().phase, Phase::Idle);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_menu_bar_shows_the_time_while_a_recording_runs() {
    use cornermark::identity::{DEV, RELEASE};
    use cornermark::menu::model::UpdateState;
    use cornermark::tray::{StatusIcon, accessibility_label, status_icon, status_title};
    let available = UpdateState::Available { version: "9.9.9".into() };
    let running = Status { phase: Phase::Recording, seconds: 65.4, area: None, dims: false, hears_microphone: false, microphone: None };
    let paused = Status { phase: Phase::Paused, ..running };
    let counting = Status { phase: Phase::CountingDown(2), ..running };
    assert_eq!(status_title(RELEASE, &UpdateState::Idle, Some(&running)), "1:05");
    assert_eq!(status_title(DEV, &available, Some(&running)), "DEV 1:05", "the time takes the update label's place");
    assert_eq!(status_title(DEV, &UpdateState::Idle, Some(&paused)), "DEV 1:05", "a paused recording keeps its time");
    assert_eq!(status_title(RELEASE, &available, Some(&counting)), "Update", "no time before the first frame");
    assert_eq!(accessibility_label(RELEASE, &available, Some(&running)), "Cornermark, Recording, 1:05");
    assert_eq!(accessibility_label(RELEASE, &UpdateState::Idle, Some(&paused)), "Cornermark, Recording paused at 1:05");
    assert_eq!(status_icon(Some(&running)), StatusIcon::Recording);
    assert_eq!(status_icon(Some(&paused)), StatusIcon::Paused);
    assert_eq!(status_icon(Some(&counting)), StatusIcon::Viewfinder);
    assert_eq!(status_icon(None), StatusIcon::Viewfinder);
}

#[test]
fn the_menu_panel_offers_pause_restart_and_delete_while_recording() {
    use cornermark::menu::model::RecordingPhase;
    assert_eq!(Phase::Recording.panel(), RecordingPhase::Recording);
    assert_eq!(Phase::Paused.panel(), RecordingPhase::Paused);
    assert_eq!(Phase::Starting.panel(), RecordingPhase::CountingDown(0), "preparing: the tile stops it");
    assert_eq!(Phase::CountingDown(3).panel(), RecordingPhase::CountingDown(3));
    assert_eq!(Phase::Stopping.panel(), RecordingPhase::Stopping);
    assert_eq!(Phase::Idle.panel(), RecordingPhase::Idle);
}

// MARK: The bar, the overlay's panel and Quick Access, headless

struct App {
    dir: PathBuf,
    store: SharedStore,
    recordings: Recordings,
    phases: Arc<Mutex<Vec<Phase>>>,
    cards: Option<quick_access::QuickAccess>,
    history: Option<cornermark::history::History>,
    result: Result<(), String>,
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

/// What the recording card's actions reached.
#[derive(Default)]
struct Seen(Mutex<Vec<String>>);

impl Seen {
    /// Card actions that write down what they reached.
    fn actions(self: &Arc<Self>) -> quick_access::CardActions {
        let file_action = |verb: &'static str| {
            let seen = self.clone();
            Arc::new(move |file: &Path| {
                seen.0.lock().unwrap().push(format!("{verb} {}", file.file_name().unwrap().to_string_lossy()));
                Outcome::Done
            })
        };
        let seen = self.clone();
        quick_access::CardActions {
            play: file_action("play"),
            reveal: file_action("reveal"),
            make_gif: Arc::new(move |recording: &cornermark::capture::output::DeliveredRecording| {
                seen.0.lock().unwrap().push(format!("gif {} {:?}", recording.path.file_name().unwrap().to_string_lossy(), recording.kind));
                Outcome::Done
            }),
            ..quick_access::CardActions::unconnected()
        }
    }
}

fn app(name: &str, events: &str, with_cards: Option<Arc<Seen>>, setup: impl FnOnce(&SharedStore)) -> App {
    let dir = dir(name);
    let store = store();
    setup(&store);
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let one: Vec<DisplaySnapshot> = capture_synthetic::golden_displays().into_iter().filter(|d| d.geometry.id == 1).collect();
    let outputs = Arc::new(NoOutputs(dir.join("Desktop")));
    let capture_services = CaptureServices {
        source: Arc::new(FakeScreenSource::new(one)),
        outputs: outputs.clone(),
        screen_permission: Arc::new(|| true),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| {}),
        desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store.clone(), capture_services);
    let cards = with_cards.map(|seen| {
        let start = Instant::now();
        let services = quick_access::Services {
            outputs,
            clock: Arc::new(move || start.elapsed().as_secs_f64()),
            screen: Arc::new(|| {
                Some(quick_access::Screen {
                    target: rune::DisplayTarget::Primary,
                    size: (1280.0, 720.0),
                    visible: Rect::new(0.0, 0.0, 1280.0, 720.0),
                })
            }),
            drag_folder: dir.join("drag"),
            actions: seen.actions(),
            timer: false,
        };
        quick_access::install(&mut app, store.clone(), &capturer, services)
    });
    let history_services = cornermark::history::Services {
        clock: Arc::new(cornermark::history::unix_now),
        local: Arc::new(|t| cornermark_platform::local_time(t).0),
        copy_png: Arc::new(|_| true),
        copy_file: Arc::new(|_| true),
        actions: cornermark::history::HistoryActions::unconnected(),
    };
    let history = cornermark::history::install(&mut app, store.clone(), &capturer, cards.clone(), dir.join("History"), history_services);
    let huds = Arc::new(Mutex::new(Vec::new()));
    let recordings = recording::install(&mut app, store.clone(), services(&dir, huds), Some(capturer));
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
    let args = ["--script", script.to_str().unwrap(), "--size", "600x400", "--realtime", "--tree", tree.to_str().unwrap()];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    App { dir, store, recordings, phases, cards, history, result }
}

fn link(query: &str) -> String {
    format!("{}://record?{query}", cornermark::identity::current().url_scheme)
}

#[test]
fn the_bar_pauses_resumes_restarts_and_deletes_with_a_second_click_for_the_last_two() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let url = link("display=1&x=0&y=0&width=320&height=180&style=video");
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.2, "window": "recording-controls"}},
            {{"t": 0.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.6, "key": "recording.pause", "type": "click"}},
            {{"t": 0.9, "key": "recording.resume", "type": "click"}},
            {{"t": 1.2, "key": "recording.restart", "type": "click"}},
            {{"t": 1.4, "key": "recording.confirmRestart", "type": "click"}},
            {{"t": 2.4, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 2.6, "key": "recording.delete", "type": "click"}},
            {{"t": 2.8, "key": "recording.confirmDelete", "type": "click"}},
            {{"t": 3.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = app("bar", &events, None, |_| {});
    run.result.as_ref().unwrap();
    let start = Instant::now();
    while run.recordings.status().phase != Phase::Idle && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let phases = run.phases.lock().unwrap().clone();
    assert_eq!(
        phases,
        [
            Phase::Starting,
            Phase::Recording,
            Phase::Paused,
            Phase::Recording,
            Phase::Stopping,
            Phase::Starting,
            Phase::Recording,
            Phase::Stopping,
            Phase::Idle
        ],
        "pause, resume, restart (confirmed), delete (confirmed)"
    );
    assert!(mp4s(&run.dir.join("Desktop")).is_empty(), "delete keeps nothing");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_first_click_on_restart_only_asks() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let url = link("display=1&x=0&y=0&width=320&height=180&style=video");
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.2, "window": "recording-controls"}},
            {{"t": 0.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.4, "key": "recording.restart", "type": "click"}},
            {{"t": 0.6, "key": "recording.delete", "type": "click"}},
            {{"t": 0.8, "key": "recording.confirmDelete", "wait_s": 8, "type": "move"}},
            {{"t": 4.2, "key": "recording.delete", "wait_s": 8, "type": "move"}},
            {{"t": 4.3, "key": "recording.stop", "type": "click"}},
            {{"t": 4.8, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = app("arm", &events, None, |_| {});
    run.result.as_ref().unwrap();
    let start = Instant::now();
    while run.recordings.status().phase != Phase::Idle && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let phases = run.phases.lock().unwrap().clone();
    assert_eq!(
        phases,
        [Phase::Starting, Phase::Recording, Phase::Stopping, Phase::Idle],
        "neither first click threw anything away, the armed Delete lapsed, and Stop saved"
    );
    assert_eq!(mp4s(&run.dir.join("Desktop")).len(), 1);
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_saved_recording_gets_its_quick_access_card() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let url = link("display=1&x=0&y=0&width=320&height=180&style=video");
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.2, "window": "recording-controls"}},
            {{"t": 0.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.6, "key": "recording.stop", "type": "click"}},
            {{"t": 1.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let seen = Arc::new(Seen::default());
    let run = app("card", &events, Some(seen.clone()), |s| {
        lock(s).update(|v| v.recording.show_quick_access = true);
    });
    run.result.as_ref().unwrap();
    let cards = run.cards.as_ref().unwrap();
    let start = Instant::now();
    while cards.cards().is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let list = cards.cards();
    assert_eq!(list.len(), 1, "one card for the recording");
    let card = &list[0];
    let file = run.dir.join("Desktop").join("Cornermark Recording 2026-12-12 at 09.30.00.mp4");
    assert_eq!(card.recording.as_ref().map(|r| r.path.clone()), Some(file.clone()));
    assert_eq!(card.actions(), [CardAction::Copy, CardAction::Play, CardAction::MakeGif, CardAction::Reveal, CardAction::Close]);
    assert_eq!((card.image.width(), card.image.height()), (320, 180), "the first frame is the picture");
    let px = card.image.pixel(160, 20);
    assert!(px[2] == 96 || (90..=102).contains(&px[2]), "a synthetic frame (blue 96): {px:?}");
    assert_eq!(cards.perform(card.id, CardAction::Play), Outcome::Done);
    assert_eq!(cards.perform(card.id, CardAction::Reveal), Outcome::Done);
    assert_eq!(cards.perform(card.id, CardAction::MakeGif), Outcome::Done);
    let name = "Cornermark Recording 2026-12-12 at 09.30.00.mp4";
    assert_eq!(*seen.0.lock().unwrap(), [format!("play {name}"), format!("reveal {name}"), format!("gif {name} Area")]);
    assert_eq!(cards.drag_file(card.id), Some(file), "the card drags out the video itself");
    let _ = &run.store;
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_recording_overlay_shows_its_panel_and_records_from_its_buttons() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let link = format!("{}://record-screen", cornermark::identity::current().url_scheme);
    // An area big enough to hold the panel; Record MP4 on the panel records it. The options menu
    // picks 30 fps (the settings start at 60 here), and the microphone toggle turns the microphone
    // on (R3; the scripted microphone is allowed, so nothing is asked).
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.5, "window": "capture-1", "type": "drag", "x": 40, "y": 40, "dx": 520, "dy": 340, "dur": 0.2}},
            {{"t": 0.9, "window": "capture-1", "key": "cornermark.record.source.microphone", "type": "click"}},
            {{"t": 1.0, "window": "capture-1", "key": "cornermark.record.options", "type": "click"}},
            {{"t": 1.2, "window": "capture-1", "type": "menu-pick", "id": "fps.30"}},
            {{"t": 1.4, "window": "capture-1", "key": "cornermark.record.start.video", "type": "click"}},
            {{"t": 1.6, "window": "recording-controls"}},
            {{"t": 1.6, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 1.9, "key": "recording.stop", "type": "click"}},
            {{"t": 2.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = app("panel", &events, None, |s| {
        lock(s).update(|v| v.recording.fps = 60);
    });
    run.result.as_ref().unwrap();
    let start = Instant::now();
    while run.recordings.last_saved().is_none() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let path = run.recordings.last_saved().expect("Record MP4 recorded");
    let (info, _) = frames(&path);
    assert_eq!((info.width, info.height), (520, 340), "the dragged area");
    let settings = lock(&run.store).value().recording.clone();
    assert_eq!(settings.fps, 30, "the options menu wrote the Recording settings");
    assert!(settings.audio.microphone, "the toggle wrote the Audio settings");
    assert!(cornermark_platform::audio::read_audio(&path).is_ok(), "the video carries the microphone's sound");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_options_menu_reads_and_writes_the_recording_settings() {
    use cornermark::capture::record_panel::{apply_option, options_menu};
    let mut p = cornermark::settings::RecordingPreferences::default();
    let menu = options_menu(&p);
    let checked: Vec<&str> = menu
        .entries()
        .iter()
        .filter_map(|e| if let rune::PopupEntry::Item(i) = e { i.is_checked().then_some(i.id()) } else { None })
        .collect();
    assert_eq!(checked, ["quality.high", "fps.60", "countdown.0", "cursor", "dim", "notifications"], "Swift's defaults");
    assert!(apply_option(&mut p, "quality.low") && p.quality == cornermark::settings::VideoQuality::Low);
    assert!(apply_option(&mut p, "countdown.5") && p.countdown == 5);
    assert!(apply_option(&mut p, "desktopIcons") && p.hide_desktop_icons);
    assert!(apply_option(&mut p, "cursor") && !p.show_cursor);
    assert!(!apply_option(&mut p, "fps.24") && p.fps == 60, "only the offered rates");
    assert!(!apply_option(&mut p, "heading.quality"), "a heading changes nothing");
}

#[test]
fn a_source_shows_on_only_when_wanted_and_allowed() {
    use cornermark::capture::record_panel::{RecordingSource, SourceNote};
    use cornermark::recording::sources::{PermissionAnswer, SourceAccess, SourceToggles};
    struct Access(Mutex<PermissionAnswer>, bool);
    impl SourceAccess for Access {
        fn answer(&self) -> Option<PermissionAnswer> {
            Some(*self.0.lock().unwrap())
        }
        fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
            *self.0.lock().unwrap() = if self.1 { PermissionAnswer::Allowed } else { PermissionAnswer::Denied };
            done(self.1);
        }
    }
    let store = store();
    let toggles = SourceToggles::new(store.clone());
    toggles.toggle(RecordingSource::Camera);
    assert!(!lock(&store).value().recording.camera.is_visible, "no seam yet (R4): the toggle does nothing");
    assert_eq!(toggles.state().note, None, "and says nothing in the note");

    toggles.set_access(RecordingSource::Microphone, Arc::new(Access(Mutex::new(PermissionAnswer::NotAsked), true)));
    toggles.toggle(RecordingSource::Microphone);
    assert!(lock(&store).value().recording.audio.microphone, "asked, allowed, on");
    let state = toggles.state();
    assert_eq!(state.on, [RecordingSource::Microphone]);
    assert_eq!(state.note, Some(SourceNote::Hint("Record GIF never records sound.".into())));
    toggles.toggle(RecordingSource::Microphone);
    assert!(!lock(&store).value().recording.audio.microphone, "a second click turns it off");

    toggles.set_access(RecordingSource::Clicks, Arc::new(Access(Mutex::new(PermissionAnswer::NotAsked), false)));
    toggles.toggle(RecordingSource::Clicks);
    let state = toggles.state();
    assert!(state.on.is_empty() && !lock(&store).value().recording.clicks.is_visible, "refused: written off");
    assert_eq!(
        state.note,
        Some(SourceNote::Blocked("Turn on Cornermark in System Settings > Privacy & Security > Input Monitoring, then reopen it.".into()))
    );
}

#[test]
fn a_saved_recording_is_listed_in_history_as_a_video_with_its_first_frame() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    use cornermark_core::capture_store::{CaptureFilter, VideoFormat};
    let url = link("display=1&x=0&y=0&width=320&height=180&style=video");
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.2, "window": "recording-controls"}},
            {{"t": 0.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.6, "key": "recording.stop", "type": "click"}},
            {{"t": 1.6, "type": "move", "x": 10, "y": 10}}]"#
    );
    let run = app("history", &events, Some(Arc::new(Seen::default())), |s| {
        lock(s).update(|v| v.recording.show_quick_access = true);
    });
    run.result.as_ref().unwrap();
    let history = run.history.as_ref().expect("history installed");
    let start = Instant::now();
    while history.list(&CaptureFilter::default()).is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let records = history.list(&CaptureFilter::default());
    assert_eq!(records.len(), 1, "the recording is listed once");
    let record = &records[0];
    let file = run.dir.join("Desktop").join("Cornermark Recording 2026-12-12 at 09.30.00.mp4");
    let video = record.video.as_ref().expect("listed as a recording, not a picture");
    assert_eq!(video.format, VideoFormat::Video);
    assert_eq!(video.path(), file, "the video stays where the recorder saved it");
    assert!(video.duration > 0.0);
    assert_eq!(record.kind, cornermark_core::document::CaptureKind::Area);
    assert_eq!((record.pixel_size.width, record.pixel_size.height), (320.0, 180.0));
    let poster = history.store().paths(record).image;
    let png = cornermark_capture::Bitmap::decode_png(&std::fs::read(&poster).unwrap()).expect("the poster is a PNG");
    assert_eq!((png.width(), png.height()), (320, 180), "the first frame at the video's size");
    assert!((90..=102).contains(&png.pixel(160, 20)[2]), "a synthetic frame (blue 96 after H.264)");
    assert!(file.exists(), "listing does not move the video");
    std::fs::remove_dir_all(&run.dir).unwrap();
}
