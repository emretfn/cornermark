//! Composited frames against the Swift app's (`fixtures/golden/video/frames`, `ExportFrameRenderer`).
//!
//! Every pixel of the frame: the backdrop (fill, shadow), the recording placed by the crop and
//! its rounded clip (V1), and the camera bubble, click rings, keystroke badge and pointer (V4),
//! which are also compared on their own (a box around each, from Swift's frame states in
//! `video/tracks`). The zoom crop is our own camera's (V3; core's `zoom_camera` test pins it to the
//! Swift tracks). The `-blurred` twins are motion blur (V3): the same comparison, and where the
//! camera moves the blur must be clearly closer to Swift's than the sharp frame is.
//!
//! Tolerance (8-bit, per channel, over the compared pixels): the constants below, measured on
//! Metal (M2 Pro), see learnings/V1.md, V3.md and V4.md.

use std::path::{Path, PathBuf};

use cornermark_core::frame_state::{FrameState, ZoomRect, frame_state};
use cornermark_core::geometry::Size;
use cornermark_core::motion_blur::frame_samples;
use cornermark_core::project::RecordingProject;
use cornermark_core::project_json::from_json_bytes;
use cornermark_core::video_export::{ExportPlan, ExportResolution, ExportSettings};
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

/// A compositor for fixture frame `f` with its source picture and camera.
fn compositor(gpu: &Gpu, project: &RecordingProject, f: &Value) -> Compositor {
    let (w, h) = (f["width"].as_u64().unwrap() as u32, f["height"].as_u64().unwrap() as u32);
    let mut compositor = Compositor::new(gpu, project, w, h, None, PixelOrder::Rgba);
    let (sw, sh, rgba) = png_rgba(&golden(f["source"].as_str().unwrap()));
    let bgra = bgra_of(&rgba);
    compositor.set_source(SourcePicture { width: sw, height: sh, stride: sw as usize * 4, bgra: &bgra });
    if let Some(camera) = f["camera"].as_str() {
        let (cw, ch, rgba) = png_rgba(&golden(camera));
        let bgra = bgra_of(&rgba);
        compositor.set_camera(Some(SourcePicture { width: cw, height: ch, stride: cw as usize * 4, bgra: &bgra }));
    }
    compositor
}

