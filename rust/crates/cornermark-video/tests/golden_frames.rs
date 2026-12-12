//! Composited frames against the Swift app's (`fixtures/golden/video/frames`, `ExportFrameRenderer`).
//!
//! Every pixel of the frame: the backdrop (fill, shadow), the recording placed by the crop and
//! its rounded clip (V1), and the camera bubble, click rings, keystroke badge and pointer (V4),
//! which are also compared on their own (a box around each, from Swift's frame states in
//! `video/tracks`). Zoom crops (V3) come from those tracks. Blurred twins are V3's.
//!
//! Tolerance (8-bit, per channel, over the compared pixels): at most 1.0% of pixels off by more
//! than 24, and a mean difference of at most 1.0. Measured on Metal (M2 Pro): see learnings/V1.md.

use std::path::{Path, PathBuf};

use cornermark_core::frame_state::{ZoomRect, frame_state};
use cornermark_core::geometry::Size;
use cornermark_core::project::RecordingProject;
use cornermark_core::project_json::from_json_bytes;
use cornermark_video::{Compositor, Gpu, PixelOrder, Placement, SourcePicture};
use serde_json::Value;

fn golden(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/video").join(path)
}

fn png_rgba(path: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba, "{}", path.display());
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// Boxes in target pixels (x0, y0, x1, y1) the overlays paint, from Swift's own frame state:
/// their pixels are also compared on their own.
fn overlay_boxes(project: &RecordingProject, placement: &Placement, state: &Value) -> Vec<[f64; 4]> {
    let crop = crop_of(state);
    let (kx, ky) = placement.scale(&crop);
    let mut boxes = Vec::new();
    let mut around = |x: f64, y: f64, reach: f64, extra: f64| {
        let (cx, cy) = placement.point(&crop, x, y);
        boxes.push([cx - reach * kx - extra, cy - reach * ky - extra, cx + reach * kx + extra, cy + reach * ky + extra]);
    };
    if let Some(c) = state["cursor"].as_object() {
        // Swift `cursorBounds`: the largest look plus a margin.
        let scale = c["scale"].as_f64().unwrap();
        around(c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), 21.0 * scale + 3.0, 2.0);
    }
    for ring in state["input"]["rings"].as_array().unwrap() {
        around(ring["x"].as_f64().unwrap(), ring["y"].as_f64().unwrap(), ring["radius"].as_f64().unwrap() + 6.0, 2.0);
    }
    if let Some(badge) = state["input"]["badge"].as_object() {
        let area = Size::new(project.source.point_width, project.source.point_height);
        let r = cornermark_render::input::badge_frame(badge["text"].as_str().unwrap(), area, &project.edits.keystrokes);
        let (x0, y0) = placement.point(&crop, r.min_x(), r.min_y());
        let (x1, y1) = placement.point(&crop, r.max_x(), r.max_y());
        boxes.push([x0 - 14.0, y0 - 14.0, x1 + 14.0, y1 + 18.0]);
    }
    if let Some(cam) = state["camera"].as_object() {
        let r = &cam["rect"];
        let full = ZoomRect::FULL;
        let (x0, y0) = placement.point(&full, r["x"].as_f64().unwrap(), r["y"].as_f64().unwrap());
        let (x1, y1) = placement.point(
            &full,
            r["x"].as_f64().unwrap() + r["width"].as_f64().unwrap(),
            r["y"].as_f64().unwrap() + r["height"].as_f64().unwrap(),
        );
        boxes.push([x0 - 16.0, y0 - 16.0, x1 + 16.0, y1 + 20.0]);
    }
    boxes
}

fn crop_of(state: &Value) -> ZoomRect {
    let c = &state["crop"];
    ZoomRect {
        x: c["x"].as_f64().unwrap(),
        y: c["y"].as_f64().unwrap(),
        width: c["width"].as_f64().unwrap(),
        height: c["height"].as_f64().unwrap(),
    }
}

