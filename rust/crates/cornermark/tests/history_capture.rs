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
    editors: cornermark::editor::Editors,
    result: Result<(), String>,
}

/// Runs the app headless with `events` over the fake `source`, saving into a temp folder.
fn run(name: &str, source: FakeScreenSource, permission: bool, events: &str) -> Run {
    run_with(name, source, permission, events, |_| {})
}

/// [`run`], with `before` called on the history folder once it exists and before the app runs.
fn run_with(name: &str, source: FakeScreenSource, permission: bool, events: &str, before: impl FnOnce(&Path)) -> Run {
    run_after(name, source, permission, events, AfterCapture(AfterCapture::COPY.0 | AfterCapture::SAVE.0), before)
}

/// [`run_with`], with the After capture settings `after`.
fn run_after(name: &str, source: FakeScreenSource, permission: bool, events: &str, after: AfterCapture, before: impl FnOnce(&Path)) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-capture-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| v.after_capture = after);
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
        actions: history::HistoryActions::unconnected(),
    };
    let history = history::install(&mut app, store, &capturer, None, dir.join("History"), history_services);
    let editors = cornermark::editor::Editors::new(app.handle(), cornermark::editor::window::Services::inert());
    cornermark::editor::open_after_capture(&capturer, &editors);
    before(&dir.join("History"));
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, outputs, asked, history, editors, result }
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
    // The entry is written first; the copy follows it.
    while run.outputs.copied.lock().unwrap().is_empty() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(run.outputs.copied.lock().unwrap().len(), 1, "copy still ran");
    // The menu panel's recents read it.
    assert_eq!(history.recent().len(), 1);
    std::fs::remove_dir_all(&run.dir).unwrap();
}

/// Swift `handleCaptured` writes the history entry first and stops when it cannot: nothing is
/// copied or saved, and the HUD says the capture could not be stored.
#[cfg(unix)]
#[test]
fn a_capture_history_cannot_store_is_neither_copied_nor_saved() {
    use std::os::unix::fs::PermissionsExt;
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(r#"[{{"t": 0.1, "shortcut": "ctrl+alt+shift+2"}}, {DRAG}]"#);
    let read_only = |folder: &Path| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let run = run_with("history-refused", FakeScreenSource::new(displays), true, &events, read_only);
    run.result.as_ref().unwrap();
    let history = run.history.as_ref().expect("history opened its folder");
    let start = Instant::now();
    while history.last_hud().is_none() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(history.last_hud().map(|h| h.message), Some("Could not store the capture".to_owned()));
    assert!(history.list(&CaptureFilter::default()).is_empty());
    assert!(run.outputs.copied.lock().unwrap().is_empty(), "nothing copied");
    assert!(!run.dir.join("Desktop").exists(), "nothing saved");
    std::fs::set_permissions(run.dir.join("History"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&run.dir).unwrap();
}

/// The editor opened after a capture edits its history entry (Swift `openEditor(record)`), so
/// the edit is stored with it, and the entry has one editor.
#[test]
fn the_editor_opened_after_a_capture_edits_its_history_entry() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let displays = synthetic::golden_displays();
    let events = format!(r#"[{{"t": 0.1, "shortcut": "ctrl+alt+shift+2"}}, {DRAG}, {{"t": 1.5, "type": "move", "x": 5, "y": 5}}]"#);
    let run = run_after("history-editor", FakeScreenSource::new(displays), true, &events, AfterCapture::OPEN_EDITOR, |_| {});
    run.result.as_ref().unwrap();
    let history = run.history.as_ref().expect("history opened its folder");
    let records = history.list(&CaptureFilter::default());
    assert_eq!(records.len(), 1);
    assert!(run.editors.editor_of(records[0].id).is_some(), "the editor is open on the entry");
    assert_eq!(run.editors.opened(), 1);
    std::fs::remove_dir_all(&run.dir).unwrap();
}
