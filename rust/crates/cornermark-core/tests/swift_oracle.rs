//! Swift as oracle where neither the Swift tests nor the F1 fixtures reach: crop geometry (no Swift tests), annotation
//! bounds and hit tests over 600 random shapes, grid placement and stroke smoothing. `fixtures/swift-oracle.json` was
//! written by `fixtures/swift-oracle.swift` running the Swift sources (regeneration steps in its header).

use cornermark_core::annotation_geometry::{PathElement, TextMeasure, smoothed_path};
use cornermark_core::crop_geometry;
use cornermark_core::document::*;
use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_core::grid_position::GridPosition;
use serde_json::Value;

/// The oracle prints shortest round-trip doubles; this only absorbs libm differences (`hypot`, `cos`) across platforms.
const TOLERANCE: f64 = 1e-9;

fn oracle() -> Value {
    let text = include_str!("fixtures/swift-oracle.json");
    serde_json::from_str(text).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn pt(v: &Value) -> Point {
    Point::new(f(&v[0]), f(&v[1]))
}

fn rc(v: &Value) -> Option<Rect> {
    (!v.is_null()).then(|| Rect::new(f(&v[0]), f(&v[1]), f(&v[2]), f(&v[3])))
}

fn same_rect(got: Option<Rect>, want: Option<Rect>, at: &str) {
    match (got, want) {
        (None, None) => {}
        (Some(g), Some(w)) if g.is_null() && w.is_null() => {}
        (Some(g), Some(w)) => {
            let d = [g.origin.x - w.origin.x, g.origin.y - w.origin.y, g.size.width - w.size.width, g.size.height - w.size.height];
            assert!(d.iter().all(|d| d.abs() <= TOLERANCE), "{at}: {g:?} != {w:?}");
        }
        _ => panic!("{at}: {got:?} != {want:?}"),
    }
}

#[test]
fn crop_geometry_matches_swift() {
    let oracle = oracle();
    for (i, c) in oracle["crop"].as_array().unwrap().iter().enumerate() {
        let bounds = rc(&c["bounds"]).unwrap();
        let r = rc(&c["rect"]).unwrap();
        let (x, y) = (c["x"].as_i64().unwrap() as i32, c["y"].as_i64().unwrap() as i32);
        let ratio = c["ratio"].as_f64();
        let snap = f(&c["snap"]);
        if x != 0 || y != 0 {
            let got = crop_geometry::resized(&r, x, y, pt(&c["to"]), ratio, &bounds, snap);
            // A null intersection is written as null by the oracle.
            same_rect(Some(got).filter(|g| !g.is_null()), rc(&c["resized"]), &format!("crop {i} resized"));
        }
        same_rect(Some(crop_geometry::moved(&r, pt(&c["delta"]), &bounds, snap)), rc(&c["moved"]), &format!("crop {i} moved"));
        same_rect(Some(crop_geometry::conformed(&r, f(&c["conformRatio"]))), rc(&c["conformed"]), &format!("crop {i} conformed"));
    }
}

/// Text is excluded from the oracle (its size comes from Core Text), so nothing is measured.
struct NoText;
impl TextMeasure for NoText {
    fn text_size(&self, _: &str, _: f64, _: TextStylePreset) -> Size {
        unreachable!("the oracle has no text annotations")
    }
}

fn points(v: &Value) -> Vec<Point> {
    v.as_array().unwrap().iter().map(pt).collect()
}

fn kind(v: &Value) -> AnnotationKind {
    let (name, p) = v.as_object().unwrap().iter().next().unwrap();
    let rect = || rc(&p["rect"]).unwrap();
    match name.as_str() {
        "arrow" => AnnotationKind::Arrow {
            from: pt(&p["from"]),
            to: pt(&p["to"]),
            control: (!p["control"].is_null()).then(|| pt(&p["control"])),
            style: ArrowStyle::from_raw(p["style"].as_str().unwrap()).unwrap(),
        },
        "line" => AnnotationKind::Line { from: pt(&p["from"]), to: pt(&p["to"]) },
        "rect" => AnnotationKind::Rect { rect: rect(), filled: p["filled"].as_bool().unwrap(), corner_radius: 4.0 },
        "ellipse" => AnnotationKind::Ellipse { rect: rect(), filled: p["filled"].as_bool().unwrap() },
        "counter" => AnnotationKind::Counter { center: pt(&p["center"]), number: 1, radius: f(&p["radius"]) },
        "pencil" => AnnotationKind::Pencil { points: points(&p["points"]) },
        "highlighter" => AnnotationKind::Highlighter { points: points(&p["points"]) },
        "spotlight" => AnnotationKind::Spotlight { rect: rect() },
        "blur" => AnnotationKind::Blur { rect: rect(), mode: BlurMode::Smooth },
        other => panic!("kind {other}"),
    }
}

#[test]
fn annotation_bounds_and_hit_tests_match_swift() {
    let oracle = oracle();
    let mut hits = 0;
    for (i, a) in oracle["annotations"].as_array().unwrap().iter().enumerate() {
        let annotation = Annotation {
            id: Uuid(i as u128),
            kind: kind(&a["kind"]),
            stroke: Stroke { color: Rgba::opaque(1.0, 0.0, 0.0), width: f(&a["width"]) },
        };
        same_rect(Some(annotation.bounds(&NoText)), rc(&a["bounds"]), &format!("annotation {i} bounds"));
        for h in a["hits"].as_array().unwrap() {
            let (p, tolerance, want) = (pt(&h[0]), f(&h[1]), h[2].as_bool().unwrap());
            assert_eq!(annotation.hit_test(p, tolerance, &NoText), want, "annotation {i} ({:?}) at {p:?} ± {tolerance}", annotation.kind);
            hits += 1;
        }
    }
    assert_eq!(hits, 600 * 16);
}

#[test]
fn grid_placement_matches_swift() {
    for (i, g) in oracle()["grid"].as_array().unwrap().iter().enumerate() {
        let (size, area) = (Size::new(f(&g["size"][0]), f(&g["size"][1])), Size::new(f(&g["area"][0]), f(&g["area"][1])));
        for (p, want) in GridPosition::ALL.iter().zip(g["placed"].as_array().unwrap()) {
            same_rect(Some(p.place(size, area, f(&g["margin"]))), rc(want), &format!("grid {i} {p:?}"));
        }
        assert_eq!(GridPosition::corner_nearest(pt(&g["point"]), area).raw(), g["corner"].as_str().unwrap(), "grid {i} corner");
    }
}

#[test]
fn stroke_smoothing_matches_swift() {
    for (i, s) in oracle()["smoothing"].as_array().unwrap().iter().enumerate() {
        let got = smoothed_path(&points(&s["points"]));
        let want = s["path"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "stroke {i}: {got:?}");
        for (g, w) in got.iter().zip(want) {
            let (name, pts): (&str, Vec<Point>) = match *g {
                PathElement::MoveTo(a) => ("move", vec![a]),
                PathElement::LineTo(a) => ("line", vec![a]),
                PathElement::CurveTo { control1, control2, to } => ("curve", vec![control1, control2, to]),
            };
            assert_eq!(name, w[0].as_str().unwrap(), "stroke {i}");
            for (k, p) in pts.iter().enumerate() {
                assert!(p.distance(pt(&w[k + 1])) <= TOLERANCE, "stroke {i}: {p:?} != {}", w[k + 1]);
            }
        }
    }
}
