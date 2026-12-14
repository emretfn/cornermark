//! Cornermark's document renderer (spec #64 "Render"; Swift `Renderer`, `AnnotationPainter`,
//! `PixelEffects`, `TextLayout`, `BackgroundPainter`, `AutoBalance`): a capture with its
//! annotations, crop, turns, flips, background and output scale, as pixels.
//!
//! Three steps, each a seam the editor uses on its own:
//! 1. [`plan`]: where everything lands (canvas size, source↔canvas transforms). Pure.
//! 2. [`source_composite`]: the base picture with every annotation painted in source pixels,
//!    redactions reading what was painted before them. The editor caches it per document
//!    revision and leaves out the annotation being dragged.
//! 3. [`Canvas::paint`]: background, the composite placed by the plan (rounded corners,
//!    shadow). [`render`] is the three together: what Save and Copy write.
//!
//! The editor then draws a live annotation over a cached canvas with [`Canvas::overlay`] and
//! hands the changed rectangle to Rune, whose GPU renderer scales the canvas on screen.
//!
//! Rasterization is tiny-skia on the CPU: deterministic, the same on macOS and on Windows CI
//! (no GPU there), and checked against Swift's output (`tests/golden.rs`, tolerances stated
//! there). No OS and no Rune dependency; `#![forbid(unsafe_code)]`.
#![forbid(unsafe_code)]

mod auto_balance;
pub mod camera;
mod effects;
mod image;
pub mod input;
mod paint;
mod plan;
pub mod pointer;
mod text;
pub mod video;

use std::sync::Arc;

use cornermark_core::document::{Annotation, AnnotationKind, Document, Uuid};
use cornermark_core::geometry::Rect;
use tiny_skia::{FillRule, FilterQuality, Mask, Pixmap, Transform};

pub use image::{Assets, Image};
pub use paint::BUILTIN_BACKGROUNDS;
pub use plan::{Affine, RenderPlan, plan};
pub use text::{FontText, TextLayout};

use paint::Target;

/// Pixels per inch such that the image keeps the capture's physical size (Swift
/// `Exporter.dpi(for:)`).
pub fn dpi(doc: &Document) -> f64 {
    let scale = doc.output_scale.max(Document::OUTPUT_SCALE_RANGE.0).min(Document::OUTPUT_SCALE_RANGE.1);
    72.0 * doc.point_scale * scale
}

/// The base picture with annotations, in source pixels: what [`Canvas::paint`] places.
#[derive(Clone)]
pub struct Composite(Arc<Pixmap>);

impl std::fmt::Debug for Composite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Composite({}×{})", self.0.width(), self.0.height())
    }
}

impl Composite {
    pub fn to_image(&self) -> Image {
        Image::from_pixmap(&self.0)
    }
}

/// The base picture and every annotation except `excluding`, in order, in source pixels (Swift
/// `Renderer.sourceComposite`). `None` for an empty or absurdly large document.
pub fn source_composite(doc: &Document, assets: &Assets, excluding: Option<Uuid>) -> Option<Composite> {
    let (w, h) = (doc.pixel_size.width.round(), doc.pixel_size.height.round());
    if w < 1.0 || h < 1.0 || w * h > 400_000_000.0 {
        return None;
    }
    let mut pix = Pixmap::new(w as u32, h as u32)?;
    let bounds = Rect::new(0.0, 0.0, w, h);
    if let Some(base) = assets.pixmap(&doc.base) {
        let mut t = Target { pix: &mut pix, transform: Transform::identity(), clip: None };
        t.image(&base, &bounds, FilterQuality::Nearest);
    }
    for a in doc.annotations.iter().filter(|a| Some(a.id) != excluding) {
        let mut t = Target { pix: &mut pix, transform: Transform::identity(), clip: None };
        paint::annotation(&mut t, a, assets, &bounds);
    }
    Some(Composite(Arc::new(pix)))
}

/// The finished picture (Swift `Renderer.render`): what Save and Copy write.
pub fn render(doc: &Document, assets: &Assets) -> Image {
    let plan = plan(doc, Some(assets));
    match Canvas::new(&plan) {
        Some(mut canvas) => {
            canvas.paint(doc, assets, &plan, None);
            canvas.to_image()
        }
        None => Image::filled(1, 1, [0, 0, 0, 0]),
    }
}

/// A rendered canvas, premultiplied, that the editor keeps and redraws parts of.
#[derive(Clone)]
pub struct Canvas {
    pix: Pixmap,
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Canvas({}×{})", self.pix.width(), self.pix.height())
    }
}

