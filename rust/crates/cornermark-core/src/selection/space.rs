use super::{DisplayGeometry, rect_math};
use crate::geometry::{Point, Rect};

/// Where a selection may live: the bounding union of its displays' frames, in global AppKit points (Swift
/// `SelectionSpace`). A selection confined to one display is a space with one display, so clamping never special-cases it.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionSpace {
    pub displays: Vec<DisplayGeometry>,
    pub bounds: Rect,
}

impl SelectionSpace {
    pub fn new(displays: Vec<DisplayGeometry>) -> SelectionSpace {
        let first = displays.first().map(|d| d.frame).unwrap_or(Rect::ZERO);
        let bounds = displays.iter().skip(1).fold(first, |acc, d| acc.union(&d.frame));
        SelectionSpace { displays, bounds }
    }

    pub fn confined(&self, display: &DisplayGeometry) -> SelectionSpace {
        SelectionSpace::new(vec![display.clone()])
    }

    /// The display holding `p`, else the nearest one (the first of equally near ones).
    pub fn display(&self, p: Point) -> Option<&DisplayGeometry> {
        if let Some(d) = self.displays.iter().find(|d| d.frame.contains(p)) {
            return Some(d);
        }
        let mut best: Option<&DisplayGeometry> = None;
        for d in &self.displays {
            if best.is_none_or(|b| distance(p, &d.frame) < distance(p, &b.frame)) {
                best = Some(d);
            }
        }
        best
    }

    /// The display the selection mostly lies on; `cursor` breaks an exact tie. This is the one place that decides which
    /// display carries single-instance chrome (size badge, toolbar) for a selection that spans several.
    pub fn dominant(&self, rect: &Rect, cursor: Option<Point>) -> Option<&DisplayGeometry> {
        let key = |d: &DisplayGeometry| {
            let o = d.frame.intersection(rect);
            (if o.is_empty() { 0.0 } else { o.width() * o.height() }, cursor.is_some_and(|c| d.frame.contains(c)))
        };
        // Swift's `max(by:)` keeps the first of equal maxima.
        let mut best: Option<&DisplayGeometry> = None;
        for d in &self.displays {
            if let Some(b) = best {
                let (ka, kb) = (key(b), key(d));
                let increasing = if ka.0 != kb.0 { ka.0 < kb.0 } else { !ka.1 && kb.1 };
                if increasing {
                    best = Some(d);
                }
            } else {
                best = Some(d);
            }
        }
        match best {
            Some(b) if key(b).0 > 0.0 => Some(b),
            _ => self.display(Point::new(rect.mid_x(), rect.mid_y())),
        }
    }

    pub fn scale(&self, p: Point) -> f64 {
        self.display(rect_math::clamp(p, &self.bounds)).map(|d| d.scale).unwrap_or(1.0)
    }

    /// Finest scale among the displays `rect` covers; a selection snaps to what its sharpest part can resolve.
    pub fn max_scale(&self, rect: &Rect) -> f64 {
        let covered = self.displays.iter().filter(|d| !d.frame.intersection(rect).is_empty()).map(|d| d.scale);
        covered
            .reduce(|a, b| if a < b { b } else { a })
            .or_else(|| self.display(Point::new(rect.mid_x(), rect.mid_y())).map(|d| d.scale))
            .unwrap_or(1.0)
    }

    /// Clamped into the space, then snapped to the pixel grid of the display it lands on.
    pub fn snap(&self, p: Point) -> Point {
        rect_math::snap_point(p, self.scale(p), &self.bounds)
    }
}

fn distance(p: Point, r: &Rect) -> f64 {
    let q = rect_math::clamp(p, r);
    (p.x - q.x).hypot(p.y - q.y)
}