/// Every pixel of `ours` against the Swift picture `image`, with the overlay `boxes` also on their
/// own; asserts the tolerance and returns (pixels, blocks, overlays).
fn compare(label: &str, project: &RecordingProject, placement: &Placement, ours: &[u8], image: &Path, boxes: &[[f64; 4]]) -> [Stats; 3] {
    let (w, h) = (placement.width, placement.height);
    let (ew, eh, theirs) = png_rgba(image);
    assert_eq!((ew, eh), (w, h), "{label}");
    if let Some(dir) = std::env::var_os("CORNERMARK_VIDEO_OUT").map(PathBuf::from) {
        let file = std::fs::File::create(dir.join(format!("{}.png", label.replace(' ', "-")))).unwrap();
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(ours).unwrap();
    }
    let in_overlay = |x: u32, y: u32| {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        boxes.iter().any(|b| px >= b[0] && px <= b[2] && py >= b[1] && py <= b[3])
    };
    let diff = |x: u32, y: u32| {
        let i = (y * w + x) as usize * 4;
        (0..3).map(|c| ours[i + c].abs_diff(theirs[i + c])).max().unwrap()
    };
    let frame = placement.frame().inset_by(-3.0, -3.0);
    let framed = project.edits.background.fill != cornermark_core::project::VideoFill::None;
    let (mut pixels, mut backdrop, mut overlays) = (Stats::default(), Stats::default(), Stats::default());
    for y in 0..h {
        for x in 0..w {
            pixels.add(diff(x, y));
            if in_overlay(x, y) {
                overlays.add(diff(x, y));
            }
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            if framed && !in_overlay(x, y) && !(px >= frame.min_x() && px <= frame.max_x() && py >= frame.min_y() && py <= frame.max_y()) {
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
            let d = (0..3).map(|c| (mean(ours, c) - mean(&theirs, c)).abs()).fold(0.0, f64::max);
            blocks.add(d.round() as u8);
        }
    }
    eprintln!("{label}: pixels {pixels} | blocks {blocks} | backdrop {backdrop} | overlays {overlays}");
    if std::env::var_os("CORNERMARK_VIDEO_OUT").is_none() {
        assert!(pixels.share() <= PIXELS_OFF && pixels.mean() <= PIXELS_MEAN, "{label}: pixels {pixels}");
        assert!(blocks.share() <= BLOCKS_OFF && blocks.mean() <= BLOCKS_MEAN, "{label}: blocks {blocks}");
        assert!(backdrop.share() <= BACKDROP_OFF && backdrop.mean() <= BACKDROP_MEAN, "{label}: backdrop {backdrop}");
        assert!(overlays.share() <= OVERLAYS_OFF && overlays.mean() <= OVERLAYS_MEAN, "{label}: overlays {overlays}");
    }
    [pixels, blocks, overlays]
}

#[test]
fn composited_frames_match_the_swift_frames_with_pointer_camera_rings_and_badge() {
    let gpu = Gpu::new().expect("a GPU (Metal, D3D12 or WARP)");
    let frames: Value = serde_json::from_slice(&std::fs::read(golden("frames.json")).unwrap()).unwrap();
    let mut worst = (0.0f64, 0.0f64, 0.0f64);
    for f in frames.as_array().unwrap() {
        let name = f["project"].as_str().unwrap();
        let t = f["t"].as_f64().unwrap();
        let project = from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap();
        let swift = swift_state(&project, name, t);
        let mut compositor = compositor(&gpu, &project, f);
        // Our own frame state: pointer, camera, rings and badge (core's cursor_track tests) and
        // the zoom crop (core's zoom_camera test).
        let ours = compositor.render(&frame_state(&project, t));
        let boxes = overlay_boxes(&project, compositor.placement(), &swift);
        let [pixels, blocks, overlays] =
            compare(&format!("{name} t={t:.3}"), &project, compositor.placement(), &ours, &golden(f["image"].as_str().unwrap()), &boxes);
        worst.0 = worst.0.max(pixels.share());
        worst.1 = worst.1.max(blocks.mean());
        worst.2 = worst.2.max(overlays.mean());
    }
    eprintln!("worst: {:.3}% off, block mean {:.3}, overlay mean {:.3}", worst.0, worst.1, worst.2);
}

/// Swift's states within one track step of `t`: the moments a blurred frame's drawings fall between.
fn states_around(name: &str, t: f64) -> Vec<Value> {
    let track: Value = serde_json::from_slice(&std::fs::read(golden(&format!("tracks/{name}.json"))).unwrap()).unwrap();
    let step = 1.0 / track["hz"].as_f64().unwrap();
    track["samples"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| (s["t"].as_f64().unwrap() - t).abs() <= step + 1e-9)
        .map(|s| s["state"].clone())
        .collect()
}

#[test]
fn motion_blurred_frames_match_the_swift_blurred_twins() {
    let gpu = Gpu::new().expect("a GPU (Metal, D3D12 or WARP)");
    let frames: Value = serde_json::from_slice(&std::fs::read(golden("frames.json")).unwrap()).unwrap();
    let (mut compared, mut moving) = (0, 0);
    for f in frames.as_array().unwrap() {
        let Some(blurred) = f["blurred"].as_str() else { continue };
        let name = f["project"].as_str().unwrap();
        let t = f["t"].as_f64().unwrap();
        let project = from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap();
        let mut compositor = compositor(&gpu, &project, f);
        let fps =
            ExportPlan::new(&project, ExportSettings { resolution: ExportResolution::ShortSide(360), ..Default::default() }, None).fps;
        let samples: Vec<FrameState> = frame_samples(&project, t, fps, compositor.placement().frame().width());
        assert_eq!(samples.len() as u64, f["blurSamples"].as_u64().unwrap(), "{name} t={t}");
        compositor.draw_samples(&samples);
        let mut ours = Vec::new();
        compositor.read_into(&mut ours);
        // The overlays of the sharp moment, and wherever the pointer goes around it.
        let mut boxes = overlay_boxes(&project, compositor.placement(), &swift_state(&project, name, t));
        let pointer: Vec<[f64; 4]> = states_around(name, t)
            .iter()
            .flat_map(|s| {
                let mut only = s.clone();
                only["input"] = serde_json::json!({"rings": [], "badge": null});
                only["camera"] = Value::Null;
                overlay_boxes(&project, compositor.placement(), &only)
            })
            .collect();
        if let Some(first) = pointer.first() {
            boxes.push(pointer.iter().fold(*first, |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]));
        }
        let label = format!("{name} t={t:.3} blurred");
        let [pixels, ..] = compare(&label, &project, compositor.placement(), &ours, &golden(blurred), &boxes);
        if samples.iter().any(|s| s.crop != samples[0].crop) {
            // The camera moves inside the shutter: the blur, not the sharp frame, is what Swift drew.
            let sharp = compositor.render(&frame_state(&project, t));
            let (_, _, theirs) = png_rgba(&golden(blurred));
            let mut plain = Stats::default();
            for (a, b) in sharp.as_chunks::<4>().0.iter().zip(theirs.as_chunks::<4>().0) {
                plain.add((0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap());
            }
            eprintln!("{label}: the sharp frame instead: {plain}");
            assert!(pixels.mean() < plain.mean() * 0.8, "{label}: blurred {pixels} is no closer than sharp {plain}");
            moving += 1;
        }
        compared += 1;
    }
    assert_eq!(compared, 17, "every blurred twin");
    assert!(moving >= 4, "only {moving} twins blur a moving camera");
}
