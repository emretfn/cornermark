//! Selection handles (Swift `Handles.swift`): where a selected annotation's handles sit and what
//! dragging one does. Source pixels throughout. (`restyled`/`style_of` live in `tools`.)

use cornermark_core::document::{Annotation, AnnotationKind, ArrowStyle};
use cornermark_core::geometry::{Point, Rect};

/// What a handle moves (Swift `Handle.Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleKind {
    /// -1, 0 or 1 per axis; (±1, ±1) is a corner.
    Edge { x: i8, y: i8 },
    /// 0 = the arrow's or line's start, 1 = its end.
    Endpoint(u8),
    /// A curved arrow's bend.
    Control,
    /// A counter's size.
    Radius,
}

/// A draggable control point on a selected annotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub kind: HandleKind,
    pub position: Point,
}

fn default_control(from: Point, to: Point) -> Point {
    from.lerp(to, 0.5) + (to - from).perpendicular().normalized() * (from.distance(to) * 0.25)
}

/// The rectangle resize handles act on, for kinds that are a plain rect (Swift `resizableRect`).
pub fn resizable_rect(a: &Annotation) -> Option<Rect> {
    match &a.kind {
        AnnotationKind::Rect { rect, .. }
        | AnnotationKind::Ellipse { rect, .. }
        | AnnotationKind::Blur { rect, .. }
        | AnnotationKind::Pixelate { rect, .. }
        | AnnotationKind::Spotlight { rect }
        | AnnotationKind::Image { rect, .. } => Some(rect.standardized()),
        _ => None,
    }
}

/// The handles a selected annotation shows, in Swift's order.
pub fn handles(a: &Annotation) -> Vec<Handle> {
    if let Some(r) = resizable_rect(a) {
        let mut out = Vec::with_capacity(8);
        for y in -1i8..=1 {
            for x in -1i8..=1 {
                if x == 0 && y == 0 {
                    continue;
                }
                let position = Point::new(r.mid_x() + f64::from(x) * r.width() / 2.0, r.mid_y() + f64::from(y) * r.height() / 2.0);
                out.push(Handle { kind: HandleKind::Edge { x, y }, position });
            }
        }
        return out;
    }
    match &a.kind {
        AnnotationKind::Line { from, to } => {
            vec![Handle { kind: HandleKind::Endpoint(0), position: *from }, Handle { kind: HandleKind::Endpoint(1), position: *to }]
        }
        AnnotationKind::Arrow { from, to, control, style } => {
            let mut out =
                vec![Handle { kind: HandleKind::Endpoint(0), position: *from }, Handle { kind: HandleKind::Endpoint(1), position: *to }];
            if *style == ArrowStyle::Curved {
                out.push(Handle { kind: HandleKind::Control, position: control.unwrap_or_else(|| default_control(*from, *to)) });
            }
            out
        }
        AnnotationKind::Counter { center, radius, .. } => {
            vec![Handle { kind: HandleKind::Radius, position: Point::new(center.x + radius, center.y) }]
        }
        _ => vec![],
    }
}

fn constrained(anchor: Point, p: Point, on: bool) -> Point {
    if !on {
        return p;
    }
    let d = p - anchor;
    let len = d.length();
    if len <= 0.0 {
        return p;
    }
    let step = std::f64::consts::PI / 4.0;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    Point::new(anchor.x + angle.cos() * len, anchor.y + angle.sin() * len)
}

/// `r` after dragging the handle at (`x`, `y`) to `p`; a corner keeps the aspect when asked.
/// Dragging past the opposite edge flips the rect (Swift `Annotation.resize`).
pub fn resize(r: Rect, x: i8, y: i8, p: Point, keep_aspect: bool) -> Rect {
    if keep_aspect && r.width() > 0.0 && r.height() > 0.0 {
        let anchor = Point::new(if x < 0 { r.max_x() } else { r.min_x() }, if y < 0 { r.max_y() } else { r.min_y() });
        let (dx, dy) = (p.x - anchor.x, p.y - anchor.y);
        let k = (dx.abs() / r.width()).max(dy.abs() / r.height());
        let sx = if dx < 0.0 { -1.0 } else { 1.0 };
        let sy = if dy < 0.0 { -1.0 } else { 1.0 };
        let end = Point::new(anchor.x + sx * r.width() * k, anchor.y + sy * r.height() * k);
        return Rect::new(anchor.x.min(end.x), anchor.y.min(end.y), (end.x - anchor.x).abs(), (end.y - anchor.y).abs());
    }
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
    Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
}

fn replacing_rect(kind: &AnnotationKind, r: Rect) -> AnnotationKind {
    let mut k = kind.clone();
    match &mut k {
        AnnotationKind::Rect { rect, .. }
        | AnnotationKind::Ellipse { rect, .. }
        | AnnotationKind::Blur { rect, .. }
        | AnnotationKind::Pixelate { rect, .. }
        | AnnotationKind::Spotlight { rect }
        | AnnotationKind::Image { rect, .. } => *rect = r,
        _ => {}
    }
    k
}

/// The annotation after dragging `handle` to `p` (Swift `dragging(_:to:constrain:)`). `constrain`
/// is Shift: 45° steps for line ends, the aspect kept for a rect's corner. Images always keep their
/// aspect when dragged by a corner.
pub fn dragging(a: &Annotation, handle: HandleKind, p: Point, constrain: bool) -> Annotation {
    let mut copy = a.clone();
    match (&a.kind, handle) {
        (AnnotationKind::Line { from, to }, HandleKind::Endpoint(i)) => {
            let moved = constrained(if i == 0 { *to } else { *from }, p, constrain);
            copy.kind =
                if i == 0 { AnnotationKind::Line { from: moved, to: *to } } else { AnnotationKind::Line { from: *from, to: moved } };
        }
        (AnnotationKind::Arrow { from, to, control, style }, HandleKind::Endpoint(i)) => {
            let moved = constrained(if i == 0 { *to } else { *from }, p, constrain);
            let (f, t) = if i == 0 { (moved, *to) } else { (*from, moved) };
            copy.kind = AnnotationKind::Arrow { from: f, to: t, control: *control, style: *style };
        }
        (AnnotationKind::Arrow { from, to, style, .. }, HandleKind::Control) => {
            copy.kind = AnnotationKind::Arrow { from: *from, to: *to, control: Some(p), style: *style };
        }
        (AnnotationKind::Counter { center, number, .. }, HandleKind::Radius) => {
            copy.kind = AnnotationKind::Counter { center: *center, number: *number, radius: center.distance(p).max(6.0) };
        }
        (_, HandleKind::Edge { x, y }) => {
            if let Some(r) = resizable_rect(a) {
                let image = matches!(a.kind, AnnotationKind::Image { .. });
                let resized = resize(r, x, y, p, (constrain || image) && x != 0 && y != 0);
                copy.kind = replacing_rect(&a.kind, resized);
            }
        }
        _ => {}
    }
    copy
}
