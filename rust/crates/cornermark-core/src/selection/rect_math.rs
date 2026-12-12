//! Geometry for selections (Swift `RectMath`). Everything is global AppKit points (y up) and snaps to the owning
//! display's pixel grid, so a selection always maps to whole pixels of the frozen image.

use super::Handle;
use crate::geometry::{Point, Rect, Size};

pub fn snap(v: f64, scale: f64) -> f64 {
    (v * scale).round() / scale
}

pub fn clamp(p: Point, b: &Rect) -> Point {
    Point::new(p.x.max(b.min_x()).min(b.max_x()), p.y.max(b.min_y()).min(b.max_y()))
}

pub fn snap_point(p: Point, scale: f64, b: &Rect) -> Point {
    clamp(Point::new(snap(p.x, scale), snap(p.y, scale)), b)
}

/// Swift's `max(a, b)`: `b` when `a < b`, else `a`.
fn smax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// Swift's `min(a, b)`: `b` when `b < a`, else `a`.
fn smin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Rect spanned by `anchor` and `point`; with `ratio` (width / height) the larger demand wins and the result is shrunk
/// until it fits `bounds`.
pub fn make(anchor: Point, point: Point, ratio: Option<f64>, bounds: &Rect, scale: f64) -> Rect {
    let (dx, dy) = (point.x - anchor.x, point.y - anchor.y);
    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
    let max_w = if sx > 0.0 { bounds.max_x() - anchor.x } else { anchor.x - bounds.min_x() };
    let max_h = if sy > 0.0 { bounds.max_y() - anchor.y } else { anchor.y - bounds.min_y() };
    let (mut w, mut h) = (dx.abs(), dy.abs());
    if let Some(ratio) = ratio {
        w = smax(w, h * ratio);
        h = w / ratio;
        if w > max_w {
            w = max_w;
            h = w / ratio;
        }
        if h > max_h {
            h = max_h;
            w = h * ratio;
        }
    } else {
        w = smin(w, max_w);
        h = smin(h, max_h);
    }
    w = smin(snap(w, scale), max_w);
    h = smin(snap(h, scale), max_h);
    Rect::new(if sx > 0.0 { anchor.x } else { anchor.x - w }, if sy > 0.0 { anchor.y } else { anchor.y - h }, w, h)
}

/// Rect centred on `c` that reaches `point`, so it grows both ways. With `ratio` the larger demand wins, and it shrinks
/// until it fits `bounds` without moving its centre.
pub fn centered(c: Point, point: Point, ratio: Option<f64>, bounds: &Rect, scale: f64) -> Rect {
    let max_w = 2.0 * smax(0.0, smin(c.x - bounds.min_x(), bounds.max_x() - c.x));
    let max_h = 2.0 * smax(0.0, smin(c.y - bounds.min_y(), bounds.max_y() - c.y));
    let (mut w, mut h) = (2.0 * (point.x - c.x).abs(), 2.0 * (point.y - c.y).abs());
    if let Some(ratio) = ratio {
        w = smax(w, h * ratio);
        h = w / ratio;
        if w > max_w {
            w = max_w;
            h = w / ratio;
        }
        if h > max_h {
            h = max_h;
            w = h * ratio;
        }
    } else {
        w = smin(w, max_w);
        h = smin(h, max_h);
    }
    w = snap(w, scale);
    h = snap(h, scale);
    fit(Rect::new(snap(c.x - w / 2.0, scale), snap(c.y - h / 2.0, scale), w, h), bounds)
}

/// A handle dragged with Option: the opposite side moves the same amount, so the centre stays put.
pub fn resize_centered(o: &Rect, handle: Handle, raw: Point, ratio: Option<f64>, bounds: &Rect, scale: f64) -> Rect {
    let c = Point::new(o.mid_x(), o.mid_y());
    let (hx, hy) = handle.axes();
    let mut p = clamp(raw, bounds);
    // An edge handle drives one axis. The other keeps its size, or follows the ratio.
    if hx == 0 {
        p.x = ratio.map(|r| c.x + (p.y - c.y).abs() * r).unwrap_or(o.max_x());
    }
    if hy == 0 {
        p.y = ratio.map(|r| c.y + (p.x - c.x).abs() / r).unwrap_or(o.max_y());
    }
    let r = centered(c, p, ratio, bounds, scale);
    let min_side = 1.0 / scale;
    Rect::new(r.min_x(), r.min_y(), smax(min_side, r.width()), smax(min_side, r.height()))
}

