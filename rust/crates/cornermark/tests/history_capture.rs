//! A capture lands in history (C8): the area shortcut, a scripted drag over the fake screen
//! source's synthetic displays, and the delivered capture is listed in a history folder of the
//! test's own, with its picture. No real display is pictured and no permission is read.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Outputs;
use cornermark::capture::{self, Capturer, Services};
use cornermark::history;
use cornermark::hot_keys;
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark_capture::{Bitmap, FakeScreenSource, area, synthetic};
use cornermark_core::capture_store::CaptureFilter;
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Point;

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
    history: Option<history::History>,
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
    let capturer: Capturer = capture::install(&mut app, store.clone(), services);
    let history_services = history::Services {
        clock: Arc::new(history::unix_now),
        local: Arc::new(|t| cornermark_platform::local_time(t).0),
        copy_png: Arc::new(|_| true),
        copy_file: Arc::new(|_| true),
        seams: Arc::new(history::NotYet),
    };
    let history = history::install(&mut app, store, &capturer, None, dir.join("History"), history_services);
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, outputs, asked, history, result }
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
fn a_delivered_capture_is_listed_in_history_with_its_picture() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(r#"[{{"t": 0.1, "shortcut": "ctrl+alt+shift+2"}}, {DRAG}]"#);
    let run = run("history", FakeScreenSource::new(displays.clone()), true, &events);
    run.result.as_ref().unwrap();
    assert_eq!(*run.asked.lock().unwrap(), 0);
    let history = run.history.as_ref().expect("history opened its folder");
    let index = run.dir.join("History").join("index.json");
    assert!(wait_for(&index), "no history index");
    let start = Instant::now();
    while history.list(&CaptureFilter::default()).is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let records = history.list(&CaptureFilter::default());
    assert_eq!(records.len(), 1);
    let r = &records[0];
    assert_eq!(r.kind, CaptureKind::Area);
    assert_eq!((r.pixel_size.width, r.pixel_size.height), (200.0, 150.0));
    assert_eq!(r.point_scale, 1.0);
    let want = area::composite(&cornermark_core::geometry::Rect::new(100.0, 200.0, 200.0, 150.0), &displays).unwrap().image;
    let stored = Bitmap::decode_png(&std::fs::read(history.store().paths(r).image).unwrap()).unwrap();
    assert_eq!(stored, want, "history keeps the captured pixels");
    assert_eq!(run.outputs.copied.lock().unwrap().len(), 1, "copy still ran");
    // The menu panel's recents read it.
    assert_eq!(history.recent().len(), 1);
    std::fs::remove_dir_all(&run.dir).unwrap();
}
