//! `Tests/CornermarkCoreTests/AnnotationRenderingTests.swift`, ported: every mark paints inside
//! its own bounds, and the styles behave as Swift's do.

mod support;

use cornermark_core::document::{Annotation, AnnotationKind as K, ArrowStyle, BlurMode, Rgba};
use cornermark_core::geometry::{Point, Rect};
use cornermark_render::{FontText, Image, source_composite};
use support::*;

struct Diff {
    inside: usize,
    outside: usize,
    after: Pixels,
    before: Pixels,
}

fn diff_on(kind: K, base: Image, color: Rgba, width: f64, margin: f64, extra: impl FnOnce(&cornermark_render::Assets)) -> Diff {
    let (plain, assets) = document(base, vec![]);
    extra(&assets);
    let mut doc = plain.clone();
    let a = annotation(kind, color, width);
    doc.annotations = vec![a.clone()];
    let (before, after) = (draw(&plain, &assets), draw(&doc, &assets));
    let (inside, outside) = Pixels::changed(&before, &after, &a.bounds(&FontText).inflated(margin), 0);
    Diff { inside, outside, after, before }
}

fn diff(kind: K, margin: f64) -> Diff {
    diff_on(kind, detail(260, 170), RED, 4.0, margin, |_| {})
}

fn assert_local(kind: K, min_changed: usize) {
    let d = diff(kind.clone(), 3.0);
    assert!(d.inside >= min_changed, "{kind:?} barely changed anything ({})", d.inside);
    assert_eq!(d.outside, 0, "{kind:?} painted outside its bounds");
}

fn white() -> Image {
    solid(260, 170, Rgba::opaque(1.0, 1.0, 1.0))
}

const PAINTED: Px = Px(230, 26, 26, 255);

#[test]
fn arrow_styles_paint_inside_their_bounds() {
    for &style in ArrowStyle::ALL {
        assert_local(
            K::Arrow { from: Point::new(30.0, 150.0), to: Point::new(220.0, 110.0), control: Some(Point::new(120.0, 160.0)), style },
            150,
        );
    }
}

#[test]
fn curved_arrow_follows_its_control_point_while_other_styles_ignore_it() {
    let (from, to) = (Point::new(30.0, 150.0), Point::new(230.0, 150.0));
    let rendered = |style, control| {
        let (doc, assets) = document(white(), vec![mark(K::Arrow { from, to, control, style })]);
        draw(&doc, &assets)
    };
    let curved = rendered(ArrowStyle::Curved, Some(Point::new(130.0, 50.0)));
    // The apex of the quadratic is halfway between the chord and the control point.
    assert!((0..8).any(|dy| curved.at(130, 100 + dy).max_diff(Px::WHITE) > 100), "curved shaft passes the apex near y=100");
    assert!(curved.at(130, 150).max_diff(Px::WHITE) < 10, "the chord itself is not drawn");
    let bent = rendered(ArrowStyle::Classic, Some(Point::new(130.0, 50.0)));
    let straight = rendered(ArrowStyle::Classic, None);
    assert_eq!(Pixels::changed(&bent, &straight, &Rect::ZERO, 0).1, 0);
}

#[test]
fn line_rect_ellipse_variants() {
    let r = Rect::new(40.0, 40.0, 120.0, 80.0);
    assert_local(K::Line { from: Point::new(20.0, 20.0), to: Point::new(240.0, 60.0) }, 40);
    for (filled, radius) in [(false, 0.0), (true, 0.0), (false, 24.0), (true, 24.0)] {
        assert_local(K::Rect { rect: r, filled, corner_radius: radius }, 40);
    }
    assert_local(K::Ellipse { rect: r, filled: false }, 40);
    assert_local(K::Ellipse { rect: r, filled: true }, 40);
}

#[test]
fn rect_outline_versus_fill() {
    let r = Rect::new(40.0, 40.0, 120.0, 80.0);
    let rect = |filled, corner_radius| diff_on(K::Rect { rect: r, filled, corner_radius }, white(), RED, 4.0, 3.0, |_| {}).after;
    let outline = rect(false, 0.0);
    assert!(outline.at(100, 40).is_near(PAINTED, 12), "edge is stroked");
    assert_eq!(outline.at(100, 80), Px::WHITE, "interior of an outline stays untouched");
    let filled = rect(true, 0.0);
    assert!(filled.at(100, 80).is_near(PAINTED, 12), "fill covers the interior");
    let rounded = rect(true, 30.0);
    assert_eq!(rounded.at(41, 41), Px::WHITE, "rounded corner leaves the corner pixel alone");
    assert!(rounded.at(100, 41).is_near(PAINTED, 12));
}

#[test]
fn ellipse_fill_leaves_bounding_box_corner_alone() {
    let a = diff_on(K::Ellipse { rect: Rect::new(40.0, 40.0, 120.0, 80.0), filled: true }, white(), RED, 4.0, 3.0, |_| {}).after;
    assert!(a.at(100, 80).is_near(PAINTED, 12));
    assert_eq!(a.at(42, 42), Px::WHITE);
}

