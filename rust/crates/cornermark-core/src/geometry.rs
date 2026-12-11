//! Points, sizes and rects with CoreGraphics' semantics (Swift `Geometry.swift` and the CGRect rules the Swift code
//! leans on): a rect keeps the origin and size it was given, reads as its standardized form, and the null rect is what
//! two disjoint rects intersect in.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn perpendicular(self) -> Point {
        Point::new(-self.y, self.x)
    }

    pub fn distance(self, other: Point) -> f64 {
        (self - other).length()
    }

    pub fn normalized(self) -> Point {
        let l = self.length();
        if l > 1e-9 { Point::new(self.x / l, self.y / l) } else { Point::ZERO }
    }

    pub fn lerp(self, other: Point, t: f64) -> Point {
        Point::new(self.x + (other.x - self.x) * t, self.y + (other.y - self.y) * t)
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, r: Point) -> Point {
        Point::new(self.x + r.x, self.y + r.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, r: Point) -> Point {
        Point::new(self.x - r.x, self.y - r.y)
    }
}

impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, r: f64) -> Point {
        Point::new(self.x * r, self.y * r)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

impl Size {
    pub const ZERO: Size = Size { width: 0.0, height: 0.0 };

    pub const fn new(width: f64, height: f64) -> Size {
        Size { width, height }
    }
}

/// A CGRect. `origin` and `size` are kept as given (a size may be negative); every query reads the standardized rect,
/// and two rects are equal when their standardized forms are, as in CoreGraphics.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl PartialEq for Rect {
    fn eq(&self, other: &Rect) -> bool {
        if self.is_null() || other.is_null() {
            return self.is_null() && other.is_null();
        }
        let (a, b) = (self.standardized(), other.standardized());
        a.origin == b.origin && a.size == b.size
    }
}

impl Rect {
    pub const ZERO: Rect = Rect { origin: Point::ZERO, size: Size::ZERO };
    /// What disjoint rects intersect in.
    pub const NULL: Rect = Rect { origin: Point { x: f64::INFINITY, y: f64::INFINITY }, size: Size::ZERO };

    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect { origin: Point::new(x, y), size: Size::new(width, height) }
    }

    pub const fn from_origin_size(origin: Point, size: Size) -> Rect {
        Rect { origin, size }
    }

    pub fn is_null(&self) -> bool {
        self.origin.x == f64::INFINITY || self.origin.y == f64::INFINITY
    }

    pub fn is_empty(&self) -> bool {
        self.is_null() || self.size.width == 0.0 || self.size.height == 0.0
    }

    pub fn standardized(&self) -> Rect {
        if self.is_null() {
            return Rect::NULL;
        }
        let (mut x, mut y, mut w, mut h) = (self.origin.x, self.origin.y, self.size.width, self.size.height);
        if w < 0.0 {
            x += w;
            w = -w;
        }
        if h < 0.0 {
            y += h;
            h = -h;
        }
        Rect::new(x, y, w, h)
    }

    pub fn min_x(&self) -> f64 {
        self.standardized().origin.x
    }
    pub fn min_y(&self) -> f64 {
        self.standardized().origin.y
    }
    pub fn max_x(&self) -> f64 {
        let s = self.standardized();
        s.origin.x + s.size.width
    }
    pub fn max_y(&self) -> f64 {
        let s = self.standardized();
        s.origin.y + s.size.height
    }
    pub fn mid_x(&self) -> f64 {
        let s = self.standardized();
        s.origin.x + s.size.width / 2.0
    }
    pub fn mid_y(&self) -> f64 {
        let s = self.standardized();
        s.origin.y + s.size.height / 2.0
    }
    pub fn width(&self) -> f64 {
        self.size.width.abs()
    }
    pub fn height(&self) -> f64 {
        self.size.height.abs()
    }
    pub fn center(&self) -> Point {
        Point::new(self.mid_x(), self.mid_y())
    }

    /// Half-open on the far edges; an empty rect contains nothing.
    pub fn contains(&self, p: Point) -> bool {
        !self.is_empty() && p.x >= self.min_x() && p.x < self.max_x() && p.y >= self.min_y() && p.y < self.max_y()
    }

    pub fn intersection(&self, other: &Rect) -> Rect {
        if self.is_null() || other.is_null() {
            return Rect::NULL;
        }
        let x0 = self.min_x().max(other.min_x());
        let x1 = self.max_x().min(other.max_x());
        let y0 = self.min_y().max(other.min_y());
        let y1 = self.max_y().min(other.max_y());
        if x1 < x0 || y1 < y0 {
            return Rect::NULL;
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_null() {
            return other.standardized();
        }
        if other.is_null() {
            return self.standardized();
        }
        let x0 = self.min_x().min(other.min_x());
        let y0 = self.min_y().min(other.min_y());
        let x1 = self.max_x().max(other.max_x());
        let y1 = self.max_y().max(other.max_y());
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn inset_by(&self, dx: f64, dy: f64) -> Rect {
        if self.is_null() {
            return Rect::NULL;
        }
        let s = self.standardized();
        let (w, h) = (s.size.width - 2.0 * dx, s.size.height - 2.0 * dy);
        if w < 0.0 || h < 0.0 {
            return Rect::NULL;
        }
        Rect::new(s.origin.x + dx, s.origin.y + dy, w, h)
    }

    pub fn offset_by(&self, dx: f64, dy: f64) -> Rect {
        if self.is_null() {
            return Rect::NULL;
        }
        let s = self.standardized();
        Rect::new(s.origin.x + dx, s.origin.y + dy, s.size.width, s.size.height)
    }

    pub fn inflated(&self, d: f64) -> Rect {
        self.inset_by(-d, -d)
    }

    /// Smallest integral rect containing self, clamped to `bounds`.
    pub fn integral_clamped(&self, bounds: &Rect) -> Rect {
        let r = self.standardized().intersection(bounds);
        if r.is_null() || r.width() <= 0.0 || r.height() <= 0.0 {
            return Rect::NULL;
        }
        let (x0, y0) = (r.min_x().floor(), r.min_y().floor());
        let (x1, y1) = (r.max_x().ceil(), r.max_y().ceil());
        Rect::new(x0, y0, x1 - x0, y1 - y0).intersection(bounds)
    }
}

pub fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let len_sq = ab.x * ab.x + ab.y * ab.y;
    if len_sq <= 1e-12 {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

pub fn distance_to_polyline(p: Point, pts: &[Point], closed: bool) -> f64 {
    let Some(&first) = pts.first() else { return f64::INFINITY };
    if pts.len() == 1 {
        return p.distance(first);
    }
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        best = best.min(distance_to_segment(p, w[0], w[1]));
    }
    if closed {
        best = best.min(distance_to_segment(p, pts[pts.len() - 1], first));
    }
    best
}

pub fn point_in_polygon(p: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    let Some(mut j) = poly.len().checked_sub(1) else { return false };
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}
