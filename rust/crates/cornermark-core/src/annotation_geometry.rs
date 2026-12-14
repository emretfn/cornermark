//! Bounds, hit testing, moving and stroke smoothing for annotations (Swift `AnnotationGeometry.swift`). All in source
//! image pixels, y down.

use crate::arrow_shape::ArrowShape;
use crate::document::{Annotation, AnnotationKind, ArrowStyle, Document, TextStylePreset, Uuid};
use crate::geometry::{Point, Rect, Size, distance_to_polyline, distance_to_segment, point_in_polygon};

/// How big a text annotation lays out. The renderer's text layout answers it (Swift `TextLayout(...).size`); Core only
/// needs the size, so it stays free of fonts.
pub trait TextMeasure {
    fn text_size(&self, string: &str, font_size: f64, style: TextStylePreset) -> Size;
}

/// One step of a path, as CoreGraphics builds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathElement {
    MoveTo(Point),
    LineTo(Point),
    CurveTo { control1: Point, control2: Point, to: Point },
}

/// Catmull-Rom through `raw`, expressed as cubic Béziers so the painter and nothing else has to care about the spline
/// (Swift `Smoothing.path(through:)`).
pub fn smoothed_path(raw: &[Point]) -> Vec<PathElement> {
    let pts = dedupe(raw);
    let Some(&first) = pts.first() else { return vec![] };
    let mut path = vec![PathElement::MoveTo(first)];
    match pts.len() {
        1 => path.push(PathElement::LineTo(first)),
        2 => path.push(PathElement::LineTo(pts[1])),
        n => {
            for i in 0..n - 1 {
                let (p0, p1, p2, p3) = (pts[i.saturating_sub(1)], pts[i], pts[i + 1], pts[(i + 2).min(n - 1)]);
                let c1 = p1 + (p2 - p0) * (1.0 / 6.0);
                let c2 = p2 - (p3 - p1) * (1.0 / 6.0);
                path.push(PathElement::CurveTo { control1: c1, control2: c2, to: p2 });
            }
        }
    }
    path
}

/// Drops points closer than half a pixel to the one kept before them.
pub fn dedupe(pts: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = vec![];
    for &p in pts {
        if out.last().is_none_or(|last| last.distance(p) >= 0.5) {
            out.push(p);
        }
    }
    if out.is_empty()
        && let Some(&f) = pts.first()
    {
        out.push(f);
    }
    out
}

impl Annotation {
    fn half_width(&self) -> f64 {
        self.stroke.width.max(1.0) / 2.0
    }

    /// Visual bounds in source pixels, stroke and arrow head included.
    pub fn bounds(&self, text: &dyn TextMeasure) -> Rect {
        match &self.kind {
            AnnotationKind::Arrow { from, to, control, style } => {
                let shape = ArrowShape::new(*from, *to, *control, *style, self.stroke.width);
                bounding_box(&shape.all_points()).inflated(self.half_width() + 1.0)
            }
            AnnotationKind::Line { from, to } => bounding_box(&[*from, *to]).inflated(self.half_width()),
            AnnotationKind::Rect { rect, .. } | AnnotationKind::Ellipse { rect, .. } => rect.standardized().inflated(self.half_width()),
            AnnotationKind::Blur { rect, .. }
            | AnnotationKind::Pixelate { rect, .. }
            | AnnotationKind::Spotlight { rect }
            | AnnotationKind::Image { rect, .. } => rect.standardized(),
            AnnotationKind::Text { origin, string, font_size, style } => {
                Rect::from_origin_size(*origin, text.text_size(string, *font_size, *style))
            }
            AnnotationKind::Counter { center, radius, .. } => {
                let r = radius.max(1.0);
                Rect::new(center.x - r, center.y - r, r * 2.0, r * 2.0)
            }
            AnnotationKind::Pencil { points } | AnnotationKind::Highlighter { points } => bounding_box(points).inflated(self.half_width()),
        }
    }

