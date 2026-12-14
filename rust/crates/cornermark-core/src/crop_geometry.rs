//! Crop rectangle maths in display canvas pixels, kept free of views so it reads as the rules it is (Swift
//! `CornermarkEditor/CropGeometry.swift`).

use crate::geometry::{Point, Rect};

pub const MINIMUM_SIDE: f64 = 8.0;

/// `value` moved onto the nearest of `targets` within `threshold`; the later of equally near targets wins.
pub fn snap(value: f64, targets: &[f64], threshold: f64) -> f64 {
    let (mut best, mut best_distance) = (value, threshold);
    for &t in targets {
        if (t - value).abs() <= best_distance {
            best = t;
            best_distance = (t - value).abs();
        }
    }
    best
}

fn clamp(p: Point, b: &Rect) -> Point {
    Point::new(smin(smax(p.x, b.min_x()), b.max_x()), smin(smax(p.y, b.min_y()), b.max_y()))
}

/// Drags the (`x`, `y`) handle of `r` to `raw` (each -1, 0 or 1). Edges snap to the canvas edges and centre lines within
/// `threshold`; with a `ratio` the rect keeps that width / height.
pub fn resized(r: &Rect, x: i32, y: i32, raw: Point, ratio: Option<f64>, bounds: &Rect, threshold: f64) -> Rect {
    let mut p = clamp(raw, bounds);
    if x != 0 {
        p.x = snap(p.x, &[bounds.min_x(), bounds.mid_x(), bounds.max_x()], threshold);
    }
    if y != 0 {
        p.y = snap(p.y, &[bounds.min_y(), bounds.mid_y(), bounds.max_y()], threshold);
    }

    let Some(ratio) = ratio.filter(|r| *r > 0.0) else {
        let (mut x0, mut x1, mut y0, mut y1) = (r.min_x(), r.max_x(), r.min_y(), r.max_y());
        if x < 0 {
            x0 = p.x;
        } else if x > 0 {
            x1 = p.x;
        }
        if y < 0 {
            y0 = p.y;
        } else if y > 0 {
            y1 = p.y;
        }
        return Rect::new(smin(x0, x1), smin(y0, y1), smax((x1 - x0).abs(), MINIMUM_SIDE), smax((y1 - y0).abs(), MINIMUM_SIDE))
            .intersection(bounds);
    };

    let anchor = Point::new(if x < 0 { r.max_x() } else { r.min_x() }, if y < 0 { r.max_y() } else { r.min_y() });
    if x != 0 && y != 0 {
        let (mut w, mut h) = ((p.x - anchor.x).abs(), (p.y - anchor.y).abs());
        if w / smax(h, 0.0001) > ratio {
            h = w / ratio;
        } else {
            w = h * ratio;
        }
        let sx = if p.x < anchor.x { -1.0 } else { 1.0 };
        let sy = if p.y < anchor.y { -1.0 } else { 1.0 };
        let room_w = if sx < 0.0 { anchor.x - bounds.min_x() } else { bounds.max_x() - anchor.x };
        let room_h = if sy < 0.0 { anchor.y - bounds.min_y() } else { bounds.max_y() - anchor.y };
        let k = smin(smin(1.0, room_w / smax(w, 0.0001)), room_h / smax(h, 0.0001));
        w = smax(w * k, MINIMUM_SIDE);
        h = w / ratio;
        let end = Point::new(anchor.x + sx * w, anchor.y + sy * h);
        return Rect::new(smin(anchor.x, end.x), smin(anchor.y, end.y), w, h);
    }
    if x != 0 {
        let w = (p.x - anchor.x).abs();
        let sx = if p.x < anchor.x { -1.0 } else { 1.0 };
        let room_w = if sx < 0.0 { anchor.x - bounds.min_x() } else { bounds.max_x() - anchor.x };
        let room_h = 2.0 * smin(r.mid_y() - bounds.min_y(), bounds.max_y() - r.mid_y());
        let w = smax(smin(smin(w, room_w), room_h * ratio), MINIMUM_SIDE);
        let h = w / ratio;
        let end = anchor.x + sx * w;
        return Rect::new(smin(anchor.x, end), r.mid_y() - h / 2.0, w, h);
    }
    let h = (p.y - anchor.y).abs();
    let sy = if p.y < anchor.y { -1.0 } else { 1.0 };
    let room_h = if sy < 0.0 { anchor.y - bounds.min_y() } else { bounds.max_y() - anchor.y };
    let room_w = 2.0 * smin(r.mid_x() - bounds.min_x(), bounds.max_x() - r.mid_x());
    let h = smax(smin(smin(h, room_h), room_w / ratio), MINIMUM_SIDE);
    let w = h * ratio;
    let end = anchor.y + sy * h;
    Rect::new(r.mid_x() - w / 2.0, smin(anchor.y, end), w, h)
}

/// Slides `r` by `delta`, staying inside `bounds` and snapping its edges and centre to the canvas.
pub fn moved(r: &Rect, delta: Point, bounds: &Rect, threshold: f64) -> Rect {
    let (w, h) = (r.width(), r.height());
    let mut o = Point::new(r.min_x() + delta.x, r.min_y() + delta.y);
    o.x = smin(smax(o.x, bounds.min_x()), bounds.max_x() - w);
    o.y = smin(smax(o.y, bounds.min_y()), bounds.max_y() - h);
    o.x = snap(o.x, &[bounds.min_x(), bounds.mid_x() - w / 2.0, bounds.max_x() - w], threshold);
    o.y = snap(o.y, &[bounds.min_y(), bounds.mid_y() - h / 2.0, bounds.max_y() - h], threshold);
    Rect::from_origin_size(o, r.size)
}

/// The largest rect of `ratio` that fits inside `r`, centred on it.
pub fn conformed(r: &Rect, ratio: f64) -> Rect {
    if !(ratio > 0.0 && r.height() > 0.0) {
        return *r;
    }
    let (mut w, mut h) = (r.width(), r.height());
    if w / h > ratio {
        w = h * ratio;
    } else {
        h = w / ratio;
    }
    Rect::new(r.mid_x() - w / 2.0, r.mid_y() - h / 2.0, w, h)
}

/// Swift's `max(a, b)`: `b` when `a < b`, else `a`.
fn smax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// Swift's `min(a, b)`: `b` when `b < a`, else `a`.
fn smin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
