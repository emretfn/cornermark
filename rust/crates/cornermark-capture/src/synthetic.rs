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

/// A tall page whose every row is different noise (a 64-bit LCG seeded with `seed`), so any
/// stretch of it says exactly where it is. Opaque.
pub fn page(width: u32, height: u32, seed: u64) -> Bitmap {
    let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
    let mut px = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..width as usize * height as usize {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let [r, g, b, ..] = (state >> 32).to_le_bytes();
        px.extend_from_slice(&[r, g, b, 255]);
    }
    Bitmap::new(width, height, px)
}

/// A scrolling window the test owns, drawn into a fake display's picture: `page` shows through
/// the window's `frame` (global points) and moves up `step` pixels with every fresh capture of
/// the display, until its end is in view. Nothing real is scrolled or pictured.
#[derive(Clone, Debug)]
pub struct ScrollingWindow {
    pub display: DisplaySnapshot,
    pub frame: Rect,
    /// As wide as the window in pixels and at least as tall.
    pub page: Bitmap,
    pub step: u32,
}

impl ScrollingWindow {
    /// The window's `[x, y, width, height]` in the display's pixels.
    pub fn pixels(&self) -> [u32; 4] {
        crate::area::pixel_rect(&self.frame, &self.display).expect("the window is on its display")
    }

    /// How far the page has scrolled at fresh capture `call`.
    pub fn offset(&self, call: usize) -> u32 {
        let [_, _, _, h] = self.pixels();
        (call as u32).saturating_mul(self.step).min(self.page.height() - h)
    }

    /// The display's picture at fresh capture `call`.
    pub fn picture(&self, call: usize) -> Bitmap {
        let [x, y, w, h] = self.pixels();
        assert_eq!(w, self.page.width(), "the page fills the window's width");
        let offset = self.offset(call) as usize;
        let screen = &self.display.image;
        let stride = screen.width() as usize * 4;
        let mut px = screen.rgba().to_vec();
        for row in 0..h as usize {
            let src = (offset + row) * w as usize * 4;
            let dst = (y as usize + row) * stride + x as usize * 4;
            px[dst..dst + w as usize * 4].copy_from_slice(&self.page.rgba()[src..src + w as usize * 4]);
        }
        Bitmap::new(screen.width(), screen.height(), px)
    }

    /// Live frames for [`FakeScreenSource::with_live_frames`]: the window's display scrolls,
    /// every other display stays as it is.
    pub fn live(self) -> crate::LiveFrame {
        Box::new(move |id, call| (id == self.display.geometry.id).then(|| self.picture(call)))
    }
}