#[test]
fn counter_draws_centered_disc() {
    let d = diff_on(K::Counter { center: Point::new(130.0, 85.0), number: 7, radius: 22.0 }, white(), RED, 4.0, 3.0, |_| {});
    assert_eq!(d.outside, 0);
    assert!(d.after.at(130 + 19, 85).is_near(PAINTED, 12), "disc fill near the rim");
    assert_eq!(d.after.at(130 + 30, 85), Px::WHITE);
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 63..=107 {
        for x in 108..=152 {
            let p = d.after.at(x, y);
            if p.0 > 200 && p.1 > 200 && p.2 > 200 && f64::from(x - 130).hypot(f64::from(y - 85)) < 16.0 {
                sx += f64::from(x);
                sy += f64::from(y);
                n += 1.0;
            }
        }
    }
    assert!(n > 10.0, "digit ink (white on the disc) exists");
    assert!((sx / n - 130.0).abs() <= 4.0, "digit is centred horizontally ({})", sx / n);
    assert!((sy / n - 85.0).abs() <= 4.0, "digit is centred vertically ({})", sy / n);
}

#[test]
fn pencil_smooths_through_points_and_highlighter_multiplies() {
    let zigzag: Vec<Point> = (0..9).map(|i| Point::new(20.0 + f64::from(i) * 28.0, if i % 2 == 0 { 40.0 } else { 120.0 })).collect();
    assert_local(K::Pencil { points: zigzag }, 300);
    assert_local(K::Pencil { points: vec![Point::new(100.0, 100.0)] }, 6);

    let base = Picture::new(260, 170, Rgba::opaque(0.86, 0.86, 0.86)).fill(100, 70, 60, 20, Rgba::opaque(0.0, 0.0, 0.0)).image();
    let d = diff_on(
        K::Highlighter { points: vec![Point::new(20.0, 80.0), Point::new(240.0, 80.0)] },
        base,
        Rgba::opaque(1.0, 1.0, 0.0),
        28.0,
        3.0,
        |_| {},
    );
    assert_eq!(d.outside, 0);
    assert!(d.before.at(40, 80).max_diff(Px::rgb(219, 219, 219)) <= 2);
    let tinted = d.after.at(40, 80);
    assert!(tinted.0 > 200, "red channel survives multiplication by yellow");
    assert!(tinted.2 < 140, "blue channel is pulled down");
    assert!(tinted.2 > 60, "highlighter stays translucent rather than opaque yellow");
    assert_eq!(d.after.at(130, 80), Px::BLACK, "ink underneath remains fully dark under multiply");
}

#[test]
fn blur_smooth_changes_region_only() {
    let d = diff(K::Blur { rect: Rect::new(10.0, 10.0, 110.0, 60.0), mode: BlurMode::Smooth }, 0.0);
    assert!(d.inside > 500);
    assert_eq!(d.outside, 0);
    let energy = |p: &Pixels| (13..100).map(|x| (p.at(x, 30).0 - p.at(x + 1, 30).0).abs()).sum::<i32>();
    assert!(energy(&d.after) * 4 < energy(&d.before), "edge energy drops sharply");
}

#[test]
fn pixelate_produces_uniform_blocks_and_is_local() {
    let d = diff(K::Pixelate { rect: Rect::new(8.0, 60.0, 120.0, 60.0), block_size: 10, seed: 42 }, 0.0);
    assert!(d.inside > 500);
    assert_eq!(d.outside, 0);
    for (bx, by) in [(0, 0), (3, 2), (11, 5)] {
        let (x0, y0) = (8 + bx * 10, 60 + by * 10);
        let first = d.after.at(x0, y0);
        for y in y0..y0 + 10 {
            for x in x0..(x0 + 10).min(128) {
                assert_eq!(d.after.at(x, y), first, "block ({bx},{by}) is not flat");
            }
        }
    }
}

#[test]
fn pixelate_is_deterministic_per_seed_and_differs_across_seeds() {
    let rect = Rect::new(8.0, 60.0, 120.0, 60.0);
    let a1 = diff(K::Pixelate { rect, block_size: 10, seed: 7 }, 0.0).after;
    let a2 = diff(K::Pixelate { rect, block_size: 10, seed: 7 }, 0.0).after;
    let b = diff(K::Pixelate { rect, block_size: 10, seed: 8 }, 0.0).after;
    assert_eq!(Pixels::changed(&a1, &a2, &rect, 0), (0, 0));
    let across = Pixels::changed(&a1, &b, &rect, 0);
    assert!(across.0 > 2000, "most pixels of the region change with the seed");
    assert_eq!(across.1, 0);
}

#[test]
fn pixelate_jitter_stays_near_the_block_average() {
    let flat = solid(100, 100, Rgba::opaque(0.5, 0.5, 0.5));
    let d = diff_on(K::Pixelate { rect: Rect::new(0.0, 0.0, 100.0, 100.0), block_size: 20, seed: 99 }, flat, RED, 4.0, 0.0, |_| {});
    let mut distinct = std::collections::HashSet::new();
    for by in 0..5 {
        for bx in 0..5 {
            let p = d.after.at(bx * 20 + 3, by * 20 + 3);
            assert!((p.0 - 128).abs() <= 14);
            distinct.insert((p.0, p.1, p.2));
        }
    }
    assert!(distinct.len() > 8, "blocks over identical content still get different values");
}

