//! The camera bubble's layout: `CameraBubbleTests.swift` ported, and `fixtures/golden/camera/layout.json` (Swift
//! `CameraLayout` for every area, shape, size and cell, and a full-screen timeline) reproduced exactly.

use std::path::Path;

use cornermark_core::camera::{CameraBubble, CameraShape, CameraSize, CameraSpan, aspect_fill, layout};
use cornermark_core::geometry::{Rect, Size};
use cornermark_core::grid_position::GridPosition;
use serde_json::Value;

const AREA: Size = Size::new(1280.0, 720.0);

fn fixture() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/camera/layout.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn size(v: &Value) -> Size {
    Size::new(v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn rect(v: &Value) -> Rect {
    Rect::new(v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap(), v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn bubble(v: &Value) -> CameraBubble {
    CameraBubble {
        is_visible: v["isVisible"].as_bool().unwrap(),
        shape: CameraShape::from_raw(v["shape"].as_str().unwrap()).unwrap(),
        size: CameraSize::from_raw(v["size"].as_str().unwrap()).unwrap(),
        position: GridPosition::from_raw(v["position"].as_str().unwrap()).unwrap(),
        is_mirrored: v["isMirrored"].as_bool().unwrap(),
        full_screen: spans(&v["fullScreen"]),
    }
}

fn spans(v: &Value) -> Vec<CameraSpan> {
    v.as_array().unwrap().iter().map(|s| CameraSpan { from: s["from"].as_f64().unwrap(), to: s["to"].as_f64().unwrap() }).collect()
}

#[test]
fn every_rest_matches_swift() {
    let f = fixture();
    assert_eq!(f["transition"].as_f64().unwrap(), layout::TRANSITION);
    assert_eq!(f["rectangleAspect"].as_f64().unwrap(), layout::RECTANGLE_ASPECT);
    for m in f["margins"].as_array().unwrap() {
        assert_eq!(layout::margin(size(&m["area"])), m["margin"].as_f64().unwrap());
    }
    let rests = f["rests"].as_array().unwrap();
    assert_eq!(rests.len(), 3 * 3 * 3 * 9);
    for r in rests {
        let b = CameraBubble {
            shape: CameraShape::from_raw(r["shape"].as_str().unwrap()).unwrap(),
            size: CameraSize::from_raw(r["size"].as_str().unwrap()).unwrap(),
            position: GridPosition::from_raw(r["position"].as_str().unwrap()).unwrap(),
            ..CameraBubble::default()
        };
        let got = layout::bubble_rect(&b, size(&r["area"]));
        assert_eq!(got, rect(&r["rect"]), "{r}");
        assert_eq!(layout::corner_radius(b.shape, &got), r["cornerRadius"].as_f64().unwrap(), "{r}");
    }
}

#[test]
fn the_full_screen_timeline_matches_swift() {
    let f = fixture();
    let spans = spans(&f["spans"]);
    let moving = bubble(&f["moving"]);
    for row in f["timeline"].as_array().unwrap() {
        let t = row["t"].as_f64().unwrap();
        let amount = layout::full_screen_amount(&spans, t);
        assert!((amount - row["amount"].as_f64().unwrap()).abs() < 1e-12, "t={t}: {amount} vs {}", row["amount"]);
        let frame = layout::frame(&moving, AREA, t).unwrap();
        let want = &row["frame"];
        let wr = rect(&want["rect"]);
        for (a, b) in [
            (frame.rect.min_x(), wr.min_x()),
            (frame.rect.min_y(), wr.min_y()),
            (frame.rect.width(), wr.width()),
            (frame.rect.height(), wr.height()),
            (frame.corner_radius, want["cornerRadius"].as_f64().unwrap()),
            (frame.fill, want["fill"].as_f64().unwrap()),
        ] {
            assert!((a - b).abs() < 1e-9, "t={t}: {frame:?} vs {want}");
        }
        assert_eq!(frame.is_mirrored, want["isMirrored"].as_bool().unwrap());
    }
    assert!(f["hidden"].is_null());
    assert!(layout::frame(&CameraBubble { is_visible: false, ..CameraBubble::default() }, AREA, 0.0).is_none());
}

#[test]
fn aspect_fill_matches_swift() {
    for row in fixture()["aspectFill"].as_array().unwrap() {
        let (got, want) = (aspect_fill(size(&row["image"]), &rect(&row["rect"])), rect(&row["fill"]));
        // The fixture writes doubles with 17 digits, so the last bit may read back differently.
        for (a, b) in [(got.min_x(), want.min_x()), (got.min_y(), want.min_y()), (got.width(), want.width()), (got.height(), want.height())]
        {
            assert!((a - b).abs() < 1e-9, "{row}: {got:?}");
        }
    }
}

#[test]
fn every_cell_keeps_the_margin_from_the_edges_it_touches_and_centres_on_the_others() {
    let m = layout::margin(AREA);
    for &position in GridPosition::ALL {
        let r = layout::bubble_rect(&CameraBubble { position, ..CameraBubble::default() }, AREA);
        match position.column() {
            0 => assert_eq!(r.min_x(), m),
            1 => assert!((r.mid_x() - AREA.width / 2.0).abs() <= 0.5),
            _ => assert_eq!(AREA.width - r.max_x(), m),
        }
        match position.row() {
            0 => assert_eq!(r.min_y(), m),
            1 => assert!((r.mid_y() - AREA.height / 2.0).abs() <= 0.5),
            _ => assert_eq!(AREA.height - r.max_y(), m),
        }
    }
}

#[test]
fn shapes_and_sizes() {
    let circle = layout::bubble_rect(&CameraBubble::default(), AREA);
    assert_eq!(circle.height(), 216.0);
    assert_eq!(circle.width(), circle.height());
    assert_eq!(layout::corner_radius(CameraShape::Circle, &circle), 108.0);
    let square = layout::bubble_rect(&CameraBubble { shape: CameraShape::Square, ..CameraBubble::default() }, AREA);
    assert_eq!(square.size, circle.size);
    assert!(layout::corner_radius(CameraShape::Square, &square) < square.height() / 2.0);
    let rectangle = layout::bubble_rect(&CameraBubble { shape: CameraShape::Rectangle, ..CameraBubble::default() }, AREA);
    assert_eq!(rectangle.width(), 288.0);
    let heights: Vec<f64> =
        CameraSize::ALL.iter().map(|&size| layout::bubble_rect(&CameraBubble { size, ..CameraBubble::default() }, AREA).height()).collect();
    assert_eq!(heights, [158.0, 216.0, 302.0]);
}

#[test]
fn full_screen_grows_and_shrinks_over_the_transition() {
    let spans = [CameraSpan { from: 1.0, to: 3.0 }];
    assert_eq!(layout::full_screen_amount(&spans, 0.99), 0.0);
    assert!((layout::full_screen_amount(&spans, 1.0 + layout::TRANSITION / 2.0) - 0.5).abs() < 1e-9);
    assert_eq!(layout::full_screen_amount(&spans, 2.0), 1.0);
    assert_eq!(layout::full_screen_amount(&spans, 3.0 + layout::TRANSITION), 0.0);
    let full = layout::frame(&CameraBubble { full_screen: spans.to_vec(), ..CameraBubble::default() }, AREA, 2.0).unwrap();
    assert_eq!(full.rect, Rect::new(0.0, 0.0, 1280.0, 720.0));
    assert_eq!(full.corner_radius, 0.0);
    let mut last = 0.0;
    for k in 0..=30 {
        let a = layout::full_screen_amount(&spans, 1.0 + f64::from(k) * 0.01);
        assert!(a >= last);
        last = a;
    }
}

#[test]
fn spans_sort_and_drop_backwards_ones() {
    let b = CameraBubble::default().with_spans(vec![
        CameraSpan { from: 2.0, to: 1.0 },
        CameraSpan { from: 3.0, to: 4.0 },
        CameraSpan { from: 0.0, to: 1.0 },
    ]);
    assert_eq!(b.full_screen, [CameraSpan { from: 0.0, to: 1.0 }, CameraSpan { from: 3.0, to: 4.0 }]);
}
