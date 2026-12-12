//! Where everything lands (Swift `RenderPlan`, `Renderer.plan`). One plan drives both the
//! editor's display and the export, so a click mapped through `canvas_to_source` hits the exact
//! source pixel the renderer painted there.

use cornermark_core::document::{BackgroundAlignment, Document};
use cornermark_core::geometry::{Point, Rect, Size};

use crate::auto_balance;
use crate::image::Assets;

/// A CoreGraphics affine transform: `x' = a·x + c·y + tx`, `y' = b·x + d·y + ty`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    pub const fn new(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Affine {
        Affine { a, b, c, d, tx, ty }
    }

    pub const fn translation(x: f64, y: f64) -> Affine {
        Affine::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scale(x: f64, y: f64) -> Affine {
        Affine::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }

    /// `self`, then `next` (CoreGraphics `concatenating`).
    pub fn then(&self, next: &Affine) -> Affine {
        let (s, t) = (self, next);
        Affine {
            a: s.a * t.a + s.b * t.c,
            b: s.a * t.b + s.b * t.d,
            c: s.c * t.a + s.d * t.c,
            d: s.c * t.b + s.d * t.d,
            tx: s.tx * t.a + s.ty * t.c + t.tx,
            ty: s.tx * t.b + s.ty * t.d + t.ty,
        }
    }

    /// The inverse; the identity for a singular transform (as CoreGraphics returns it unchanged).
    pub fn inverted(&self) -> Affine {
        let det = self.a * self.d - self.b * self.c;
        if det == 0.0 || !det.is_finite() {
            return *self;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Affine { a, b, c, d, tx: -(self.tx * a + self.ty * c), ty: -(self.tx * b + self.ty * d) }
    }

    pub fn apply(&self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.tx, self.b * p.x + self.d * p.y + self.ty)
    }

    /// The bounding box of the transformed rect (CoreGraphics `CGRect.applying`).
    pub fn apply_rect(&self, r: &Rect) -> Rect {
        let r = r.standardized();
        let pts = [
            self.apply(Point::new(r.min_x(), r.min_y())),
            self.apply(Point::new(r.max_x(), r.min_y())),
            self.apply(Point::new(r.min_x(), r.max_y())),
            self.apply(Point::new(r.max_x(), r.max_y())),
        ];
        let (x0, x1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.x), hi.max(p.x)));
        let (y0, y1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub(crate) fn skia(&self) -> tiny_skia::Transform {
        tiny_skia::Transform::from_row(self.a as f32, self.b as f32, self.c as f32, self.d as f32, self.tx as f32, self.ty as f32)
    }
}

/// Where everything lands.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderPlan {
    /// Effective crop in source pixels: integral, inside the image, with auto-balance applied.
    pub crop_rect: Rect,
    /// The cropped, flipped and turned content before background and output scale.
    pub content_size: Size,
    pub canvas_size: Size,
    /// Source pixel (y down) to canvas pixel (y down).
    pub source_to_canvas: Affine,
    pub canvas_to_source: Affine,
    /// Where the content, background excluded, sits on the canvas.
    pub content_rect: Rect,
    /// The background's corner radius in canvas pixels.
    pub corner_radius: f64,
    /// Canvas pixels per layout pixel along x and y.
    pub canvas_scale: Size,
}

impl RenderPlan {
    /// Canvas pixels per source pixel along the content axes.
    pub fn scale(&self) -> f64 {
        self.source_to_canvas.a.hypot(self.source_to_canvas.b)
    }
}

/// Swift's `rounded()` (half away from zero) — Rust's `round` is the same.
fn rounded(x: f64) -> f64 {
    x.round()
}

