//! Scrolling capture end to end through Rune's headless seam, on the wall clock (`--realtime`)
//! so the poller's real interval lines up with the script: the scrolling link opens the overlay
//! over the fake screen source, a drag picks a test-owned window that scrolls by itself on the
//! fake display, the HUD's Done ends it, and one stitched PNG of the window's whole page is
//! saved and copied. No real display is pictured, no scroll event is posted anywhere.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Outputs;
use cornermark::capture::scrolling::HUD_NAME;
use cornermark::capture::{self, Capturer, Services};
use cornermark::hot_keys;
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark_capture::synthetic::{self, ScrollingWindow};
use cornermark_capture::{Bitmap, FakeScreenSource};
use cornermark_core::document::CaptureKind;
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
    capturer: Capturer,
    source: Arc<FakeScreenSource>,
    /// The kind and size of every capture delivered (what the Quick Access card hears).
    delivered: Arc<Mutex<Vec<(CaptureKind, u32, u32)>>>,
}

/// A 200×150 pt window at x 100, top 50 of display 1 (600×400 @1x), whose 600 px page moves up
/// 100 px with every fresh picture of the display.
fn window() -> ScrollingWindow {
    let display = synthetic::golden_displays().into_iter().find(|d| d.geometry.id == 1).unwrap();
    ScrollingWindow { display, frame: Rect::new(100.0, 200.0, 200.0, 150.0), page: synthetic::page(200, 600, 3), step: 100 }
}

fn run(name: &str, events: &str) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-scroll-flow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| v.after_capture = AfterCapture(AfterCapture::COPY.0 | AfterCapture::SAVE.0));
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
    let source = Arc::new(FakeScreenSource::new(synthetic::golden_displays()).with_live_frames(window().live()));
    let services = Services {
        source: source.clone(),
        outputs: outputs.clone(),
        screen_permission: Arc::new(|| true),
        pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| panic!("the permission is granted")),
        desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store, services);
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let heard = delivered.clone();
    capturer.on_delivered(move |shot, _| heard.lock().unwrap().push((shot.kind, shot.image.width(), shot.image.height())));
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let args = ["--script", script.to_str().unwrap(), "--realtime", "--size", "600x400"];
    app.args(args.map(String::from)).try_run().unwrap();
    Run { dir, outputs, capturer, source, delivered }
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

fn opening() -> String {
    let link = format!("{}://scrolling", cornermark::identity::current().url_scheme);
    format!(
        r#"{{"t": 0.1, "open_url": "{link}"}},
           {{"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 200, "dy": 150, "dur": 0.2}}"#
    )
}

#[test]
fn a_scrolling_capture_of_a_test_owned_window_saves_one_stitched_png() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    // Six polls (0.15 s apart) bring the page's end into view; Done comes well after, with room
    // for a slow machine (CI's software renderer) that opens the overlay late.
    let events = format!(r#"[{}, {{"t": 15.0, "window": "{HUD_NAME}", "key": "scroll.done", "type": "click", "wait_s": 5}}]"#, opening());
    let run = run("done", &events);
    let saved = run.dir.join("Desktop").join("Cornermark 2026-12-12 at 09.30.00.png");
    assert!(wait_for(&saved), "no capture saved at {}", saved.display());
    let page = window().page;
    let got = Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap();
    assert_eq!((got.width(), got.height()), (200, 600), "the whole page, once; polled {:?}", run.source.calls());
    assert_eq!(got, page, "the saved PNG is the window's page, stitched exactly");
    let copied = run.outputs.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 1, "one picture copied");
    assert_eq!(Bitmap::decode_png(&copied[0]).unwrap(), page);
    assert!(!run.capturer.is_open(), "the overlay closed");
    assert_eq!(*run.delivered.lock().unwrap(), [(CaptureKind::Scrolling, 200, 600)], "delivered once, as a scrolling capture");
    let calls = run.source.calls();
    assert_eq!(calls.first().map(String::as_str), Some("displays"));
    assert!(calls[1..].iter().all(|c| c == "display 1"), "only the area's display is polled: {calls:?}");
    assert!(calls.len() >= 7, "the page's end was reached before Done: {calls:?}");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn escape_in_the_scrolling_hud_cancels_and_stops_polling() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(
        r#"[{}, {{"t": 1.2, "window": "{HUD_NAME}", "type": "key", "name": "Escape"}}, {{"t": 2.0, "window": "{HUD_NAME}", "type": "move", "x": 1, "y": 1}}]"#,
        opening()
    );
    let run = run("escape", &events);
    assert!(!run.capturer.is_open(), "Escape closed the capture");
    let polls = run.source.calls().len();
    assert!(polls >= 2, "the area was polled before Escape: {:?}", run.source.calls());
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(run.source.calls().len(), polls, "polling stopped");
    assert!(run.outputs.copied.lock().unwrap().is_empty(), "nothing captured");
    assert!(run.delivered.lock().unwrap().is_empty(), "nothing delivered");
    assert!(!run.dir.join("Desktop").exists(), "nothing saved");
    std::fs::remove_dir_all(&run.dir).unwrap();
}
