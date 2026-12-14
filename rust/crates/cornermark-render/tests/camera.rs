//! The camera bubble drawn into a recorded frame (Swift `CameraBubblePainter` as the recorder's
//! `CameraCompositor` calls it) matches `fixtures/golden/camera/frames` within the "shapes" class
//! of `tests/golden.rs` (at most 1.5% of the pixels off by more than 24/255, mean ≤ 1.0; measured
//! ≤ 0.15% and ≤ 0.2): the camera picture is scaled with CoreGraphics' unspecified high-quality
//! filter and the bubble's shadow is a CoreGraphics blur, so edge pixels differ a little.

use std::path::{Path, PathBuf};

use cornermark_core::camera::{CameraBubble, CameraShape, CameraSize, CameraSpan, layout};
use cornermark_core::geometry::Size;
use cornermark_core::grid_position::GridPosition;
use cornermark_render::Image;
use cornermark_render::camera::{CameraPicture, Frame, paint_camera};
use serde_json::Value;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/camera")
}

fn png(rel: &str) -> Image {
    Image::decode_png(&std::fs::read(dir().join(rel)).unwrap()).unwrap()
}

fn bubble(v: &Value) -> CameraBubble {
    CameraBubble {
        is_visible: v["isVisible"].as_bool().unwrap(),
        shape: CameraShape::from_raw(v["shape"].as_str().unwrap()).unwrap(),
        size: CameraSize::from_raw(v["size"].as_str().unwrap()).unwrap(),
        position: GridPosition::from_raw(v["position"].as_str().unwrap()).unwrap(),
        is_mirrored: v["isMirrored"].as_bool().unwrap(),
        full_screen: v["fullScreen"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| CameraSpan { from: s["from"].as_f64().unwrap(), to: s["to"].as_f64().unwrap() })
            .collect(),
    }
}

/// Opaque pictures, so straight and premultiplied bytes are the same.
fn draw(screen: &Image, camera: &Image, bubble: &CameraBubble, area: Size, t: f64) -> Image {
    let mut bytes = screen.rgba().to_vec();
    let picture = CameraPicture::new(camera.width(), camera.height(), camera.width() as usize * 4, camera.rgba());
    let placed = layout::frame(bubble, area, t).unwrap();
    let (w, h) = (screen.width(), screen.height());
    paint_camera(&mut Frame { data: &mut bytes, width: w, height: h, stride: w as usize * 4 }, &picture, &placed, area);
    Image::new(w, h, bytes)
}

/// (fraction of pixels off by more than 24, mean channel difference).
fn compare(a: &Image, b: &Image) -> (f64, f64) {
    let (mut over, mut sum) = (0usize, 0u64);
    for (p, q) in a.rgba().as_chunks::<4>().0.iter().zip(b.rgba().as_chunks::<4>().0) {
        let d: Vec<u32> = (0..4).map(|c| u32::from(p[c].abs_diff(q[c]))).collect();
        sum += d.iter().map(|&v| u64::from(v)).sum::<u64>();
        if d.iter().any(|&v| v > 24) {
            over += 1;
        }
    }
    let n = f64::from(a.width() * a.height());
    (over as f64 / n, sum as f64 / (n * 4.0))
}

#[test]
fn every_swift_camera_frame_matches_within_the_shapes_tolerance() {
    let rows: Value = serde_json::from_str(&std::fs::read_to_string(dir().join("frames.json")).unwrap()).unwrap();
    let out = std::env::var_os("CORNERMARK_RENDER_OUT").map(PathBuf::from);
    let mut failures = vec![];
    for row in rows.as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let area = Size::new(row["area"]["width"].as_f64().unwrap(), row["area"]["height"].as_f64().unwrap());
        let actual = draw(
            &png(row["screen"].as_str().unwrap()),
            &png(row["camera"].as_str().unwrap()),
            &bubble(&row["bubble"]),
            area,
            row["t"].as_f64().unwrap(),
        );
        if let Some(out) = &out {
            std::fs::create_dir_all(out).unwrap();
            std::fs::write(out.join(format!("camera-{name}.png")), actual.encode_png(None)).unwrap();
        }
        let expected = png(row["image"].as_str().unwrap());
        assert_eq!((actual.width(), actual.height()), (expected.width(), expected.height()));
        let (over, mean) = compare(&actual, &expected);
        let ok = over <= 0.015 && mean <= 1.0;
        println!("{:<6} {name:<40} over {:>6.3}% mean {mean:>6.3}", if ok { "ok" } else { "FAIL" }, over * 100.0);
        if !ok {
            failures.push(format!("{name}: {:.3}% over, mean {mean:.3}", over * 100.0));
        }
    }
    assert_eq!(rows.as_array().unwrap().len(), 7);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_painter_mirrors_and_clips_to_the_shape() {
    // CameraBubbleTests.testThePainterMirrorsAndClipsToTheShape: red on the left half, blue on the right.
    let camera =
        Image::new(40, 20, (0..20 * 40).flat_map(|i| if i % 40 < 20 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect::<Vec<u8>>());
    let picture = CameraPicture::new(40, 20, 160, camera.rgba());
    let render = |mirrored: bool| {
        let mut px = vec![0u8; 100 * 100 * 4];
        let frame = cornermark_core::camera::CameraFrame {
            rect: cornermark_core::geometry::Rect::new(0.0, 0.0, 100.0, 100.0),
            corner_radius: 50.0,
            is_mirrored: mirrored,
            fill: 0.0,
        };
        paint_camera(&mut Frame { data: &mut px, width: 100, height: 100, stride: 400 }, &picture, &frame, Size::new(100.0, 100.0));
        let at = |x: usize, y: usize| [px[(y * 100 + x) * 4], px[(y * 100 + x) * 4 + 1], px[(y * 100 + x) * 4 + 2]];
        (at(25, 50), at(75, 50), at(2, 2))
    };
    let (plain, mirrored) = (render(false), render(true));
    assert!(plain.0[0] > 200 && plain.1[2] > 200);
    assert!(mirrored.0[2] > 200 && mirrored.1[0] > 200);
    assert!(u32::from(plain.2[0]) + u32::from(plain.2[2]) < 60, "outside the circle stays undrawn");
}

#[test]
fn the_bubble_on_screen_is_the_camera_in_its_shape() {
    let camera = png("frames/inputs/camera.png");
    let picture = CameraPicture::new(camera.width(), camera.height(), camera.width() as usize * 4, camera.rgba());
    let plain = cornermark_render::camera::bubble_picture(&picture, 120, 90, 10.0, false);
    assert_eq!((plain.width(), plain.height()), (120, 90));
    assert_eq!(plain.pixel(0, 0)[3], 0, "outside the shape stays see-through");
    assert_eq!(plain.pixel(60, 45)[3], 255);
    // camera.png is green with a black block in its top-left corner (22 × 7 here, as the 4:3
    // picture fills the 4:3 bubble).
    let dark = |p: [u8; 4]| p[3] == 255 && p[0] < 40 && p[1] < 40;
    assert!(dark(plain.pixel(14, 4)), "{:?}", plain.pixel(14, 4));
    assert!(!dark(plain.pixel(105, 4)));
    let mirrored = cornermark_render::camera::bubble_picture(&picture, 120, 90, 10.0, true);
    assert!(!dark(mirrored.pixel(14, 4)));
    assert!(dark(mirrored.pixel(105, 4)), "{:?}", mirrored.pixel(105, 4));
}
