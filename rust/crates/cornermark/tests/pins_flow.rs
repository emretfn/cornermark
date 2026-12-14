//! Pins through Rune's headless seam: two pins' overlays (`pin-0`, `pin-1`) get scripted input.
//! A click gives the first the keys, the right arrow nudges it, dragging the picture moves it, a
//! two-finger scroll zooms it; hovering the second shows its close button, which closes it. A locked third pin lets the
//! pointer through: hovering and clicking its close button's place does nothing. No
//! real display, input or permission is touched.

use std::sync::Arc;

use cornermark::capture::output::Outputs;
use cornermark::pins::Services;
use cornermark::quick_access::Screen;
use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;

struct NoClipboard;

impl Outputs for NoClipboard {
    fn copy_png(&self, _: &[u8]) -> bool {
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 9, 30, 0]
    }
    fn default_save_folder(&self) -> std::path::PathBuf {
        std::env::temp_dir()
    }
}

#[test]
fn a_pin_takes_keys_drags_zooms_and_closes_from_its_overlay() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut app = cornermark::app();
    let huds = cornermark::hud::Huds::new(app.handle());
    let screen =
        || Some(Screen { target: rune::DisplayTarget::Primary, size: (1440.0, 900.0), visible: Rect::new(0.0, 70.0, 1440.0, 805.0) });
    let pins = cornermark::pins::install(
        &mut app,
        huds,
        Services { outputs: Arc::new(NoClipboard), screen: Arc::new(screen), displays: Arc::new(Vec::new) },
    );
    let first = pins.pin(Bitmap::filled(400, 300, [77, 153, 230, 255]), 1.0).unwrap();
    let second = pins.pin(Bitmap::filled(100, 80, [230, 120, 40, 255]), 1.0).unwrap();
    let locked = pins.pin(Bitmap::filled(100, 80, [40, 200, 120, 255]), 1.0).unwrap();
    pins.set_locked(locked, true);
    assert_eq!(pins.frame(first), Some(Rect::new(520.0, 323.0, 400.0, 300.0)));

    // The overlays add a 24pt shadow margin: the first's picture spans (24, 24)–(424, 324). The
    // second's close button, 22pt at 6pt from the picture's top-left, is centred at (41, 41).
    let events = r#"[
        {"t": 0.3, "window": "pin-0", "type": "click", "x": 200, "y": 150},
        {"t": 0.4, "window": "pin-0", "type": "key", "name": "ArrowRight"},
        {"t": 0.6, "window": "pin-0", "type": "drag", "x": 200, "y": 150, "dx": 50, "dy": 20, "dur": 0.2},
        {"t": 1.0, "window": "pin-0", "type": "wheel", "x": 200, "y": 150, "dx": 0, "dy": 10},
        {"t": 1.2, "window": "pin-1", "type": "move", "x": 60, "y": 60},
        {"t": 1.4, "window": "pin-1", "type": "click", "x": 41, "y": 41},
        {"t": 1.6, "window": "pin-2", "type": "move", "x": 60, "y": 60},
        {"t": 1.7, "window": "pin-2", "type": "click", "x": 41, "y": 41}
    ]"#;
    let dir = std::env::temp_dir().join(format!("cornermark-pins-flow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    app.args(["--script", script.to_str().unwrap(), "--size", "600x400"].map(String::from)).try_run().unwrap();

    // Right arrow: x + 1. Drag: + (50, -20) in y-up points. Scroll of 10 points: zoom by
    // e^0.04 about the centre (771, 453), on whole points.
    assert_eq!(pins.frame(first), Some(Rect::new(562.0, 296.0, 418.0, 314.0)));
    assert_eq!(pins.ids(), vec![first, locked], "the second pin's close button closed it; the locked pin took no click");
    let _ = second;
    std::fs::remove_dir_all(&dir).unwrap();
}
