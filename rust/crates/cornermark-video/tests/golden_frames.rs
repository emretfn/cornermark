//! Composited frames against the Swift app's (`fixtures/golden/video/frames`, `ExportFrameRenderer`).
//!
//! V1 draws the backdrop (fill, shadow), the recording placed by the crop and its rounded clip;
//! V3 the crop (the zoom camera) and motion blur, compared with the `-blurred` twins.
//! The pointer, the camera bubble, click rings and the keystroke badge are V4's, so their
//! pixels are left out of the comparison (a box around each, from Swift's own frame states in
//! `video/tracks`).
//!
//! Tolerance (8-bit, per channel, over the compared pixels): the constants below, measured on
//! Metal (M2 Pro), see learnings/V1.md and V3.md. Blurred twins use the same tolerance and must
//! also be clearly closer to Swift's blur than the sharp frame is where the camera moves.

use std::path::{Path, PathBuf};

use cornermark_core::frame_state::{ZoomRect, frame_state};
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

/// Boxes in target pixels (x0, y0, x1, y1) that V4's layers paint.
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
        // Its shadow reaches 12 px blur below and around it.
        let (x0, y0) = placement.point(&crop, r.min_x(), r.min_y());
        let (x1, y1) = placement.point(&crop, r.max_x(), r.max_y());
        boxes.push([x0 - 14.0, y0 - 14.0, x1 + 14.0, y1 + 18.0]);
    }
    if let Some(cam) = state["camera"].as_object() {
        // The bubble ignores the crop: frame points, with its shadow.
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
// 4 × 4 block means: layout, placement, crop and colour.
const BLOCKS_OFF: f64 = 1.0;
const BLOCKS_MEAN: f64 = 4.5;
// Outside the frame (fill and shadow, never resampled): nearly exact.
const BACKDROP_OFF: f64 = 0.0;
const BACKDROP_MEAN: f64 = 1.5;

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

/// Compares `ours` with the Swift picture at `theirs`, leaving out `boxes`; returns the pixel and
/// block statistics after asserting V1's tolerance.
fn compare(
    label: &str,
    project: &RecordingProject,
    placement: &Placement,
    ours: &[u8],
    theirs: &Path,
    boxes: &[[f64; 4]],
) -> (Stats, Stats) {
    let (w, h) = (placement.width, placement.height);
    let (ew, eh, theirs) = png_rgba(theirs);
    assert_eq!((ew, eh), (w, h), "{label}");
    let masked = |x: u32, y: u32| {
        let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        boxes.iter().any(|b| px >= b[0] && px <= b[2] && py >= b[1] && py <= b[3])
    };
    let diff = |x: u32, y: u32| {
        let i = (y * w + x) as usize * 4;
        (0..3).map(|c| ours[i + c].abs_diff(theirs[i + c])).max().unwrap()
    };
    let frame = placement.frame().inset_by(-3.0, -3.0);
    let framed = project.edits.background.fill != cornermark_core::project::VideoFill::None;
    let mut pixels = Stats::default();
    let mut backdrop = Stats::default();
    for y in 0..h {
        for x in 0..w {
            if masked(x, y) {
                continue;
            }
            pixels.add(diff(x, y));
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            if framed && !(px >= frame.min_x() && px <= frame.max_x() && py >= frame.min_y() && py <= frame.max_y()) {
                backdrop.add(diff(x, y));
            }
        }
    }
    // 4 × 4 block means: the picture's layout and colour, whatever the resampling filter.
    let mut blocks = Stats::default();
    for by in 0..h / 4 {
        for bx in 0..w / 4 {
            if (0..4).any(|j| (0..4).any(|i| masked(bx * 4 + i, by * 4 + j))) {
                continue;
            }
            let mean = |img: &[u8], c: usize| {
                (0..16).map(|k| u32::from(img[((by * 4 + k / 4) * w + bx * 4 + k % 4) as usize * 4 + c])).sum::<u32>() as f64 / 16.0
            };
            let d = (0..3).map(|c| (mean(ours, c) - mean(&theirs, c)).abs()).fold(0.0, f64::max);
            blocks.add(d.round() as u8);
        }
    }
    eprintln!("{label}: pixels {pixels} | blocks {blocks} | backdrop {backdrop}");
    assert!(pixels.count as f64 > f64::from(w * h) * 0.15, "{label}: too little left to compare");
    if std::env::var_os("CORNERMARK_VIDEO_OUT").is_none() {
        assert!(pixels.share() <= PIXELS_OFF && pixels.mean() <= PIXELS_MEAN, "{label}: pixels {pixels}");
        assert!(blocks.share() <= BLOCKS_OFF && blocks.mean() <= BLOCKS_MEAN, "{label}: blocks {blocks}");
        assert!(backdrop.share() <= BACKDROP_OFF && backdrop.mean() <= BACKDROP_MEAN, "{label}: backdrop {backdrop}");
    }
    (pixels, blocks)
}

fn dump(name: &str, w: u32, h: u32, rgba: &[u8]) {
    if let Some(dir) = std::env::var_os("CORNERMARK_VIDEO_OUT").map(PathBuf::from) {
        let file = std::fs::File::create(dir.join(name)).unwrap();
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(rgba).unwrap();
    }
}

fn source_bgra(f: &Value) -> (u32, u32, Vec<u8>) {
    let (sw, sh, rgba) = png_rgba(&golden(f["source"].as_str().unwrap()));
    (sw, sh, rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect())
}

#[test]
fn composited_frames_match_the_swift_frames_outside_the_v4_layers() {
    let gpu = Gpu::new().expect("a GPU (Metal, D3D12 or WARP)");
    let frames: Value = serde_json::from_slice(&std::fs::read(golden("frames.json")).unwrap()).unwrap();
    let mut worst = (0.0f64, 0.0f64);
    for f in frames.as_array().unwrap() {
        let name = f["project"].as_str().unwrap();
        let t = f["t"].as_f64().unwrap();
        let project = from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap();
        let (w, h) = (f["width"].as_u64().unwrap() as u32, f["height"].as_u64().unwrap() as u32);
        let state = swift_state(&project, name, t);
        let mut compositor = Compositor::new(&gpu, &project, w, h, None, PixelOrder::Rgba);
        let (sw, sh, bgra) = source_bgra(f);
        compositor.set_source(SourcePicture { width: sw, height: sh, stride: sw as usize * 4, bgra: &bgra });
        // The crop is the Rust camera's own (core's `zoom_camera` test pins it to the Swift tracks).
        let ours = compositor.render(&frame_state(&project, t));
        dump(&format!("{name}-t{t:.3}.png"), w, h, &ours);
        let boxes = overlay_boxes(&project, compositor.placement(), &state);
        let label = format!("{name} t={t}");
        let (pixels, blocks) = compare(&label, &project, compositor.placement(), &ours, &golden(f["image"].as_str().unwrap()), &boxes);
        worst.0 = worst.0.max(pixels.share());
        worst.1 = worst.1.max(blocks.mean());
    }
    eprintln!("worst: {:.3}% off, mean {:.3}", worst.0, worst.1);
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
fn motion_blurred_frames_match_the_swift_blurred_twins_outside_the_v4_layers() {
    let gpu = Gpu::new().expect("a GPU (Metal, D3D12 or WARP)");
    let frames: Value = serde_json::from_slice(&std::fs::read(golden("frames.json")).unwrap()).unwrap();
    let (mut compared, mut moving) = (0, 0);
    for f in frames.as_array().unwrap() {
        let Some(blurred) = f["blurred"].as_str() else { continue };
        let name = f["project"].as_str().unwrap();
        let t = f["t"].as_f64().unwrap();
        let project = from_json_bytes(&std::fs::read(golden(&format!("projects/{name}.project.json"))).unwrap()).unwrap();
        let (w, h) = (f["width"].as_u64().unwrap() as u32, f["height"].as_u64().unwrap() as u32);
        let mut compositor = Compositor::new(&gpu, &project, w, h, None, PixelOrder::Rgba);
        let (sw, sh, bgra) = source_bgra(f);
        compositor.set_source(SourcePicture { width: sw, height: sh, stride: sw as usize * 4, bgra: &bgra });
        let fps =
            ExportPlan::new(&project, ExportSettings { resolution: ExportResolution::ShortSide(360), ..Default::default() }, None).fps;
        let samples = frame_samples(&project, t, fps, compositor.placement().frame().width());
        assert_eq!(samples.len() as u64, f["blurSamples"].as_u64().unwrap(), "{name} t={t}");
        compositor.draw_samples(&samples);
        let mut ours = Vec::new();
        compositor.read_into(&mut ours);
        dump(&format!("{name}-t{t:.3}-blurred.png"), w, h, &ours);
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
        let label = format!("{name} t={t} blurred");
        let (pixels, _) = compare(&label, &project, compositor.placement(), &ours, &golden(blurred), &boxes);
        if samples.iter().any(|s| s.crop != samples[0].crop) {
            // The camera moves inside the shutter: the blur, not the sharp frame, is what Swift drew.
            let sharp = compositor.render(&frame_state(&project, t));
            let (_, _, theirs) = png_rgba(&golden(blurred));
            let mut plain = Stats::default();
            for (i, (a, b)) in sharp.as_chunks::<4>().0.iter().zip(theirs.as_chunks::<4>().0).enumerate() {
                let (x, y) = (f64::from(i as u32 % w) + 0.5, f64::from(i as u32 / w) + 0.5);
                if !boxes.iter().any(|r| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]) {
                    plain.add((0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap());
                }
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
