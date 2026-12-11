//! The golden seam: the F1 area captures (`fixtures/golden/capture/`), which Swift's
//! `AreaCompositor` cut from three synthetic displays, are reproduced through the fake screen
//! source and the Rust compositor.

use cornermark_capture::{Bitmap, ScreenSource, area, synthetic};
use cornermark_core::geometry::Rect;

/// A channel may differ this much where a piece is resampled (CoreGraphics' high-quality
/// interpolation is not reproduced bit for bit); pieces kept at their own scale must be exact.
const RESAMPLED_CHANNEL_TOLERANCE: u8 = 24;
/// Share of resampled pixels allowed past that tolerance: the edges of the 1 pt grid lines and
/// noise blocks, where bilinear and CoreGraphics' filter part most (measured 0.37% at most).
const RESAMPLED_SHARE: f64 = 0.01;

struct Case {
    name: String,
    rect: Rect,
    point_scale: Option<f64>,
    image: Option<String>,
}

fn cases() -> Vec<Case> {
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(synthetic::golden_dir().join("areas.json")).unwrap()).unwrap();
    json.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let r = &c["rect"];
            Case {
                name: c["name"].as_str().unwrap().to_owned(),
                rect: Rect::new(
                    r["x"].as_f64().unwrap(),
                    r["y"].as_f64().unwrap(),
                    r["width"].as_f64().unwrap(),
                    r["height"].as_f64().unwrap(),
                ),
                point_scale: c["pointScale"].as_f64(),
                image: c["image"].as_str().map(str::to_owned),
            }
        })
        .collect()
}

/// Cases where every piece keeps its display's scale, so no pixel is resampled.
fn exact(name: &str) -> bool {
    matches!(name, "inside-one-display" | "inside-retina-display" | "whole-display")
}

#[test]
fn every_f1_area_capture_is_reproduced_from_the_synthetic_displays() {
    let source = synthetic::golden_source();
    let displays = source.displays().unwrap();
    assert_eq!(displays.len(), 3);
    let cases = cases();
    assert_eq!(cases.len(), 8);
    for case in cases {
        let got = area::composite(&case.rect, &displays);
        match (&case.image, got) {
            (None, None) => assert_eq!(case.point_scale, None),
            (None, Some(_)) => panic!("{}: expected no capture", case.name),
            (Some(_), None) => panic!("{}: expected a capture, got none", case.name),
            (Some(file), Some(shot)) => {
                assert_eq!(Some(shot.point_scale), case.point_scale, "{}: point scale", case.name);
                let want = Bitmap::decode_png(&std::fs::read(synthetic::golden_dir().join(file)).unwrap()).unwrap();
                assert_eq!((shot.image.width(), shot.image.height()), (want.width(), want.height()), "{}: size", case.name);
                compare(&case.name, &shot.image, &want);
            }
        }
    }
}

fn compare(name: &str, got: &Bitmap, want: &Bitmap) {
    let pixels = got.rgba().chunks(4).zip(want.rgba().chunks(4));
    if exact(name) {
        let wrong = pixels.filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{name}: {wrong} pixels differ from Swift's");
        return;
    }
    // Transparent where Swift left the canvas empty (the gap between displays), opaque elsewhere.
    let mut far = 0;
    let mut total = 0;
    for (a, b) in pixels {
        total += 1;
        assert_eq!(a[3] == 0, b[3] == 0, "{name}: coverage differs");
        if a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > RESAMPLED_CHANNEL_TOLERANCE) {
            far += 1;
        }
    }
    let share = far as f64 / total as f64;
    assert!(share <= RESAMPLED_SHARE, "{name}: {:.2}% of pixels differ by more than {RESAMPLED_CHANNEL_TOLERANCE}", share * 100.0);
}