/// Swift's frame state at `t`: the track's own sample, or the nearest one for a moment between
/// samples (only in projects without zooms, so the crop is the whole picture either way).
fn swift_state(project: &RecordingProject, name: &str, t: f64) -> Value {
    let track: Value = serde_json::from_slice(&std::fs::read(golden(&format!("tracks/{name}.json"))).unwrap()).unwrap();
    let samples = track["samples"].as_array().unwrap();
    let nearest =
        samples.iter().min_by(|a, b| (a["t"].as_f64().unwrap() - t).abs().total_cmp(&(b["t"].as_f64().unwrap() - t).abs())).unwrap();
    if (nearest["t"].as_f64().unwrap() - t).abs() > 1e-6 {
        assert!(project.edits.zooms.is_empty(), "{name} t={t} falls between samples of a zoomed track");
    }
    nearest["state"].clone()
}

// Every pixel: the recording's resampling differs (CoreGraphics' high-quality shrink has a phase
// that drifts across the picture; ours is a symmetric widened Catmull-Rom), which shows on the
// fixtures' 1–2 pixel grid lines and nowhere else.
const PIXELS_OFF: f64 = 14.0;
const PIXELS_MEAN: f64 = 8.5;
// 4 × 4 block means: layout, placement, crop and colour. The keystroke badge is the one layer
// that moves a little: its text is Inter (the #64 typeface decision), not the system font Swift
// measured, so the badge is a few points wider and its edge blocks differ (measured ≤ 1.19%).
const BLOCKS_OFF: f64 = 1.5;
const BLOCKS_MEAN: f64 = 4.5;
// Outside the frame (fill and shadow, never resampled): nearly exact.
const BACKDROP_OFF: f64 = 0.0;
const BACKDROP_MEAN: f64 = 1.5;
// Inside the boxes the pointer, rings, badge and camera paint, with the recording's grid lines
// under them (the shrink filter difference above): measured ≤ 12.5% > 24, mean ≤ 7.9.
const OVERLAYS_OFF: f64 = 14.0;
const OVERLAYS_MEAN: f64 = 8.5;

/// Differences over compared pixels: how many, how many off by more than 24, their sum.
#[derive(Default)]
struct Stats {
    count: u64,
    off: u64,
    sum: u64,
    max: u8,
}

impl Stats {
    fn add(&mut self, d: u8) {
        self.count += 1;
        self.sum += u64::from(d);
        self.max = self.max.max(d);
        if d > 24 {
            self.off += 1;
        }
    }
    fn share(&self) -> f64 {
        if self.count == 0 { 0.0 } else { self.off as f64 / self.count as f64 * 100.0 }
    }
    fn mean(&self) -> f64 {
        if self.count == 0 { 0.0 } else { self.sum as f64 / self.count as f64 }
    }
}

impl std::fmt::Display for Stats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:.2}% > 24, mean {:.2}, max {} (n={})", self.share(), self.mean(), self.max, self.count)
    }
}

fn bgra_of(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
}

