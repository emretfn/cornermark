use crate::geometry::{Point, Rect};

/// The edges a recording's selection pulls towards: every display edge and every window edge (Swift `EdgeSnap`). A
/// window edge pulls only alongside the window, so a selection far above it never jumps to its line.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeSnap {
    pub frames: Vec<Rect>,
}

impl EdgeSnap {
    pub const REACH: f64 = 8.0;

    /// `p` with each coordinate moved onto the nearest edge within reach.
    pub fn snapped(&self, p: Point) -> Point {
        let (mut x, mut y) = (p.x, p.y);
        let (mut best_x, mut best_y) = (Self::REACH, Self::REACH);
        for f in &self.frames {
            if p.y >= f.min_y() - Self::REACH && p.y <= f.max_y() + Self::REACH {
                for line in [f.min_x(), f.max_x()] {
                    if (line - p.x).abs() <= best_x {
                        best_x = (line - p.x).abs();
                        x = line;
                    }
                }
            }
            if p.x >= f.min_x() - Self::REACH && p.x <= f.max_x() + Self::REACH {
                for line in [f.min_y(), f.max_y()] {
                    if (line - p.y).abs() <= best_y {
                        best_y = (line - p.y).abs();
                        y = line;
                    }
                }
            }
        }
        Point::new(x, y)
    }

    /// The smallest shift that lands one of a moved rect's edges on an edge within reach, per axis.
    pub fn offset(&self, r: &Rect) -> (f64, f64) {
        let (mut dx, mut dy) = (0.0, 0.0);
        let (mut best_x, mut best_y) = (Self::REACH + 1.0, Self::REACH + 1.0);
        for f in &self.frames {
            if r.max_y() >= f.min_y() - Self::REACH && r.min_y() <= f.max_y() + Self::REACH {
                for line in [f.min_x(), f.max_x()] {
                    for edge in [r.min_x(), r.max_x()] {
                        if (line - edge).abs() <= Self::REACH && (line - edge).abs() <= best_x {
                            best_x = (line - edge).abs();
                            dx = line - edge;
                        }
                    }
                }
            }
            if r.max_x() >= f.min_x() - Self::REACH && r.min_x() <= f.max_x() + Self::REACH {
                for line in [f.min_y(), f.max_y()] {
                    for edge in [r.min_y(), r.max_y()] {
                        if (line - edge).abs() <= Self::REACH && (line - edge).abs() < best_y {
                            best_y = (line - edge).abs();
                            dy = line - edge;
                        }
                    }
                }
            }
        }
        (dx, dy)
    }
}