/// Lays `doc` out. `assets` is needed only for auto-balance, which reads pixels; without the
/// base picture auto-balance is skipped.
pub fn plan(doc: &Document, assets: Option<&Assets>) -> RenderPlan {
    let source = doc.source_bounds();
    let mut crop = doc.crop.map_or(source, |c| c.integral_clamped(&source));
    if crop.is_null() || crop.width() < 1.0 || crop.height() < 1.0 {
        crop = source;
    }
    if let (Some(style), Some(assets)) = (&doc.background, assets)
        && style.auto_balance
        && let Some(base) = assets.pixmap(&doc.base)
    {
        let key = format!("{}|{},{},{},{}", doc.base, crop.min_x(), crop.min_y(), crop.width(), crop.height());
        crop = assets.cached_margin(key, || auto_balance::balanced_crop(&base, crop));
    }

    let (w, h) = (crop.width(), crop.height());
    let turns = doc.geometry.quarter_turns.rem_euclid(4);
    let mut t = Affine::translation(-crop.min_x(), -crop.min_y());
    if doc.geometry.flip_h {
        t = t.then(&Affine::new(-1.0, 0.0, 0.0, 1.0, w, 0.0));
    }
    if doc.geometry.flip_v {
        t = t.then(&Affine::new(1.0, 0.0, 0.0, -1.0, 0.0, h));
    }
    t = match turns {
        1 => t.then(&Affine::new(0.0, 1.0, -1.0, 0.0, h, 0.0)),
        2 => t.then(&Affine::new(-1.0, 0.0, 0.0, -1.0, w, h)),
        3 => t.then(&Affine::new(0.0, -1.0, 1.0, 0.0, 0.0, w)),
        _ => t,
    };
    let content = if turns % 2 == 1 { Size::new(h, w) } else { Size::new(w, h) };

    let mut layout = content;
    let mut origin = Point::ZERO;
    let mut radius = 0.0;
    if let Some(style) = &doc.background {
        let pad = style.padding.max(0.0);
        let (mut lw, mut lh) = (content.width + pad * 2.0, content.height + pad * 2.0);
        if let Some(ratio) = style.aspect_ratio
            && ratio.is_finite()
            && ratio > 0.0
        {
            if lw / lh < ratio {
                lw = lh * ratio;
            } else {
                lh = lw / ratio;
            }
        }
        lw = lw.ceil();
        lh = lh.ceil();
        layout = Size::new(lw, lh);
        let (cx, cy) = (rounded((lw - content.width) / 2.0), rounded((lh - content.height) / 2.0));
        origin = match style.alignment {
            BackgroundAlignment::Center => Point::new(cx, cy),
            BackgroundAlignment::Top => Point::new(cx, rounded(pad)),
            BackgroundAlignment::Bottom => Point::new(cx, lh - rounded(pad) - content.height),
            BackgroundAlignment::Left => Point::new(rounded(pad), cy),
            BackgroundAlignment::Right => Point::new(lw - rounded(pad) - content.width, cy),
        };
        radius = style.corner_radius.max(0.0);
    }

    let raw = if doc.output_scale.is_finite() { doc.output_scale } else { 1.0 };
    let scale = raw.max(Document::OUTPUT_SCALE_RANGE.0).min(Document::OUTPUT_SCALE_RANGE.1);
    let canvas = Size::new(rounded(layout.width * scale).max(1.0), rounded(layout.height * scale).max(1.0));
    // Rounding the canvas can leave a sub-pixel gap; stretch by the exact ratio so content fills it.
    let (sx, sy) = (canvas.width / layout.width, canvas.height / layout.height);
    let full = t.then(&Affine::translation(origin.x, origin.y)).then(&Affine::scale(sx, sy));
    let content_rect = Affine::scale(sx, sy).apply_rect(&Rect::from_origin_size(origin, content));
    RenderPlan {
        crop_rect: crop,
        content_size: content,
        canvas_size: canvas,
        source_to_canvas: full,
        canvas_to_source: full.inverted(),
        content_rect,
        corner_radius: radius * sx.min(sy),
        canvas_scale: Size::new(sx, sy),
    }
}
