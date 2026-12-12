//! Rect semantics the Swift code leans on (CoreGraphics' CGRect). The expected values were printed by
//! CoreGraphics itself on macOS, so the Rust rect behaves the same on every platform.

use cornermark_core::geometry::{Point, Rect, Size, distance_to_polyline, distance_to_segment, point_in_polygon};

fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}

#[test]
fn rects_that_only_touch_intersect_in_an_empty_rect_and_apart_ones_in_the_null_rect() {
    let a = r(0.0, 0.0, 10.0, 10.0);
    let touch = a.intersection(&r(10.0, 0.0, 10.0, 10.0));
    assert_eq!(touch, r(10.0, 0.0, 0.0, 10.0));
    assert!(!touch.is_null() && touch.is_empty());
    let apart = a.intersection(&r(11.0, 0.0, 10.0, 10.0));
    assert!(apart.is_null() && apart.is_empty());
    assert!(Rect::NULL.intersection(&a).is_null());
    assert_eq!(r(2.0, 2.0, 0.0, 0.0).intersection(&a), r(2.0, 2.0, 0.0, 0.0));
}

#[test]
fn contains_is_half_open_and_an_empty_rect_contains_nothing() {
    let a = r(0.0, 0.0, 10.0, 10.0);
    assert!(a.contains(Point::new(0.0, 0.0)));
    assert!(a.contains(Point::new(9.999, 9.999)));
    assert!(!a.contains(Point::new(10.0, 5.0)));
    assert!(!r(1.0, 1.0, 0.0, 0.0).contains(Point::new(1.0, 1.0)));
}

#[test]
fn a_negative_size_reads_as_its_standardized_rect() {
    let n = r(10.0, 10.0, -5.0, -5.0);
    assert_eq!((n.min_x(), n.max_x(), n.width(), n.mid_x()), (5.0, 10.0, 5.0, 7.5));
    assert_eq!(n, r(5.0, 5.0, 5.0, 5.0));
    assert!(n.contains(Point::new(6.0, 6.0)));
    assert_eq!(n.offset_by(1.0, 1.0), r(6.0, 6.0, 5.0, 5.0));
    assert_eq!(r(0.0, 0.0, 10.0, 10.0).union(&n), r(0.0, 0.0, 10.0, 10.0));
}

#[test]
fn union_skips_only_the_null_rect_and_inset_past_the_middle_is_null() {
    let a = r(0.0, 0.0, 10.0, 10.0);
    assert_eq!(Rect::NULL.union(&a), a);
    assert_eq!(r(100.0, 100.0, 0.0, 0.0).union(&a), r(0.0, 0.0, 100.0, 100.0));
    assert!(r(0.0, 0.0, 4.0, 4.0).inset_by(3.0, 3.0).is_null());
    assert!(Rect::NULL.inset_by(-2.0, -2.0).is_null());
    assert_eq!(Rect::NULL, Rect::NULL);
    assert_eq!(r(0.0, 0.0, 0.0, 0.0), Rect::ZERO);
    assert_eq!(Rect::from_origin_size(Point::new(1.0, 2.0), Size::new(3.0, 4.0)), r(1.0, 2.0, 3.0, 4.0));
}

#[test]
fn integral_clamped_grows_to_whole_pixels_inside_the_bounds() {
    let bounds = r(0.0, 0.0, 100.0, 80.0);
    assert_eq!(r(-10.0, 10.4, 60.2, 200.0).integral_clamped(&bounds), r(0.0, 10.0, 51.0, 70.0));
    assert!(r(500.0, 500.0, 10.0, 10.0).integral_clamped(&bounds).is_null());
}

#[test]
fn distances_to_segments_polylines_and_polygons() {
    let a = Point::new(0.0, 0.0);
    let b = Point::new(10.0, 0.0);
    assert_eq!(distance_to_segment(Point::new(5.0, 3.0), a, b), 3.0);
    assert_eq!(distance_to_segment(Point::new(13.0, 4.0), a, b), 5.0);
    assert_eq!(distance_to_segment(Point::new(3.0, 4.0), a, a), 5.0);
    assert_eq!(distance_to_polyline(Point::new(1.0, 1.0), &[], false), f64::INFINITY);
    let square = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0), Point::new(0.0, 10.0)];
    // Open, the left side is missing and the nearest points are its corners; closed, the side is there.
    assert_eq!(distance_to_polyline(Point::new(-2.0, 5.0), &square, false), 29.0_f64.sqrt());
    assert_eq!(distance_to_polyline(Point::new(-2.0, 5.0), &square, true), 2.0);
    assert_eq!(distance_to_polyline(Point::new(3.0, 4.0), &square[..1], false), 5.0);
    assert!(point_in_polygon(Point::new(5.0, 5.0), &square));
    assert!(!point_in_polygon(Point::new(15.0, 5.0), &square));
}
