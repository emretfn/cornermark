//! Text recognition end to end through Rune's headless seam, over a fake display showing the
//! OCR fixture's three lines (`fixtures/golden/ocr/text-lines.png`):
//!
//! 1. An area capture shows a card; hovering it and clicking Copy Text recognizes the card's
//!    picture and copies its text; the card stays.
//! 2. The Capture Text shortcut (⌃⌥⇧7 in the dev build) opens the area overlay; the drag's picture is recognized and
//!    its text copied, and nothing else happens: no picture copied, nothing saved, no new card.
//!
//! On macOS the recognizer is Vision (through the platform crate); elsewhere, until W5, a stand-in
//! answers the fixture's lines. Either way the pictures it was handed are recorded and checked.
//! No real display is pictured and no permission is read.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Outputs;
use cornermark::capture::{self, Services as CaptureServices};
use cornermark::hot_keys;
use cornermark::quick_access::{self, CardSeams, Screen, Services};
use cornermark::settings::{AfterCapture, SettingsStore, SharedStore, lock, shared};
use cornermark::text_recognition::{self, Failure, Line, Recognition, Recognizer, SystemRecognizer, TextRecognition, TextSeam};
use cornermark_capture::{Bitmap, DisplaySnapshot, FakeScreenSource, area};
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::DisplayGeometry;

const LINES: &str = "Hello Cornermark OCR\nSecond line 12345\nThird line done";

#[derive(Default)]
struct Recorded {
    copied_png: Mutex<usize>,
    folder: PathBuf,
}

impl Outputs for Recorded {
    fn copy_png(&self, _png: &[u8]) -> bool {
        *self.copied_png.lock().unwrap() += 1;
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

/// Records each picture and answers with Vision on macOS, the fixture's lines elsewhere.
#[derive(Default)]
struct Watched {
    pictures: Mutex<Vec<Bitmap>>,
}

impl Recognizer for Watched {
    fn recognize(&self, picture: &Bitmap) -> Result<Recognition, Failure> {
        self.pictures.lock().unwrap().push(picture.clone());
        if cfg!(target_os = "macos") {
            return SystemRecognizer.recognize(picture);
        }
        let lines =
            LINES.lines().enumerate().map(|(i, t)| Line { text: t.into(), bounding_box: Rect::new(0.03, 0.7 - 0.3 * i as f64, 0.5, 0.2) });
        Ok(Recognition { lines: lines.collect(), qr_payloads: vec![] })
    }
}

fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn copy_text_on_a_card_and_capture_text_copy_the_pictures_text() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-text-flow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| v.after_capture = AfterCapture::SHOW_OVERLAY);
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);

    let png = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/ocr/text-lines.png");
    let picture = Bitmap::decode_png(&std::fs::read(png).unwrap()).unwrap();
    let (w, h) = (f64::from(picture.width()), f64::from(picture.height()));
    let displays =
        vec![DisplaySnapshot { geometry: DisplayGeometry { id: 1, frame: Rect::new(0.0, 0.0, w, h), scale: 1.0 }, image: picture.clone() }];

    let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
    let capturer = capture::install(
        &mut app,
        store.clone(),
        CaptureServices {
            source: Arc::new(FakeScreenSource::new(displays.clone())),
            outputs: outputs.clone(),
            screen_permission: Arc::new(|| true),
            pointer: Arc::new(|| Some(Point::new(50.0, 50.0))),
            ask_permission: Arc::new(|| {}),
            desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
        },
    );
    let recognizer = Arc::new(Watched::default());
    let copied: Arc<Mutex<Vec<String>>> = Arc::default();
    let into = copied.clone();
    let text = TextRecognition::new(
        text_recognition::Services {
            recognizer: recognizer.clone(),
            copy_text: Arc::new(move |t| {
                into.lock().unwrap().push(t.to_owned());
                true
            }),
        },
        capturer.huds(),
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
                Some(Screen { target: rune::DisplayTarget::Primary, size: (700.0, 400.0), visible: Rect::new(0.0, 0.0, 700.0, 400.0) })
            }),
            drag_folder: dir.join("drag"),
            seams: Arc::new(CardSeams { recognize_text: Some(Arc::new(TextSeam(text.clone()))), ..CardSeams::default() }),
            timer: false,
        },
    );
    text_recognition::install(&mut app, &capturer, &cards, text);

    // The medium card (220 × 150, 40pt shadow margin) lays out Copy, Save, Annotate, Copy Text,
    // Pin, Close 44pt apart from (84, 105) in the overlay's points: Copy Text is at (216, 105).
    let events = r#"[
        {"t": 0.1, "shortcut": "ctrl+alt+shift+2"},
        {"t": 0.6, "window": "capture-1", "type": "drag", "x": 2, "y": 2, "dx": 696, "dy": 234, "dur": 0.2},
        {"t": 1.6, "window": "quick-access-0", "type": "move", "x": 150, "y": 160},
        {"t": 1.8, "window": "quick-access-0", "type": "click", "x": 216, "y": 105},
        {"t": 4.0, "shortcut": "ctrl+alt+shift+7"},
        {"t": 4.5, "window": "capture-1", "type": "drag", "x": 4, "y": 4, "dx": 690, "dy": 228, "dur": 0.2},
        {"t": 8.0, "window": "quick-access-0", "type": "move", "x": 10, "y": 10}
    ]"#;
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "700x400"];
    app.args(args.map(String::from)).try_run().unwrap();

    assert!(wait_until(|| copied.lock().unwrap().len() == 2), "both recognitions copied text: {:?}", copied.lock().unwrap());
    assert_eq!(*copied.lock().unwrap(), [LINES, LINES], "the card's and the area's text, lines in reading order");
    let pictures = recognizer.pictures.lock().unwrap().clone();
    assert_eq!(pictures.len(), 2);
    let card_rect = Rect::new(2.0, h - 2.0 - 234.0, 696.0, 234.0);
    assert_eq!(pictures[0], area::composite(&card_rect, &displays).unwrap().image, "Copy Text recognized the card's picture");
    let area_rect = Rect::new(4.0, h - 4.0 - 228.0, 690.0, 228.0);
    assert_eq!(pictures[1], area::composite(&area_rect, &displays).unwrap().image, "Capture Text recognized the dragged area");
    let hud = capturer.last_hud().unwrap();
    assert_eq!((hud.message.as_str(), hud.symbol), ("Copied 54 characters", "text.viewfinder"));

    assert_eq!(cards.cards().len(), 1, "Copy Text leaves its card open, and Capture Text shows none");
    assert_eq!(*outputs.copied_png.lock().unwrap(), 0, "no picture was copied");
    assert!(!dir.join("Desktop").exists(), "nothing was saved");
    std::fs::remove_dir_all(&dir).unwrap();
}
