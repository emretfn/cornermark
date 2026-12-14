//! Arrow geometry shared by the painter and hit-testing so they cannot drift apart (Swift `ArrowShape.swift`).

use crate::document::ArrowStyle;
use crate::geometry::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadCurve {
    pub p0: Point,
    pub control: Point,
    pub p1: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArrowShape {
    pub style: ArrowStyle,
    pub from: Point,
    pub tip: Point,
    pub dir: Point,
    pub head_base: Point,
    pub head_length: f64,
    pub head_half_width: f64,
    pub width: f64,
    /// Curved shaft, already trimmed to end at the head.
    pub quad: Option<QuadCurve>,
}

impl ArrowShape {
    pub fn new(from: Point, to: Point, control: Option<Point>, style: ArrowStyle, raw_width: f64) -> ArrowShape {
        let w = raw_width.max(1.0);
        let length = from.distance(to);
        let head_length = (w * 4.2).max(14.0).min((length * 0.6).max(3.0));
        let head_half_width = head_length * if style == ArrowStyle::Tapered { 0.6 } else { 0.5 };

        let (dir, head_base, quad);
        if style == ArrowStyle::Curved && length > 1e-6 {
            let c = control.unwrap_or_else(|| from.lerp(to, 0.5) + (to - from).perpendicular().normalized() * (length * 0.25));
            let mut d = (to - c).normalized();
            if d == Point::ZERO {
                d = (to - from).normalized();
            }
            dir = d;
            head_base = to - d * head_length;
            quad = if length <= head_length {
                None
            } else {
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..24 {
                    let mid = (lo + hi) / 2.0;
                    if quad_point(from, c, to, mid).distance(to) > head_length * 0.9 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let t = lo;
                let c1 = from.lerp(c, t);
                let s = c1.lerp(c.lerp(to, t), t);
                Some(QuadCurve { p0: from, control: c1, p1: s })
            };
        } else {
            dir = (to - from).normalized();
            head_base = to - dir * head_length;
            quad = None;
        }
        ArrowShape { style, from, tip: to, dir, head_base, head_length, head_half_width, width: w, quad }
    }

    pub fn normal(&self) -> Point {
        self.dir.perpendicular()
    }

    pub fn head_triangle(&self) -> [Point; 3] {
        let n = self.normal();
        [self.tip, self.head_base + n * self.head_half_width, self.head_base - n * self.head_half_width]
    }

    /// Centerline of the shaft, tail to head base.
    pub fn shaft_polyline(&self) -> Vec<Point> {
        match self.quad {
            Some(q) => (0..=24).map(|i| quad_point(q.p0, q.control, q.p1, f64::from(i) / 24.0)).collect(),
            None => vec![self.from, self.head_base],
        }
    }

    /// Closed outline used by the tapered and outline styles.
    pub fn polygon(&self) -> [Point; 7] {
        let n = self.normal();
        let (hb, hw) = (self.head_base, self.head_half_width);
        if self.style == ArrowStyle::Tapered {
            let tail = (self.width * 0.12).max(0.5);
            let mid = (self.width * 0.65).max(2.0);
            [self.from + n * tail, hb + n * mid, hb + n * hw, self.tip, hb - n * hw, hb - n * mid, self.from - n * tail]
        } else {
            let sw = (self.width * 0.8).max(3.0);
            [self.from + n * sw, hb + n * sw, hb + n * hw, self.tip, hb - n * hw, hb - n * sw, self.from - n * sw]
        }
    }

    pub fn all_points(&self) -> Vec<Point> {
        let mut pts = vec![self.from, self.tip];
        pts.extend(self.head_triangle());
        if let Some(q) = self.quad {
            pts.push(q.control);
        }
        if self.style == ArrowStyle::Tapered || self.style == ArrowStyle::Outline {
            pts.extend(self.polygon());
        }
        pts
    }
}

pub fn quad_point(p0: Point, c: Point, p1: Point, t: f64) -> Point {
    p0.lerp(c, t).lerp(c.lerp(p1, t), t)
}