impl Canvas {
    /// Transparent, `plan`'s canvas size.
    pub fn new(plan: &RenderPlan) -> Option<Canvas> {
        let (w, h) = (plan.canvas_size.width, plan.canvas_size.height);
        if w * h > 400_000_000.0 {
            return None;
        }
        Pixmap::new(w as u32, h as u32).map(|pix| Canvas { pix })
    }

    pub fn width(&self) -> u32 {
        self.pix.width()
    }

    pub fn height(&self) -> u32 {
        self.pix.height()
    }

    /// Paints the whole document (Swift `Renderer.paint`). Pass a `composite` from
    /// [`source_composite`] to reuse it while only the geometry, crop or background changes.
    pub fn paint(&mut self, doc: &Document, assets: &Assets, plan: &RenderPlan, composite: Option<&Composite>) {
        self.pix.fill(tiny_skia::Color::TRANSPARENT);
        let canvas = Rect::new(0.0, 0.0, plan.canvas_size.width, plan.canvas_size.height);
        if let Some(style) = &doc.background {
            let mut t = Target { pix: &mut self.pix, transform: Transform::identity(), clip: None };
            paint::background(&mut t, &style.fill, &canvas, assets);
        }
        let owned;
        let composite = match composite {
            Some(c) => c,
            None => match source_composite(doc, assets, None) {
                Some(c) => {
                    owned = c;
                    &owned
                }
                None => return,
            },
        };
        let rect = plan.content_rect;
        let radius = plan.corner_radius.min(rect.width().min(rect.height()) / 2.0);
        let t = plan.source_to_canvas;
        let unity = t.a.abs() + t.d.abs() + t.b.abs() + t.c.abs();
        let exact = (unity - 2.0).abs() < 1e-9
            && t.tx.round() == t.tx
            && t.ty.round() == t.ty
            && ((t.a * t.d - t.b * t.c).abs() - 1.0).abs() < 1e-9;
        let quality = if exact { FilterQuality::Nearest } else { FilterQuality::Bicubic };
        let clip = (radius > 0.0 || !exact)
            .then(|| {
                let mut mask = Mask::new(self.pix.width(), self.pix.height())?;
                mask.fill_path(&paint::rounded_rect_path(&rect, radius)?, FillRule::Winding, true, Transform::identity());
                Some(mask)
            })
            .flatten();
        // CoreGraphics' "high" interpolation filters before it shrinks; a bicubic tap alone would
        // alias. Average whole blocks first, then let the bicubic pass take the rest.
        let factor = (1.0 / plan.scale()).floor();
        let image = if !exact && factor >= 2.0 { Arc::new(downsample(&composite.0, factor as usize)) } else { composite.0.clone() };
        let source = Rect::from_origin_size(cornermark_core::geometry::Point::ZERO, doc.pixel_size);
        let mut target = Target { pix: &mut self.pix, transform: t.skia(), clip: clip.as_ref() };
        let draw = |t: &mut Target<'_>| {
            t.image(&image, &source, quality);
        };
        if doc.background.as_ref().is_some_and(|b| b.shadow) {
            let k = plan.canvas_scale.width.min(plan.canvas_scale.height);
            paint::shadowed(&mut target, 0.0, 14.0 * k, 28.0 * k, 0.38, draw);
        } else {
            draw(&mut target);
        }
    }

    /// Draws `live` (an annotation being drawn or dragged) over the canvas, inside `dirty`
    /// (canvas pixels) and the content, as Swift's canvas previews it over the cached composite.
    /// Redactions and the highlighter need what is under them: rebuild the composite for those.
    pub fn overlay(&mut self, live: &Annotation, doc: &Document, assets: &Assets, plan: &RenderPlan, dirty: &Rect) {
        let clip_rect = plan.content_rect.intersection(dirty);
        if clip_rect.is_null() || clip_rect.is_empty() {
            return;
        }
        let Some(mut mask) = Mask::new(self.pix.width(), self.pix.height()) else { return };
        if let Some(p) = paint::rect_path(&clip_rect) {
            mask.fill_path(&p, FillRule::Winding, false, Transform::identity());
        }
        let bounds = doc.source_bounds();
        let mut t = Target { pix: &mut self.pix, transform: plan.source_to_canvas.skia(), clip: Some(&mask) };
        if !matches!(live.kind, AnnotationKind::Blur { .. } | AnnotationKind::Pixelate { .. }) {
            paint::annotation(&mut t, live, assets, &bounds);
        }
    }

    /// Draws the stand-in for a redaction too big to redo on every pointer move (Swift
    /// `PreviewStrategy.frosted`): `rect` (canvas pixels) washed white at 28% and outlined with a
    /// dashed white line `line` wide, dashes `dash` long with gaps `gap`, inside the content.
    pub fn frost(&mut self, rect: &Rect, plan: &RenderPlan, line: f64, dash: f64, gap: f64) {
        let Some(mut mask) = Mask::new(self.pix.width(), self.pix.height()) else { return };
        if let Some(p) = paint::rect_path(&plan.content_rect) {
            mask.fill_path(&p, FillRule::Winding, false, Transform::identity());
        }
        let Some(path) = paint::rect_path(&rect.standardized()) else { return };
        let mut fill = tiny_skia::Paint::default();
        fill.set_color(tiny_skia::Color::from_rgba(1.0, 1.0, 1.0, 0.28).unwrap_or(tiny_skia::Color::WHITE));
        self.pix.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), Some(&mask));
        let mut edge = tiny_skia::Paint { anti_alias: true, ..tiny_skia::Paint::default() };
        edge.set_color(tiny_skia::Color::from_rgba(1.0, 1.0, 1.0, 0.9).unwrap_or(tiny_skia::Color::WHITE));
        let stroke = tiny_skia::Stroke {
            width: line as f32,
            dash: tiny_skia::StrokeDash::new(vec![dash as f32, gap as f32], 0.0),
            ..tiny_skia::Stroke::default()
        };
        self.pix.stroke_path(&path, &edge, &stroke, Transform::identity(), Some(&mask));
    }

    /// Copies `rect` (canvas pixels, clamped) from `other`, which must be the same size.
    pub fn restore(&mut self, other: &Canvas, rect: &Rect) {
        let Some((x0, y0, x1, y1)) = self.pixel_rect(rect) else { return };
        if (other.width(), other.height()) != (self.width(), self.height()) {
            return;
        }
        let stride = self.pix.width() as usize * 4;
        for y in y0..y1 {
            let (a, b) = (y * stride + x0 * 4, y * stride + x1 * 4);
            self.pix.data_mut()[a..b].copy_from_slice(&other.pix.data()[a..b]);
        }
    }

    /// `rect` grown to whole pixels and clamped to the canvas: `[x, y, w, h]`.
    pub fn whole_pixels(&self, rect: &Rect) -> Option<[u32; 4]> {
        self.pixel_rect(rect).map(|(x0, y0, x1, y1)| [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
    }

    fn pixel_rect(&self, rect: &Rect) -> Option<(usize, usize, usize, usize)> {
        let bounds = Rect::new(0.0, 0.0, f64::from(self.width()), f64::from(self.height()));
        let r = rect.integral_clamped(&bounds);
        if r.is_null() || r.is_empty() {
            return None;
        }
        Some((r.min_x() as usize, r.min_y() as usize, r.max_x() as usize, r.max_y() as usize))
    }

    /// Straight-alpha RGBA of the whole canvas.
    pub fn to_image(&self) -> Image {
        Image::from_pixmap(&self.pix)
    }

    /// Writes straight-alpha RGBA of `rect` into `out` (a whole-canvas RGBA buffer).
    pub fn write_rgba(&self, rect: &Rect, out: &mut [u8]) {
        let Some((x0, y0, x1, y1)) = self.pixel_rect(rect) else { return };
        let stride = self.pix.width() as usize * 4;
        if out.len() != stride * self.pix.height() as usize {
            return;
        }
        for y in y0..y1 {
            let (a, b) = (y * stride + x0 * 4, y * stride + x1 * 4);
            out[a..b].copy_from_slice(&self.pix.data()[a..b]);
            image::demultiply_in_place(&mut out[a..b]);
        }
    }
}

/// Averages `factor`×`factor` blocks (partial blocks at the edges average what they have).
fn downsample(pix: &Pixmap, factor: usize) -> Pixmap {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let (ow, oh) = (w.div_ceil(factor), h.div_ceil(factor));
    let mut out = Pixmap::new(ow as u32, oh as u32).expect("non-empty");
    let src = pix.data();
    let dst = out.data_mut();
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in oy * factor..((oy + 1) * factor).min(h) {
                for x in ox * factor..((ox + 1) * factor).min(w) {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        sum[c] += u32::from(src[i + c]);
                    }
                    n += 1;
                }
            }
            let o = (oy * ow + ox) * 4;
            for c in 0..4 {
                dst[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
        }
    }
    out
}