pub fn resize(o: &Rect, handle: Handle, raw: Point, ratio: Option<f64>, bounds: &Rect, scale: f64) -> Rect {
    let p = clamp(raw, bounds);
    let (hx, hy) = handle.axes();
    let min_side = 1.0 / scale;

    if hx != 0 && hy != 0 {
        let anchor = Point::new(if hx > 0 { o.min_x() } else { o.max_x() }, if hy > 0 { o.min_y() } else { o.max_y() });
        return ensure_min(&make(anchor, p, ratio, bounds, scale), min_side, anchor);
    }

    let Some(ratio) = ratio else {
        let (mut x0, mut x1, mut y0, mut y1) = (o.min_x(), o.max_x(), o.min_y(), o.max_y());
        if hx > 0 {
            x1 = p.x;
        } else if hx < 0 {
            x0 = p.x;
        }
        if hy > 0 {
            y1 = p.y;
        } else if hy < 0 {
            y0 = p.y;
        }
        let r = Rect::new(smin(x0, x1), smin(y0, y1), (x1 - x0).abs(), (y1 - y0).abs());
        return Rect::new(
            snap(r.min_x(), scale),
            snap(r.min_y(), scale),
            smax(min_side, snap(r.width(), scale)),
            smax(min_side, snap(r.height(), scale)),
        );
    };

    if hx != 0 {
        let fixed = if hx > 0 { o.min_x() } else { o.max_x() };
        let mut w = smin((p.x - fixed).abs(), if hx > 0 { bounds.max_x() - fixed } else { fixed - bounds.min_x() });
        let mut h = w / ratio;
        let max_h = 2.0 * smin(o.mid_y() - bounds.min_y(), bounds.max_y() - o.mid_y());
        if h > max_h {
            h = max_h;
            w = h * ratio;
        }
        w = smax(min_side, snap(w, scale));
        h = smax(min_side, snap(h, scale));
        return Rect::new(if hx > 0 { fixed } else { fixed - w }, snap(o.mid_y() - h / 2.0, scale), w, h);
    }
    let fixed = if hy > 0 { o.min_y() } else { o.max_y() };
    let mut h = smin((p.y - fixed).abs(), if hy > 0 { bounds.max_y() - fixed } else { fixed - bounds.min_y() });
    let mut w = h * ratio;
    let max_w = 2.0 * smin(o.mid_x() - bounds.min_x(), bounds.max_x() - o.mid_x());
    if w > max_w {
        w = max_w;
        h = w / ratio;
    }
    w = smax(min_side, snap(w, scale));
    h = smax(min_side, snap(h, scale));
    Rect::new(snap(o.mid_x() - w / 2.0, scale), if hy > 0 { fixed } else { fixed - h }, w, h)
}

fn ensure_min(r: &Rect, min_side: f64, anchor: Point) -> Rect {
    let (w, h) = (smax(r.width(), min_side), smax(r.height(), min_side));
    Rect::new(
        if (r.min_x() - anchor.x).abs() < 1e-6 { anchor.x } else { anchor.x - w },
        if (r.min_y() - anchor.y).abs() < 1e-6 { anchor.y } else { anchor.y - h },
        w,
        h,
    )
}

/// Translated (and, if larger than `bounds`, shrunk keeping its aspect) to lie inside `bounds`.
pub fn fit(r: Rect, b: &Rect) -> Rect {
    let mut out = r;
    if out.width() > b.width() || out.height() > b.height() {
        let k = smin(b.width() / out.width(), b.height() / out.height());
        out.size = Size::new(out.width() * k, out.height() * k);
    }
    out.origin.x = smin(smax(out.min_x(), b.min_x()), b.max_x() - out.width());
    out.origin.y = smin(smax(out.min_y(), b.min_y()), b.max_y() - out.height());
    out
}

/// New size with the top-left corner pinned, as a typed size field implies.
pub fn sized(r: &Rect, width: Option<f64>, height: Option<f64>, ratio: Option<f64>, bounds: &Rect, scale: f64) -> Rect {
    let (mut w, mut h) = (width.unwrap_or(r.width()), height.unwrap_or(r.height()));
    if let Some(ratio) = ratio {
        if width.is_some() {
            h = w / ratio;
        } else if height.is_some() {
            w = h * ratio;
        }
    }
    w = smax(1.0 / scale, w);
    h = smax(1.0 / scale, h);
    if ratio.is_some() {
        let k = smin(smin(1.0, bounds.width() / w), bounds.height() / h);
        w *= k;
        h *= k;
    } else {
        w = smin(w, bounds.width());
        h = smin(h, bounds.height());
    }
    fit(Rect::new(r.min_x(), r.max_y() - snap(h, scale), snap(w, scale), snap(h, scale)), bounds)
}
