//! `Tests/CornermarkCoreTests/HitTestTests.swift`, ported, plus the curve smoothing the painter draws pencil strokes with.
//! Text bounds come from the renderer's text layout (Core Text in Swift); here a fixed-advance stand-in measures text,
//! which is all hit testing needs from it.

use cornermark_core::annotation_geometry::{PathElement, TextMeasure, smoothed_path};
use cornermark_core::document::*;
use cornermark_core::geometry::{Point, Rect, Size};

/// Every glyph 0.6 em wide, lines 1.2 em tall.
struct FixedAdvance;

impl TextMeasure for FixedAdvance {
    fn text_size(&self, string: &str, font_size: f64, _style: TextStylePreset) -> Size {
        let longest = string.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
        Size::new(longest * font_size * 0.6, string.lines().count().max(1) as f64 * font_size * 1.2)
    }
}

const TEXT: FixedAdvance = FixedAdvance;

fn ann(kind: AnnotationKind) -> Annotation {
    ann_w(kind, 4.0, 1)
}

fn ann_w(kind: AnnotationKind, width: f64, id: u128) -> Annotation {
    Annotation { id: Uuid(id), kind, stroke: Stroke { color: Rgba::opaque(0.9, 0.1, 0.1), width } }
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn hits(a: &Annotation, x: f64, y: f64, tolerance: f64) -> bool {
    a.hit_test(p(x, y), tolerance, &TEXT)
}

#[test]
fn stroke_shapes_hit_on_their_outline_not_their_interior() {
    let frame = Rect::new(20.0, 20.0, 100.0, 60.0);
    let rect = ann(AnnotationKind::Rect { rect: frame, filled: false, corner_radius: 0.0 });
    assert!(hits(&rect, 70.0, 21.0, 2.0));
    assert!(!hits(&rect, 70.0, 50.0, 2.0));
    assert!(!hits(&rect, 200.0, 200.0, 2.0));
    assert!(hits(&ann(AnnotationKind::Rect { rect: frame, filled: true, corner_radius: 0.0 }), 70.0, 50.0, 0.0));

    let ellipse = ann(AnnotationKind::Ellipse { rect: frame, filled: false });
    assert!(hits(&ellipse, 70.0, 20.0, 2.0));
    assert!(!hits(&ellipse, 70.0, 50.0, 2.0));
    assert!(!hits(&ellipse, 22.0, 22.0, 2.0), "bounding-box corner is outside the ellipse");
    assert!(hits(&ann(AnnotationKind::Ellipse { rect: frame, filled: true }), 70.0, 50.0, 0.0));
}

#[test]
fn line_arrow_and_pencil_hit_within_tolerance_of_their_path() {
    let line = ann(AnnotationKind::Line { from: p(0.0, 0.0), to: p(100.0, 0.0) });
    assert!(hits(&line, 50.0, 5.0, 4.0));
    assert!(!hits(&line, 50.0, 12.0, 4.0));
    assert!(!hits(&line, 130.0, 0.0, 4.0));

    let curved =
        ann(AnnotationKind::Arrow { from: p(0.0, 100.0), to: p(100.0, 100.0), control: Some(p(50.0, 0.0)), style: ArrowStyle::Curved });
    assert!(hits(&curved, 50.0, 50.0, 3.0), "apex of the curve");
    assert!(!hits(&curved, 50.0, 100.0, 3.0), "the chord is not part of a curved arrow");
    assert!(hits(&curved, 98.0, 100.0, 3.0), "near the head");

    let pencil = ann(AnnotationKind::Pencil { points: vec![p(0.0, 0.0), p(50.0, 50.0), p(100.0, 0.0)] });
    assert!(hits(&pencil, 25.0, 25.0, 2.0));
    assert!(!hits(&pencil, 50.0, 10.0, 2.0));
}

#[test]
fn tapered_and_outline_arrows_hit_on_their_outline() {
    let tapered = ann(AnnotationKind::Arrow { from: p(0.0, 0.0), to: p(200.0, 0.0), control: None, style: ArrowStyle::Tapered });
    assert!(hits(&tapered, 100.0, 0.0, 0.0), "a tapered arrow is filled");
    assert!(!hits(&tapered, 100.0, 20.0, 1.0));
    let outline = ann(AnnotationKind::Arrow { from: p(0.0, 0.0), to: p(200.0, 0.0), control: None, style: ArrowStyle::Outline });
    assert!(hits(&outline, 100.0, 3.2, 0.0), "on the outline's edge");
    assert!(hits(&outline, 195.0, 0.0, 0.0), "inside the head");
    assert!(!hits(&outline, 100.0, 20.0, 1.0));
}

#[test]
fn region_text_and_counter_hits() {
    let square = Rect::new(10.0, 10.0, 40.0, 40.0);
    assert!(hits(&ann(AnnotationKind::Blur { rect: square, mode: BlurMode::Smooth }), 30.0, 30.0, 0.0));
    assert!(!hits(&ann(AnnotationKind::Pixelate { rect: square, block_size: 4, seed: 1 }), 80.0, 30.0, 2.0));
    let counter = ann(AnnotationKind::Counter { center: p(50.0, 50.0), number: 1, radius: 10.0 });
    assert!(hits(&counter, 58.0, 50.0, 0.0));
    assert!(!hits(&counter, 70.0, 50.0, 2.0));
    let text = ann(AnnotationKind::Text { origin: p(10.0, 10.0), string: "Hello".into(), font_size: 20.0, style: TextStylePreset::Plain });
    assert!(hits(&text, 20.0, 20.0, 0.0));
    assert!(!hits(&text, 300.0, 20.0, 0.0));
}

#[test]
fn translated_moves_everything_including_bounds_and_control_point() {
    let small = Rect::new(5.0, 5.0, 20.0, 10.0);
    let kinds = vec![
        AnnotationKind::Arrow { from: p(5.0, 50.0), to: p(90.0, 60.0), control: Some(p(40.0, 10.0)), style: ArrowStyle::Curved },
        AnnotationKind::Line { from: p(1.0, 2.0), to: p(30.0, 40.0) },
        AnnotationKind::Rect { rect: small, filled: true, corner_radius: 3.0 },
        AnnotationKind::Ellipse { rect: small, filled: false },
        AnnotationKind::Text { origin: p(9.0, 9.0), string: "hi".into(), font_size: 12.0, style: TextStylePreset::Pill },
        AnnotationKind::Counter { center: p(20.0, 20.0), number: 4, radius: 9.0 },
        AnnotationKind::Pencil { points: vec![p(1.0, 1.0), p(9.0, 4.0)] },
        AnnotationKind::Highlighter { points: vec![p(1.0, 1.0), p(9.0, 4.0)] },
        AnnotationKind::Blur { rect: small, mode: BlurMode::Secure },
        AnnotationKind::Pixelate { rect: small, block_size: 4, seed: 9 },
        AnnotationKind::Spotlight { rect: small },
        AnnotationKind::Image { rect: small, asset: "a".into() },
    ];
    for kind in kinds {
        let original = ann(kind);
        let moved = original.translated(13.0, -7.0);
        assert_eq!(moved.id, original.id);
        let (a, b) = (original.bounds(&TEXT), moved.bounds(&TEXT));
        assert!((b.min_x() - (a.min_x() + 13.0)).abs() < 1e-9, "{:?}", original.kind);
        assert!((b.min_y() - (a.min_y() - 7.0)).abs() < 1e-9, "{:?}", original.kind);
        assert!((b.width() - a.width()).abs() < 1e-9 && (b.height() - a.height()).abs() < 1e-9, "{:?}", original.kind);
        assert_eq!(moved.translated(-13.0, 7.0), original);
    }
}

#[test]
fn bounds_include_the_stroke_and_the_arrow_head() {
    let rect = ann_w(AnnotationKind::Rect { rect: Rect::new(30.0, 20.0, -10.0, 10.0), filled: false, corner_radius: 0.0 }, 6.0, 1);
    assert_eq!(rect.bounds(&TEXT), Rect::new(17.0, 17.0, 16.0, 16.0), "standardized and grown by half the stroke");
    let thin = ann_w(AnnotationKind::Line { from: p(0.0, 0.0), to: p(10.0, 0.0) }, 0.2, 1);
    assert_eq!(thin.bounds(&TEXT), Rect::new(-0.5, -0.5, 11.0, 1.0), "a stroke counts as at least 1 wide");
    let arrow = ann_w(AnnotationKind::Arrow { from: p(0.0, 0.0), to: p(100.0, 0.0), control: None, style: ArrowStyle::Classic }, 4.0, 1);
    // Head length max(4 × 4.2, 14) = 16.8, half width 8.4, plus half the stroke and 1.
    assert_close(arrow.bounds(&TEXT), Rect::new(-3.0, -11.4, 106.0, 22.8));
    let counter = ann(AnnotationKind::Counter { center: p(5.0, 5.0), number: 1, radius: 0.0 });
    assert_eq!(counter.bounds(&TEXT), Rect::new(4.0, 4.0, 2.0, 2.0), "a counter is at least 1 in radius");
}

#[test]
fn document_picks_the_topmost_hit() {
    let mut doc = Document::new("b", Size::new(100.0, 100.0), 1.0);
    let under = ann_w(AnnotationKind::Rect { rect: Rect::new(0.0, 0.0, 100.0, 100.0), filled: true, corner_radius: 0.0 }, 4.0, 1);
    let over = ann_w(AnnotationKind::Rect { rect: Rect::new(20.0, 20.0, 30.0, 30.0), filled: true, corner_radius: 0.0 }, 4.0, 2);
    doc.annotations = vec![under.clone(), over.clone()];
    assert_eq!(doc.annotation_id_at(p(30.0, 30.0), 1.0, &TEXT), Some(over.id));
    assert_eq!(doc.annotation_id_at(p(80.0, 80.0), 1.0, &TEXT), Some(under.id));
    assert_eq!(doc.annotation_id_at(p(300.0, 300.0), 1.0, &TEXT), None);
}

#[test]
fn a_freehand_stroke_is_smoothed_into_cubic_curves_through_its_points() {
    assert!(smoothed_path(&[]).is_empty());
    assert_eq!(smoothed_path(&[p(1.0, 1.0)]), [PathElement::MoveTo(p(1.0, 1.0)), PathElement::LineTo(p(1.0, 1.0))]);
    assert_eq!(
        smoothed_path(&[p(0.0, 0.0), p(0.2, 0.2), p(10.0, 0.0)]),
        [PathElement::MoveTo(p(0.0, 0.0)), PathElement::LineTo(p(10.0, 0.0))],
        "points closer than half a pixel collapse"
    );
    let path = smoothed_path(&[p(0.0, 0.0), p(6.0, 6.0), p(12.0, 0.0)]);
    let points: Vec<Point> = path
        .iter()
        .flat_map(|e| match *e {
            PathElement::MoveTo(a) | PathElement::LineTo(a) => vec![a],
            PathElement::CurveTo { control1, control2, to } => vec![control1, control2, to],
        })
        .collect();
    assert!(matches!(path.as_slice(), [PathElement::MoveTo(_), PathElement::CurveTo { .. }, PathElement::CurveTo { .. }]));
    let want = [p(0.0, 0.0), p(1.0, 1.0), p(4.0, 6.0), p(6.0, 6.0), p(8.0, 6.0), p(11.0, 1.0), p(12.0, 0.0)];
    assert!(points.iter().zip(want).all(|(a, b)| a.distance(b) < 1e-9), "{points:?}");
}

fn assert_close(a: Rect, b: Rect) {
    let d = [a.min_x() - b.min_x(), a.min_y() - b.min_y(), a.width() - b.width(), a.height() - b.height()];
    assert!(d.iter().all(|d| d.abs() < 1e-9), "{a:?} != {b:?}");
}
