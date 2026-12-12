//! What the editor's canvas shows (Swift `CanvasView.draw`'s caching): the rendered canvas in a
//! Rune [`Pixels`] buffer, which Rune's GPU renderer scales to the window. Through the same
//! renderer as the export, so on-screen pixels are the exported pixels.
//!
//! Three caches, each rebuilt only when it is stale:
//! - the source composite, per (document revision, annotation left out);
//! - the base canvas: the document without the annotation in flight;
//! - the shown canvas: the base with the live annotation drawn over its dirty rectangle.
//!
//! A pointer move restores last move's rectangle from the base, draws the live annotation into
//! the new one, and uploads only their union (`Pixels::update_rects`), so a drag costs the
//! arrow's area, not the picture's.

use cornermark_core::document::{Annotation, AnnotationKind, Document, Uuid};
use cornermark_core::geometry::Rect;
use cornermark_render::{Assets, Canvas, Composite, FontText, RenderPlan, plan, source_composite};
use rune::Pixels;

/// How an annotation in flight is previewed (Swift `PreviewStrategy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewStrategy {
    /// Drawn over the cached canvas (the highlighter multiplies, as it renders).
    Overlay,
    /// Dims everything outside its rectangle: drawn over the whole content.
    Spotlight,
    /// Reads the pixels under it: the whole document is drawn again.
    Rebuild,
    /// A frosted outline stands in for a redaction too big to redo on every move; it renders
    /// for real on release.
    Frosted,
}

impl PreviewStrategy {
    /// Redactions larger than this (source pixels squared) preview frosted.
    pub const LIVE_REDACTION_AREA: f64 = 160_000.0;
    /// Above this many source pixels even a small redaction previews frosted.
    pub const LIVE_IMAGE_AREA: f64 = 3_000_000.0;

    pub fn of(kind: &AnnotationKind, image_area: f64) -> PreviewStrategy {
        match kind {
            AnnotationKind::Blur { rect, .. } | AnnotationKind::Pixelate { rect, .. } => {
                if rect.width() * rect.height() > Self::LIVE_REDACTION_AREA || image_area > Self::LIVE_IMAGE_AREA {
                    PreviewStrategy::Frosted
                } else {
                    PreviewStrategy::Rebuild
                }
            }
            AnnotationKind::Spotlight { .. } => PreviewStrategy::Spotlight,
            _ => PreviewStrategy::Overlay,
        }
    }
}

pub struct Display {
    pub plan: RenderPlan,
    composite: Option<(u64, Option<Uuid>, Composite)>,
    base: Option<(u64, Option<Uuid>, Canvas)>,
    shown: Option<Canvas>,
    rgba: Vec<u8>,
    pub pixels: Pixels,
    last_dirty: Option<Rect>,
    /// The shown canvas was drawn whole for a live annotation, not from the base.
    shown_rebuilt: bool,
    /// How many times the composite was rebuilt (tests check a drag does not rebuild it).
    pub composite_builds: u64,
}

impl std::fmt::Debug for Display {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Display").field("canvas", &self.plan.canvas_size).finish_non_exhaustive()
    }
}

impl Display {
    pub fn new(doc: &Document, assets: &Assets) -> Display {
        Display {
            plan: plan(doc, Some(assets)),
            composite: None,
            base: None,
            shown: None,
            rgba: vec![],
            pixels: Pixels::new(),
            last_dirty: None,
            shown_rebuilt: false,
            composite_builds: 0,
        }
    }