    pub fn hit_test(&self, point: Point, tolerance: f64, text: &dyn TextMeasure) -> bool {
        let reach = tolerance + self.half_width();
        match &self.kind {
            AnnotationKind::Arrow { from, to, control, style } => {
                let shape = ArrowShape::new(*from, *to, *control, *style, self.stroke.width);
                let head = shape.head_triangle();
                if point_in_polygon(point, &head) || distance_to_polyline(point, &head, true) <= tolerance {
                    return true;
                }
                if *style == ArrowStyle::Tapered || *style == ArrowStyle::Outline {
                    let poly = shape.polygon();
                    if *style == ArrowStyle::Tapered && point_in_polygon(point, &poly) {
                        return true;
                    }
                    return distance_to_polyline(point, &poly, true) <= reach;
                }
                distance_to_polyline(point, &shape.shaft_polyline(), false) <= reach
            }
            AnnotationKind::Line { from, to } => distance_to_segment(point, *from, *to) <= reach,
            AnnotationKind::Rect { rect, filled, .. } => {
                let r = rect.standardized();
                if *filled {
                    return r.inflated(tolerance).contains(point);
                }
                let outline = [
                    Point::new(r.min_x(), r.min_y()),
                    Point::new(r.max_x(), r.min_y()),
                    Point::new(r.max_x(), r.max_y()),
                    Point::new(r.min_x(), r.max_y()),
                ];
                distance_to_polyline(point, &outline, true) <= reach
            }
            AnnotationKind::Ellipse { rect, filled } => {
                let r = rect.standardized();
                if *filled && normalized_ellipse_radius(point, &r, tolerance) <= 1.0 {
                    return true;
                }
                let ring: Vec<Point> = (0..96)
                    .map(|i| {
                        let a = f64::from(i) / 96.0 * 2.0 * std::f64::consts::PI;
                        Point::new(r.mid_x() + a.cos() * r.width() / 2.0, r.mid_y() + a.sin() * r.height() / 2.0)
                    })
                    .collect();
                distance_to_polyline(point, &ring, true) <= reach
            }
            AnnotationKind::Blur { rect, .. }
            | AnnotationKind::Pixelate { rect, .. }
            | AnnotationKind::Spotlight { rect }
            | AnnotationKind::Image { rect, .. } => rect.standardized().inflated(tolerance).contains(point),
            AnnotationKind::Text { .. } => self.bounds(text).inflated(tolerance).contains(point),
            AnnotationKind::Counter { center, radius, .. } => point.distance(*center) <= radius.max(1.0) + tolerance,
            AnnotationKind::Pencil { points } | AnnotationKind::Highlighter { points } => {
                distance_to_polyline(point, points, false) <= reach
            }
        }
    }

    /// The same annotation moved by (`dx`, `dy`), control point and all.
    pub fn translated(&self, dx: f64, dy: f64) -> Annotation {
        let d = Point::new(dx, dy);
        let kind = match &self.kind {
            AnnotationKind::Arrow { from, to, control, style } => {
                AnnotationKind::Arrow { from: *from + d, to: *to + d, control: control.map(|c| c + d), style: *style }
            }
            AnnotationKind::Line { from, to } => AnnotationKind::Line { from: *from + d, to: *to + d },
            AnnotationKind::Rect { rect, filled, corner_radius } => {
                AnnotationKind::Rect { rect: rect.offset_by(dx, dy), filled: *filled, corner_radius: *corner_radius }
            }
            AnnotationKind::Ellipse { rect, filled } => AnnotationKind::Ellipse { rect: rect.offset_by(dx, dy), filled: *filled },
            AnnotationKind::Text { origin, string, font_size, style } => {
                AnnotationKind::Text { origin: *origin + d, string: string.clone(), font_size: *font_size, style: *style }
            }
            AnnotationKind::Counter { center, number, radius } => {
                AnnotationKind::Counter { center: *center + d, number: *number, radius: *radius }
            }
            AnnotationKind::Pencil { points } => AnnotationKind::Pencil { points: points.iter().map(|p| *p + d).collect() },
            AnnotationKind::Highlighter { points } => AnnotationKind::Highlighter { points: points.iter().map(|p| *p + d).collect() },
            AnnotationKind::Blur { rect, mode } => AnnotationKind::Blur { rect: rect.offset_by(dx, dy), mode: *mode },
            AnnotationKind::Pixelate { rect, block_size, seed } => {
                AnnotationKind::Pixelate { rect: rect.offset_by(dx, dy), block_size: *block_size, seed: *seed }
            }
            AnnotationKind::Spotlight { rect } => AnnotationKind::Spotlight { rect: rect.offset_by(dx, dy) },
            AnnotationKind::Image { rect, asset } => AnnotationKind::Image { rect: rect.offset_by(dx, dy), asset: asset.clone() },
        };
        Annotation { id: self.id, kind, stroke: self.stroke }
    }
}

impl Document {
    /// Topmost annotation under `point`, or None. Annotations later in the list paint on top.
    pub fn annotation_id_at(&self, point: Point, tolerance: f64, text: &dyn TextMeasure) -> Option<Uuid> {
        self.annotations.iter().rev().find(|a| a.hit_test(point, tolerance, text)).map(|a| a.id)
    }
}

fn bounding_box(pts: &[Point]) -> Rect {
    let Some(first) = pts.first() else { return Rect::ZERO };
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (first.x, first.x, first.y, first.y);
    for p in pts {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

fn normalized_ellipse_radius(p: Point, r: &Rect, grow: f64) -> f64 {
    let (rx, ry) = (r.width() / 2.0 + grow, r.height() / 2.0 + grow);
    if !(rx > 0.0 && ry > 0.0) {
        return f64::INFINITY;
    }
    let (dx, dy) = ((p.x - r.mid_x()) / rx, (p.y - r.mid_y()) / ry);
    dx * dx + dy * dy
}