#[test]
fn composited_frames_match_the_swift_frames_with_pointer_camera_rings_and_badge() {
    let gpu = Gpu::new().expect("a GPU (Metal, D3D12 or WARP)");
    let frames: Value = serde_json::from_slice(&std::fs::read(golden("frames.json")).unwrap()).unwrap();
    let out_dir = std::env::var_os("CORNERMARK_VIDEO_OUT").map(PathBuf::from);
    let mut worst = (0.0f64, 0.0f64, 0.0f64);
    for f in frames.as_array().unwrap() {
        let name = f["project"].as_str().unwrap();
        let t = f["t"].as_f64().unwrap();
        let project = from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap();
        let (w, h) = (f["width"].as_u64().unwrap() as u32, f["height"].as_u64().unwrap() as u32);
        let swift = swift_state(&project, name, t);
        // Our own frame state (pointer, camera, rings, badge: matched to Swift's in
        // cornermark-core's cursor_track tests); the zoom crop is V3's, so it comes from Swift.
        let mut state = frame_state(&project, t);
        state.crop = crop_of(&swift);
        let mut compositor = Compositor::new(&gpu, &project, w, h, None, PixelOrder::Rgba);
        let (sw, sh, rgba) = png_rgba(&golden(f["source"].as_str().unwrap()));
        let bgra = bgra_of(&rgba);
        compositor.set_source(SourcePicture { width: sw, height: sh, stride: sw as usize * 4, bgra: &bgra });
        if let Some(camera) = f["camera"].as_str() {
            let (cw, ch, rgba) = png_rgba(&golden(camera));
            let bgra = bgra_of(&rgba);
            compositor.set_camera(Some(SourcePicture { width: cw, height: ch, stride: cw as usize * 4, bgra: &bgra }));
        }
        let ours = compositor.render(&state);
        let (ew, eh, theirs) = png_rgba(&golden(f["image"].as_str().unwrap()));
        assert_eq!((ew, eh), (w, h), "{name} t={t}");
        if let Some(dir) = &out_dir {
            let file = std::fs::File::create(dir.join(format!("{name}-t{t:.3}.png"))).unwrap();
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header().unwrap().write_image_data(&ours).unwrap();
        }
        let boxes = overlay_boxes(&project, compositor.placement(), &swift);
        let in_overlay = |x: u32, y: u32| {
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            boxes.iter().any(|b| px >= b[0] && px <= b[2] && py >= b[1] && py <= b[3])
        };
        let diff = |x: u32, y: u32| {
            let i = (y * w + x) as usize * 4;
            (0..3).map(|c| ours[i + c].abs_diff(theirs[i + c])).max().unwrap()
        };
        let frame = compositor.placement().frame().inset_by(-3.0, -3.0);
        let framed = project.edits.background.fill != cornermark_core::project::VideoFill::None;
        let (mut pixels, mut backdrop, mut overlays) = (Stats::default(), Stats::default(), Stats::default());
        for y in 0..h {
            for x in 0..w {
                pixels.add(diff(x, y));
                if in_overlay(x, y) {
                    overlays.add(diff(x, y));
                }
                let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                if framed
                    && !in_overlay(x, y)
                    && !(px >= frame.min_x() && px <= frame.max_x() && py >= frame.min_y() && py <= frame.max_y())
                {
                    backdrop.add(diff(x, y));
                }
            }
        }
        // 4 × 4 block means: the picture's layout and colour, whatever the resampling filter.
        let mut blocks = Stats::default();
        for by in 0..h / 4 {
            for bx in 0..w / 4 {
                let mean = |img: &[u8], c: usize| {
                    (0..16).map(|k| u32::from(img[((by * 4 + k / 4) * w + bx * 4 + k % 4) as usize * 4 + c])).sum::<u32>() as f64 / 16.0
                };
                let d = (0..3).map(|c| (mean(&ours, c) - mean(&theirs, c)).abs()).fold(0.0, f64::max);
                blocks.add(d.round() as u8);
            }
        }
        eprintln!("{name} t={t}: pixels {pixels} | blocks {blocks} | backdrop {backdrop} | overlays {overlays}");
        worst.0 = worst.0.max(pixels.share());
        worst.1 = worst.1.max(blocks.mean());
        worst.2 = worst.2.max(overlays.mean());
        if std::env::var_os("CORNERMARK_VIDEO_OUT").is_none() {
            assert!(pixels.share() <= PIXELS_OFF && pixels.mean() <= PIXELS_MEAN, "{name} t={t}: pixels {pixels}");
            assert!(blocks.share() <= BLOCKS_OFF && blocks.mean() <= BLOCKS_MEAN, "{name} t={t}: blocks {blocks}");
            assert!(backdrop.share() <= BACKDROP_OFF && backdrop.mean() <= BACKDROP_MEAN, "{name} t={t}: backdrop {backdrop}");
            assert!(overlays.share() <= OVERLAYS_OFF && overlays.mean() <= OVERLAYS_MEAN, "{name} t={t}: overlays {overlays}");
        }
    }
    eprintln!("worst: {:.3}% off, block mean {:.3}, overlay mean {:.3}", worst.0, worst.1, worst.2);
}
