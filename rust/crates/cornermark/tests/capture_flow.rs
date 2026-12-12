//! Capture end to end through Rune's headless seam (area, window, full display): the capture shortcut (or link) opens
//! the overlay over the synthetic displays of the fake screen source, a scripted drag on a
//! display's pane selects an area, and releasing it copies and saves the area's pixels.
//! No real display is pictured and no permission is read: the fake answers everything.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Outputs;
use cornermark::capture::{self, Capturer, Services};
use cornermark::hot_keys;
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark_capture::{Bitmap, FakeScreenSource, ScreenSource, WindowCaptureOptions, WindowSnapshot, area, synthetic};
use cornermark_core::geometry::{Point, Rect};

#[derive(Default)]
struct Recorded {
    copied: Mutex<Vec<Vec<u8>>>,
    folder: PathBuf,
}

impl Outputs for Recorded {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.copied.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 9, 30, 0]
    }
    fn default_save_folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

struct Run {
    dir: PathBuf,
    outputs: Arc<Recorded>,
    asked: Arc<Mutex<u32>>,
    capturer: Capturer,
    source: Arc<FakeScreenSource>,
    result: Result<(), String>,
}

/// Runs the app headless with `events` over the fake `source`, saving into a temp folder.
fn run(name: &str, source: FakeScreenSource, permission: bool, events: &str) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-capture-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| v.after_capture = AfterCapture(AfterCapture::COPY.0 | AfterCapture::SAVE.0));
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
    let asked = Arc::new(Mutex::new(0));
    let counter = asked.clone();
    let source = Arc::new(source);
    let services = Services {
        source: source.clone(),
        outputs: outputs.clone(),
        screen_permission: Arc::new(move || permission),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(move || *counter.lock().unwrap() += 1),
        desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store, services);
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, outputs, asked, capturer, source, result }
}

fn wait_for(path: &Path) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// A drag on display 1's pane from (100, 50) to (300, 200), in its points from the top-left:
/// global y-up (100, 350) to (300, 200), so the area 100, 200, 200 × 150.
const DRAG: &str = r#"{"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 200, "dy": 150, "dur": 0.2}"#;

#[test]
fn the_area_shortcut_opens_the_overlay_and_a_drag_saves_and_copies_the_area() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(r#"[{{"t": 0.1, "shortcut": "ctrl+alt+shift+2"}}, {DRAG}]"#);
    let run = run("shortcut", FakeScreenSource::new(displays.clone()), true, &events);
    run.result.as_ref().unwrap();
    let saved = run.dir.join("Desktop").join("Cornermark 2026-12-12 at 09.30.00.png");
    assert!(wait_for(&saved), "no capture saved at {}", saved.display());
    let rect = Rect::new(100.0, 200.0, 200.0, 150.0);
    let want = area::composite(&rect, &displays).unwrap().image;
    let got = Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap();
    assert_eq!(got, want, "the saved file holds the area's frozen pixels");
    let copied = run.outputs.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 1);
    assert_eq!(Bitmap::decode_png(&copied[0]).unwrap(), want);
    assert_eq!(run.capturer.last_selection(), Some(rect));
    assert!(!run.capturer.is_open(), "the overlay closed");
    assert_eq!(run.capturer.last_hud().map(|h| h.message), Some("Saved Cornermark 2026-12-12 at 09.30.00.png".into()));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_capture_area_link_opens_the_same_overlay_and_escape_cancels_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let link = format!("{}://capture-area", cornermark::identity::current().url_scheme);
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.6, "window": "capture-1", "type": "move", "x": 200, "y": 100}},
            {{"t": 0.7, "window": "capture-1", "type": "key", "name": "Escape"}},
            {{"t": 0.9, "window": "capture-1", "type": "move", "x": 210, "y": 110}}]"#
    );
    let run = run("link", synthetic::golden_source(), true, &events);
    run.result.as_ref().unwrap();
    assert!(!run.capturer.is_open(), "Escape closed the overlay");
    std::thread::sleep(Duration::from_millis(200));
    assert!(run.outputs.copied.lock().unwrap().is_empty(), "nothing captured");
    assert_eq!(std::fs::read_dir(&run.dir).unwrap().count(), 2, "only the script and tree in the folder");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn without_screen_recording_the_permission_is_explained_and_nothing_is_pictured() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let source = synthetic::golden_source();
    let events = r#"[{"t": 0.1, "shortcut": "ctrl+alt+shift+2"}]"#;
    let run = run("permission", source, false, events);
    run.result.as_ref().unwrap();
    assert_eq!(*run.asked.lock().unwrap(), 1, "the permission window opened");
    assert!(!run.capturer.is_open());
    assert!(run.source.calls().is_empty(), "the screen was never asked: {:?}", run.source.calls());
    std::fs::remove_dir_all(&run.dir).unwrap();
}

