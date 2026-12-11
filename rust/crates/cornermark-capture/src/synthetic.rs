//! Synthetic displays for tests and scripted runs: no screen is read.
//!
//! - [`golden_source`]: the three displays F1 wrote (`fixtures/golden/capture/displays.json` and
//!   `inputs/`): 600×400 @1x at the origin, 400×300 @2x to its right, 300×200 @1.5x above-left.
//! - [`pattern`]: a display of any size whose every pixel tells where it is, made in memory.

use std::path::PathBuf;

use cornermark_core::geometry::Rect;

use crate::{Bitmap, DisplayGeometry, DisplaySnapshot, FakeScreenSource};

/// `fixtures/golden/capture` in this checkout.
pub fn golden_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/capture"))
}

/// The F1 golden displays. Panics when the fixtures are missing (they are checked in).
pub fn golden_displays() -> Vec<DisplaySnapshot> {
    let dir = golden_dir();
    let text = std::fs::read_to_string(dir.join("displays.json")).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let json: serde_json::Value = serde_json::from_str(&text).expect("displays.json");
    json.as_array()
        .expect("a list of displays")
        .iter()
        .map(|d| {
            let f = &d["frame"];
            let n = |v: &serde_json::Value| v.as_f64().expect("a number");
            let file = dir.join(d["image"].as_str().expect("an image path"));
            let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            DisplaySnapshot {
                geometry: DisplayGeometry {
                    id: d["id"].as_u64().expect("an id") as u32,
                    frame: Rect::new(n(&f["x"]), n(&f["y"]), n(&f["width"]), n(&f["height"])),
                    scale: n(&d["scale"]),
                },
                image: Bitmap::decode_png(&bytes).expect("a PNG"),
            }
        })
        .collect()
}

/// A fake source serving [`golden_displays`].
pub fn golden_source() -> FakeScreenSource {
    FakeScreenSource::new(golden_displays())
}

/// A display at `frame` (global points) and `scale` whose picture is a red ramp left to right,
/// a green ramp top to bottom, blue = `id * 40`, with a dark line every 50 points. Opaque.
pub fn pattern(id: u32, frame: Rect, scale: f64) -> DisplaySnapshot {
    let w = (frame.width() * scale).round().max(1.0) as u32;
    let h = (frame.height() * scale).round().max(1.0) as u32;
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    let step = (50.0 * scale).round().max(1.0) as u32;
    for y in 0..h {
        for x in 0..w {
            if x % step == 0 || y % step == 0 {
                px.extend_from_slice(&[20, 20, 20, 255]);
            } else {
                px.extend_from_slice(&[(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, (id * 40 % 256) as u8, 255]);
            }
        }
    }
    DisplaySnapshot { geometry: DisplayGeometry { id, frame, scale }, image: Bitmap::new(w, h, px) }
}
