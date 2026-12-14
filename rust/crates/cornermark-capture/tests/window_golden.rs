//! The golden seam for window and full-display captures: Swift's `FixtureScreenSource` cut two
//! windows from the F1 synthetic displays, with and without its drop shadow
//! (`fixtures/golden/capture/windows.json`); the Rust fake must hand out the same pictures. A
//! full-display capture through the fake is the display's own picture (`inputs/display-N.png`).

use cornermark_capture::{Bitmap, ScreenSource, WindowCaptureOptions, WindowSnapshot, synthetic};
use cornermark_core::geometry::Rect;

/// The shadow is a blur CoreGraphics draws its own way; a channel may differ this much
/// (measured 1 at most).
const SHADOW_CHANNEL_TOLERANCE: u8 = 2;

fn windows() -> Vec<(WindowSnapshot, bool, String)> {
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(synthetic::golden_dir().join("windows.json")).unwrap()).unwrap();
    json.as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let f = &w["frame"];
            let n = |v: &serde_json::Value| v.as_f64().unwrap();
            let window = WindowSnapshot {
                id: w["id"].as_u64().unwrap() as u32,
                title: w["appName"].as_str().unwrap().to_owned(),
                app_name: w["appName"].as_str().unwrap().to_owned(),
                frame: Rect::new(n(&f["x"]), n(&f["y"]), n(&f["width"]), n(&f["height"])),
            };
            (window, w["includeShadow"].as_bool().unwrap(), w["image"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn golden(file: &str) -> Bitmap {
    Bitmap::decode_png(&std::fs::read(synthetic::golden_dir().join(file)).unwrap()).unwrap()
}

/// The largest channel difference between two same-sized pictures.
fn worst(a: &Bitmap, b: &Bitmap) -> u8 {
    a.rgba().iter().zip(b.rgba()).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

#[test]
fn window_captures_through_the_fake_match_the_swift_fixtures() {
    let cases = windows();
    assert_eq!(cases.len(), 4, "two windows, each with and without the shadow");
    let source = synthetic::golden_source().with_windows(cases.iter().map(|c| c.0.clone()).collect());
    for (window, include_shadow, file) in cases {
        let got = source.window_image(&window, WindowCaptureOptions { include_shadow }).unwrap();
        let want = golden(&file);
        assert_eq!((got.width(), got.height()), (want.width(), want.height()), "{file}: size");
        if include_shadow {
            let diff = worst(&got, &want);
            assert!(diff <= SHADOW_CHANNEL_TOLERANCE, "{file}: a channel differs by {diff}");
        } else {
            assert_eq!(got, want, "{file}: the window's own pixels, exactly");
        }
    }
}

#[test]
fn a_full_display_capture_through_the_fake_is_the_display_s_picture() {
    let source = synthetic::golden_source();
    for id in [1, 2, 3] {
        let shot = source.display(id).unwrap();
        assert_eq!(shot.image, golden(&format!("inputs/display-{id}.png")), "display {id}");
    }
}