#[test]
fn secure_blur_destroys_high_frequency_detail_and_smooth_blur_keeps_more() {
    let stripes = |phase: u32| {
        let mut p = Picture::new(200, 100, Rgba::opaque(1.0, 1.0, 1.0));
        for x in (phase..200).step_by(2) {
            p = p.fill(x, 0, 1, 100, Rgba::opaque(0.0, 0.0, 0.0));
        }
        p.image()
    };
    let rect = Rect::new(20.0, 10.0, 160.0, 80.0);
    let energy = |p: &Pixels| (30..170).map(|x| (p.at(x, 50).0 - p.at(x + 1, 50).0).abs()).sum::<i32>();
    let secure = |phase| diff_on(K::Blur { rect, mode: BlurMode::Secure }, stripes(phase), RED, 4.0, 0.0, |_| {});
    let before = secure(0);
    assert!(energy(&before.before) > 30_000);
    assert!(energy(&before.after) < 400, "secure blur leaves essentially no 1 px detail");
    let shifted = secure(1);
    let max_delta = (30..170).map(|x| (before.after.at(x, 50).0 - shifted.after.at(x, 50).0).abs()).max().unwrap();
    assert!(max_delta <= 3, "two inputs that differ only in fine detail redact to the same output");
    let smooth = diff_on(K::Blur { rect, mode: BlurMode::Smooth }, stripes(0), RED, 4.0, 0.0, |_| {});
    assert!(energy(&smooth.after) < energy(&smooth.before) / 4);
}

#[test]
fn spotlight_dims_everything_outside_the_rect() {
    let d = diff_on(K::Spotlight { rect: Rect::new(70.0, 40.0, 100.0, 70.0) }, white(), RED, 4.0, 3.0, |_| {});
    assert_eq!(d.after.at(120, 70), Px::WHITE, "inside the spotlight is untouched");
    assert!(d.after.at(10, 10).0 < 140);
    assert!(d.after.at(250, 160).0 < 140);
    assert_eq!(d.after.at(10, 10), d.after.at(250, 160));
    assert!(d.after.at(10, 10).0 > 60, "dim, not black");
}

#[test]
fn image_annotation_composites_asset_into_its_rect() {
    let patch = Picture::new(8, 4, Rgba::opaque(0.0, 0.0, 1.0)).fill(0, 2, 8, 2, Rgba::opaque(0.0, 1.0, 0.0)).image();
    let d = diff_on(K::Image { rect: Rect::new(60.0, 40.0, 80.0, 40.0), asset: "patch".into() }, white(), RED, 4.0, 0.0, |a| {
        a.insert("patch", patch)
    });
    assert_eq!(d.outside, 0);
    assert!(d.after.at(100, 45).is_near(Px::BLUE, 4), "top half of the asset is on top");
    assert!(d.after.at(100, 75).is_near(Px::GREEN, 4), "bottom half of the asset is at the bottom");
}

#[test]
fn redaction_sees_annotations_painted_before_it() {
    let base = solid(100, 60, Rgba::opaque(1.0, 1.0, 1.0));
    let marker =
        annotation(K::Rect { rect: Rect::new(10.0, 10.0, 80.0, 40.0), filled: true, corner_radius: 0.0 }, Rgba::opaque(0.0, 0.0, 0.0), 4.0);
    let redact = mark(K::Pixelate { rect: Rect::new(0.0, 0.0, 100.0, 60.0), block_size: 50, seed: 1 });
    let (mut doc, assets) = document(base, vec![marker.clone(), redact.clone()]);
    let covered = draw(&doc, &assets);
    doc.annotations = vec![redact, marker];
    let afterwards = draw(&doc, &assets);
    assert!((40..130).contains(&covered.at(50, 30).0), "pixelate after the marker averages the marker in");
    assert!(afterwards.at(50, 30).is_near(Px::BLACK, 2), "pixelate before the marker leaves the marker crisp");
}

#[test]
fn excluding_skips_one_annotation() {
    let black = Rgba::opaque(0.0, 0.0, 0.0);
    let rect = |x| K::Rect { rect: Rect::new(x, 10.0, 40.0, 40.0), filled: true, corner_radius: 0.0 };
    let a: Annotation = annotation(rect(10.0), black, 4.0);
    let b = annotation(rect(50.0), black, 4.0);
    let (doc, assets) = document(solid(100, 60, Rgba::opaque(1.0, 1.0, 1.0)), vec![a.clone(), b]);
    let p = Pixels(source_composite(&doc, &assets, Some(a.id)).unwrap().to_image());
    assert_eq!(p.at(30, 30), Px::WHITE);
    assert!(p.at(70, 30).is_near(Px::BLACK, 2));
}