    /// Canvas pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.plan.canvas_size.width as u32, self.plan.canvas_size.height as u32)
    }

    /// Brings the shown pixels up to `doc` at `revision` with `live` drawn in place of `hidden`
    /// (Swift `paintDocument`). `zoom` is screen points per canvas pixel, for the frosted
    /// outline's line.
    pub fn sync(&mut self, doc: &Document, assets: &Assets, revision: u64, live: Option<&Annotation>, hidden: Option<Uuid>, zoom: f64) {
        let base_fresh = matches!(&self.base, Some((r, h, _)) if *r == revision && *h == hidden);
        if !base_fresh {
            self.rebuild_base(doc, assets, revision, hidden);
        }
        let Some((_, _, base)) = &self.base else { return };
        let (w, h) = (base.width(), base.height());

        let index = hidden.and_then(|id| doc.annotations.iter().position(|a| a.id == id));
        let topmost = index.is_none_or(|i| i + 1 == doc.annotations.len());
        let strategy = live.map(|l| PreviewStrategy::of(&l.kind, doc.pixel_size.width * doc.pixel_size.height));
        if let Some(live) = live
            && (!topmost || strategy == Some(PreviewStrategy::Rebuild))
        {
            // What the live annotation reads lies under it, or it must stay under later ones:
            // draw the whole document with it in its place.
            let mut shown_doc = doc.clone();
            shown_doc.annotations.retain(|a| Some(a.id) != hidden);
            let at = index.unwrap_or(shown_doc.annotations.len()).min(shown_doc.annotations.len());
            shown_doc.annotations.insert(at, live.clone());
            let Some(mut canvas) = Canvas::new(&self.plan) else { return };
            canvas.paint(&shown_doc, assets, &self.plan, None);
            self.rgba = canvas.to_image().rgba().to_vec();
            self.pixels.set(w, h, self.rgba.clone());
            self.shown = Some(canvas);
            self.shown_rebuilt = true;
            self.last_dirty = None;
            return;
        }

        let rebuilt = std::mem::take(&mut self.shown_rebuilt);
        let whole = !base_fresh || rebuilt;
        if rebuilt {
            self.shown = Some(base.clone());
            self.last_dirty = None;
        }
        let shown = self.shown.get_or_insert_with(|| base.clone());
        let mut dirty = if whole { None } else { self.last_dirty.take() };
        if let Some(d) = dirty {
            shown.restore(base, &d);
        }
        if let (Some(live), Some(strategy)) = (live, strategy) {
            let z = zoom.max(0.0001);
            let area = match strategy {
                PreviewStrategy::Spotlight => self.plan.content_rect,
                PreviewStrategy::Frosted => self.plan.source_to_canvas.apply_rect(&live.bounds(&FontText).inflated(8.0)).inflated(2.0 / z),
                // Swift's `dirtyRegion` (a freehand stroke only grows at its tail) plus the 14 pt
                // its `invalidate(source:)` pads: a stroke's curve can bulge past its points.
                _ => self.plan.source_to_canvas.apply_rect(&dirty_region(live)).inflated(14.0),
            };
            // Whole pixels: what is restored is exactly what is repainted.
            let area =
                shown.whole_pixels(&area).map_or(area, |[x, y, w, h]| Rect::new(f64::from(x), f64::from(y), f64::from(w), f64::from(h)));
            // The live annotation is repainted over the union of last move's area and this one's;
            // that box can reach past both, so all of it is restored first and nothing is drawn
            // twice (the highlighter multiplies).
            let paint = dirty.map_or(area, |d| d.union(&area));
            shown.restore(base, &paint);
            if strategy == PreviewStrategy::Frosted {
                let rect = self.plan.source_to_canvas.apply_rect(&live.bounds(&FontText));
                shown.frost(&rect, &self.plan, 2.0 / z, 6.0 / z, 4.0 / z);
            } else {
                shown.overlay(live, doc, assets, &self.plan, &paint);
            }
            dirty = Some(paint);
            self.last_dirty = Some(area);
        }
        if whole {
            // Everything changed: upload the whole canvas.
            self.rgba = shown.to_image().rgba().to_vec();
            self.pixels.set(w, h, self.rgba.clone());
        } else if let Some(d) = dirty {
            shown.write_rgba(&d, &mut self.rgba);
            if let Some(r) = shown.whole_pixels(&d) {
                self.pixels.update_rects(w, h, &self.rgba, &[r]);
            }
        }
    }

    fn rebuild_base(&mut self, doc: &Document, assets: &Assets, revision: u64, hidden: Option<Uuid>) {
        self.plan = plan(doc, Some(assets));
        let composite_fresh = matches!(&self.composite, Some((r, h, _)) if *r == revision && *h == hidden);
        if !composite_fresh {
            self.composite = source_composite(doc, assets, hidden).map(|c| (revision, hidden, c));
            self.composite_builds += 1;
        }
        let Some(mut canvas) = Canvas::new(&self.plan) else {
            self.base = None;
            return;
        };
        let mut shown_doc = doc.clone();
        shown_doc.annotations.retain(|a| Some(a.id) != hidden);
        canvas.paint(&shown_doc, assets, &self.plan, self.composite.as_ref().map(|c| &c.2));
        self.shown = Some(canvas.clone());
        self.base = Some((revision, hidden, canvas));
        self.last_dirty = None;
        self.shown_rebuilt = false;
    }

    /// The picture as shown, straight alpha (tests).
    pub fn shown_rgba(&self) -> &[u8] {
        &self.rgba
    }
}

/// The source area a live annotation's move repaints (Swift `CanvasView.dirtyRegion`): a freehand
/// stroke only grows at its tail, so only its last points' area; anything else its whole bounds.
pub fn dirty_region(live: &Annotation) -> Rect {
    match &live.kind {
        AnnotationKind::Pencil { points } | AnnotationKind::Highlighter { points } if !points.is_empty() => {
            let tail = &points[points.len().saturating_sub(5)..];
            let mut r = Rect::new(tail[0].x, tail[0].y, 0.0, 0.0);
            for p in tail {
                r = r.union(&Rect::new(p.x, p.y, 0.0, 0.0));
            }
            r.inflated(live.stroke.width / 2.0 + 6.0)
        }
        _ => live.bounds(&FontText).inflated(8.0),
    }
}
