//! Capture to card end to end through Rune's headless seam: the area shortcut opens the overlay
//! over the fake screen source, a scripted drag captures, the settings ask only for the card, so
//! a card appears (overlay `quick-access-0`); hovering it shows its buttons, and clicking Copy
//! and Save copies and saves the capture's pixels. A two-finger swipe toward the edge then
//! dismisses it. No real display is pictured and no permission is read.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Outputs;
use cornermark::capture::{self, Services as CaptureServices};
use cornermark::hot_keys;
use cornermark::quick_access::{self, CardActions, Screen, Services};
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark_capture::{Bitmap, FakeScreenSource, area, synthetic};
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

fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn exists(path: &Path) -> bool {
    wait_until(|| path.exists())
}

#[test]
fn a_capture_shows_a_card_whose_buttons_copy_and_save_and_a_swipe_dismisses_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-quick-access-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| v.after_capture = AfterCapture::SHOW_OVERLAY);
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
    let displays = synthetic::golden_displays();
    let capturer = capture::install(
        &mut app,
        store.clone(),
        CaptureServices {
            source: Arc::new(FakeScreenSource::new(displays.clone())),
            outputs: outputs.clone(),
            screen_permission: Arc::new(|| true),
            pointer: Arc::new(|| Some(Point::new(50.0, 350.0))),
            ask_permission: Arc::new(|| {}),
            desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
        },
    );
    let start = Instant::now();
    let cards = quick_access::install(
        &mut app,
        store,
        &capturer,
        Services {
            outputs: outputs.clone(),
            clock: Arc::new(move || start.elapsed().as_secs_f64()),
            screen: Arc::new(|| {
                Some(Screen { target: rune::DisplayTarget::Primary, size: (600.0, 400.0), visible: Rect::new(0.0, 0.0, 600.0, 400.0) })
            }),
            drag_folder: dir.join("drag"),
            actions: CardActions::unconnected(),
            timer: false,
        },
    );
    // The card is made off the UI thread once the capture is delivered: the first event on it
    // waits for it (up to 10 s) instead of assuming it is up by then.
    // The medium card is 220 × 150 with a 40pt shadow margin, so in the overlay's points the
    // card spans (40, 40)–(260, 190). Its row of 36pt buttons starts at (26, 47) in the card,
    // 44pt apart: Copy is centred at (84, 105), Save at (128, 105).
    let events = r#"[
        {"t": 0.1, "shortcut": "ctrl+alt+shift+2"},
        {"t": 0.6, "window": "capture-1", "type": "drag", "x": 100, "y": 50, "dx": 200, "dy": 150, "dur": 0.2},
        {"t": 1.6, "window": "quick-access-0", "key": "quickaccess.card", "wait_s": 10, "type": "move", "x": 150, "y": 160},
        {"t": 1.8, "window": "quick-access-0", "type": "click", "x": 84, "y": 105},
        {"t": 2.0, "window": "quick-access-0", "type": "click", "x": 128, "y": 105},
        {"t": 2.4, "window": "quick-access-0", "type": "wheel", "x": 150, "y": 160, "dx": 40, "dy": 1, "phase": "began"},
        {"t": 2.45, "window": "quick-access-0", "type": "wheel", "x": 150, "y": 160, "dx": 120, "dy": 0, "phase": "ended"},
        {"t": 2.7, "window": "quick-access-0", "type": "move", "x": 10, "y": 10}
    ]"#;
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400"];
    app.args(args.map(String::from)).try_run().unwrap();

    let want = area::composite(&Rect::new(100.0, 200.0, 200.0, 150.0), &displays).unwrap().image;
    let saved = dir.join("Desktop/Cornermark 2026-12-12 at 09.30.00.png");
    assert!(exists(&saved), "Save wrote the capture");
    assert_eq!(Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(), want, "the saved file holds the capture's pixels");
    assert!(wait_until(|| !outputs.copied.lock().unwrap().is_empty()), "Copy reached the clipboard");
    let copied = outputs.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 1, "only the card's Copy copied: the settings asked for the card alone");
    assert_eq!(Bitmap::decode_png(&copied[0]).unwrap(), want);
    assert!(cards.cards().is_empty(), "the swipe dismissed the card");
    assert_eq!(cards.recently_closed().len(), 1, "and it can be restored");
    std::fs::remove_dir_all(&dir).unwrap();
}
