//! The camera during a recording (R4): the controller takes the camera when the settings want it
//! and it is allowed, the recorder draws the bubble into the video, `record/camera` and the bubble
//! change its look, and the bubble window shows it. Every camera here is the synthetic one: no
//! real camera is opened and no permission is asked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::record_panel::RecordingSource;
use cornermark::capture::{self, Services as CaptureServices};
use cornermark::dispatch::Outcome;
use cornermark::hot_keys;
use cornermark::hud::Hud;
use cornermark::recording::camera::CameraServices;
use cornermark::recording::sources::{PermissionAnswer, SourceAccess};
use cornermark::recording::{self, Phase, Recordings, Services};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::{CameraChange, FullScreen, RecordingStyle, RecordingTarget};
use cornermark_capture::{DisplaySnapshot, FakeScreenSource, synthetic as capture_synthetic};
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::grid_position::GridPosition;
use cornermark_platform::media::{self, BgraFrame};
use cornermark_record::SystemEncoders;
use cornermark_record::camera::MARKER;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-camera-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn store(camera: bool) -> SharedStore {
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = 0;
        v.recording.fps = 30;
        v.recording.show_quick_access = false;
        v.recording.camera.is_visible = camera;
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

struct Denied;

impl SourceAccess for Denied {
    fn answer(&self) -> Option<PermissionAnswer> {
        Some(PermissionAnswer::Denied)
    }
    fn request(&self, _: Box<dyn FnOnce(bool) + Send>) {
        panic!("a recording never asks for the camera");
    }
}

fn wait_for(recordings: &Recordings, phase: Phase) {
    let start = Instant::now();
    while recordings.status().phase != phase {
        assert!(start.elapsed() < Duration::from_secs(10), "never reached {phase:?}: {:?}", recordings.status().phase);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 640 × 360 points at the synthetic display's bottom-left corner (global, y up).
fn area() -> RecordingTarget {
    RecordingTarget::Display { display: Some(1), area: Some(Rect::new(0.0, 0.0, 640.0, 360.0)) }
}

fn mp4s(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    read.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "mp4")).collect()
}

fn decoded(path: &Path) -> Vec<BgraFrame> {
    let mut frames = vec![];
    media::read_video(path, &mut |_, f| frames.push(f.clone())).unwrap();
    frames
}

fn near(p: [u8; 4], bgr: [u8; 3], tolerance: i32) -> bool {
    (0..3).all(|i| (i32::from(p[i]) - i32::from(bgr[i])).abs() <= tolerance)
}

/// Records about a second; `during` runs while it records.
fn record(
    name: &str,
    camera: bool,
    services_for: impl FnOnce(&Recordings),
    during: impl FnOnce(&Recordings),
) -> (PathBuf, Vec<Hud>, SharedStore) {
    let dir = dir(name);
    let huds = Arc::new(Mutex::new(Vec::new()));
    let store = store(camera);
    let r = Recordings::new(store.clone(), services(&dir, huds.clone()));
    services_for(&r);
    assert_eq!(r.start(area(), RecordingStyle::Video), Outcome::Done);
    wait_for(&r, Phase::Recording);
    std::thread::sleep(Duration::from_millis(400));
    during(&r);
    std::thread::sleep(Duration::from_millis(400));
    r.stop();
    wait_for(&r, Phase::Idle);
    assert!(r.camera_look().is_none(), "the look ends with the recording");
    let huds = huds.lock().unwrap().clone();
    (dir, huds, store)
}

#[test]
fn a_recording_with_the_camera_on_has_the_synthetic_camera_in_its_bubble() {
    let (dir, huds, _) = record(
        "on",
        true,
        |r| r.set_camera(CameraServices::synthetic()),
        |r| assert!(r.camera_look().is_some_and(|l| !l.is_full_screen()), "the look runs with the recording"),
    );
    assert!(huds.iter().all(|h| !format!("{h:?}").contains("camera")), "{huds:?}");
    let files = mp4s(&dir.join("Desktop"));
    assert_eq!(files.len(), 1);
    let frames = decoded(&files[0]);
    assert!(frames.len() > 10);
    // A medium mirrored circle at the bottom left of 640 × 360: the camera's red marker shows on
    // the bubble's right (x ≈ 105…116, y ≈ 281…303), not on its left.
    let last = frames.last().unwrap();
    assert!(near(last.pixel(110, 292), MARKER, 50), "{:?}", last.pixel(110, 292));
    assert!(!near(last.pixel(25, 292), MARKER, 50));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_camera_that_is_not_allowed_leaves_it_out_and_says_how_to_allow_it() {
    let (dir, huds, _) = record(
        "denied",
        true,
        |r| r.set_camera(CameraServices { access: Arc::new(Denied), ..CameraServices::synthetic() }),
        |r| assert!(r.camera_look().is_none()),
    );
    assert!(huds.iter().any(|h| format!("{h:?}").contains("Allow camera access in Settings > Camera to show the camera")), "{huds:?}");
    let frames = decoded(&mp4s(&dir.join("Desktop"))[0]);
    assert!(!near(frames.last().unwrap().pixel(110, 292), MARKER, 50), "no bubble");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_camera_stays_out_when_the_settings_do_not_want_it_or_no_camera_is_installed() {
    let (dir, huds, _) = record("off", false, |r| r.set_camera(CameraServices::synthetic()), |r| assert!(r.camera_look().is_none()));
    assert!(huds.iter().all(|h| !format!("{h:?}").contains("camera")), "{huds:?}");
    std::fs::remove_dir_all(&dir).unwrap();
    let (dir, _, _) = record(
        "unset",
        true,
        |_| {},
        |r| {
            assert!(r.camera_look().is_none(), "no camera seam, no camera");
            assert_eq!(r.change_camera(CameraChange::TOGGLE_FULL_SCREEN), Outcome::Done, "refused, logged");
        },
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn record_camera_changes_the_look_and_a_drag_remembers_the_corner() {
    let (dir, _, store) = record(
        "change",
        true,
        |r| r.set_camera(CameraServices::synthetic()),
        |r| {
            let look = r.camera_look().unwrap();
            r.change_camera(CameraChange::TOGGLE_FULL_SCREEN);
            assert!(look.is_full_screen());
            r.change_camera(CameraChange { full_screen: Some(FullScreen::Off), ..CameraChange::default() });
            assert!(!look.is_full_screen());
            r.change_camera(CameraChange {
                shape: Some(cornermark::url_action::CameraShape::Square),
                mirrored: Some(false),
                ..CameraChange::default()
            });
            let b = look.current();
            assert_eq!((b.shape, b.is_mirrored), (cornermark_core::camera::CameraShape::Square, false));
            assert_eq!(b.full_screen.len(), 1, "one closed full-screen span");
            r.settle_camera(GridPosition::TopRight);
            assert_eq!(look.current().position, GridPosition::TopRight);
        },
    );
    assert_eq!(lock(&store).value().recording.camera.position, GridPosition::TopRight, "the next recording starts there");
    let frames = decoded(&mp4s(&dir.join("Desktop"))[0]);
    // An unmirrored medium square at the top right: (518, 14, 108, 108), the marker at x ≈ 524…535.
    let last = frames.last().unwrap();
    assert!(near(last.pixel(530, 68), MARKER, 50), "{:?}", last.pixel(530, 68));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_camera_fills_the_panel_toggle_seam() {
    let store = store(false);
    let r = Recordings::new(store.clone(), services(&dir("seam"), Arc::default()));
    // A controller made without `install` has no panel toggles; `install` makes them.
    assert!(r.sources().is_none());
    let toggles = cornermark::recording::sources::SourceToggles::new(store.clone());
    toggles.set_access(RecordingSource::Camera, CameraServices::synthetic().access);
    toggles.toggle(RecordingSource::Camera);
    assert!(lock(&store).value().recording.camera.is_visible, "allowed: on");
    assert_eq!(toggles.state().on, [RecordingSource::Camera]);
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

#[test]
fn the_bubble_shows_over_the_area_and_a_click_fills_the_recording_with_the_camera() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = dir("bubble");
    let store = store(true);
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let one: Vec<DisplaySnapshot> = capture_synthetic::golden_displays().into_iter().filter(|d| d.geometry.id == 1).collect();
    let capture_services = CaptureServices {
        source: Arc::new(FakeScreenSource::new(one)),
        outputs: Arc::new(NoOutputs(dir.join("Desktop"))),
        screen_permission: Arc::new(|| true),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| {}),
        desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store.clone(), capture_services);
    let recordings = recording::install(&mut app, store.clone(), services(&dir, Arc::default()), Some(capturer));
    recordings.set_camera(CameraServices::synthetic());
    // The click changes no phase, so the look is watched while the app runs rather than read
    // from a status change that may come only after the recording ended.
    let full = Arc::new(Mutex::new(Vec::new()));
    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (seen, r, alive) = (full.clone(), recordings.clone(), running.clone());
    let watcher = std::thread::spawn(move || {
        while alive.load(std::sync::atomic::Ordering::SeqCst) {
            if let Some(look) = r.camera_look() {
                seen.lock().unwrap().push(look.is_full_screen());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    let url = format!("{}://record?display=1&x=0&y=0&width=640&height=360&style=video", cornermark::identity::current().url_scheme);
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{url}"}},
            {{"t": 0.2, "window": "recording-controls"}},
            {{"t": 0.2, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 0.6, "window": "recording-camera"}},
            {{"t": 0.7, "key": "recording.camera", "wait_s": 10, "type": "click"}},
            {{"t": 1.2, "type": "move", "x": 10, "y": 10}}]"#
    );
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--size", "600x400", "--realtime", "--tree", tree.to_str().unwrap()];
    app.args(args.map(String::from)).try_run().unwrap();
    running.store(false, std::sync::atomic::Ordering::SeqCst);
    watcher.join().unwrap();
    recordings.stop();
    wait_for(&recordings, Phase::Idle);
    assert!(full.lock().unwrap().contains(&true), "the click filled the recording with the camera");
    assert_eq!(mp4s(&dir.join("Desktop")).len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