/// Notes (on display 1) behind Terminal, front to back, as the selection fixtures have them.
fn windows() -> Vec<WindowSnapshot> {
    vec![
        WindowSnapshot { id: 12, title: "Terminal".into(), app_name: "Terminal".into(), frame: Rect::new(200.0, 120.0, 300.0, 200.0) },
        WindowSnapshot { id: 11, title: "Notes".into(), app_name: "Notes".into(), frame: Rect::new(40.0, 60.0, 260.0, 200.0) },
    ]
}

#[test]
fn the_capture_window_link_highlights_the_hovered_window_and_a_click_saves_it_with_its_shadow() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let link = format!("{}://capture-window", cornermark::identity::current().url_scheme);
    // Pane points from the top-left: (100, 300) is global (100, 100), on Notes only.
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.6, "window": "capture-1", "type": "move", "x": 300, "y": 150}},
            {{"t": 0.7, "window": "capture-1", "type": "move", "x": 100, "y": 300}},
            {{"t": 0.8, "window": "capture-1", "type": "click", "x": 100, "y": 300}}]"#
    );
    let source = synthetic::golden_source().with_windows(windows());
    let run = run("window", source, true, &events);
    run.result.as_ref().unwrap();
    let saved = run.dir.join("Desktop").join("Cornermark 2026-12-12 at 09.30.00.png");
    assert!(wait_for(&saved), "no capture saved at {}", saved.display());
    let want = run.source.window_image(&windows()[1], WindowCaptureOptions { include_shadow: true }).unwrap();
    assert_eq!(Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(), want, "Notes by itself, with its shadow");
    assert!(!run.capturer.is_open());
    let calls = run.source.calls();
    assert_eq!(calls[..2], ["displays", "windows"], "{calls:?}");
    assert!(calls.contains(&"window_image 11".to_owned()), "{calls:?}");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_capture_fullscreen_link_saves_the_display_under_the_pointer_without_an_overlay() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let link = format!("{}://capture-fullscreen", cornermark::identity::current().url_scheme);
    let events = format!(r#"[{{"t": 0.1, "open_url": "{link}"}}, {{"t": 0.6, "type": "move", "x": 1, "y": 1}}]"#);
    let displays = synthetic::golden_displays();
    let run = run("fullscreen", FakeScreenSource::new(displays.clone()), true, &events);
    run.result.as_ref().unwrap();
    let saved = run.dir.join("Desktop").join("Cornermark 2026-12-12 at 09.30.00.png");
    assert!(wait_for(&saved), "no capture saved at {}", saved.display());
    let golden = synthetic::golden_dir().join("inputs/display-1.png");
    assert_eq!(
        Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(),
        Bitmap::decode_png(&std::fs::read(golden).unwrap()).unwrap(),
        "the pointer (50, 350) is on display 1"
    );
    assert!(!run.capturer.is_open(), "no overlay opened");
    assert_eq!(run.source.calls(), ["displays"]);
    std::fs::remove_dir_all(&run.dir).unwrap();
}
