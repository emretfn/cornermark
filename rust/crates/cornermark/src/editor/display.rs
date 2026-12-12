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

pub struct Display {
    pub plan: RenderPlan,
    composite: Option<(u64, Option<Uuid>, Composite)>,
    base: Option<(u64, Option<Uuid>, Canvas)>,
    shown: Option<Canvas>,
    rgba: Vec<u8>,
    pub pixels: Pixels,
    last_dirty: Option<Rect>,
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
            composite_builds: 0,
        }
    }

    /// Canvas pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.plan.canvas_size.width as u32, self.plan.canvas_size.height as u32)
    }

    /// Brings the shown pixels up to `doc` at `revision` with `live` drawn in place of `hidden`.
    pub fn sync(&mut self, doc: &Document, assets: &Assets, revision: u64, live: Option<&Annotation>, hidden: Option<Uuid>) {
        let base_fresh = matches!(&self.base, Some((r, h, _)) if *r == revision && *h == hidden);
        if !base_fresh {
            self.rebuild_base(doc, assets, revision, hidden);
        }
        let Some((_, _, base)) = &self.base else { return };
        let (w, h) = (base.width(), base.height());
        let shown = self.shown.get_or_insert_with(|| base.clone());
        let mut dirty = if base_fresh { self.last_dirty.take() } else { None };
        if let Some(d) = dirty {
            shown.restore(base, &d);
        }
        if let Some(live) = live {
            // Plus 14 canvas pixels, as Swift's `invalidate(source:)` pads: a stroke's curve can
            // bulge past its points. Whole pixels: what is restored is exactly what is repainted.
            let area = self.plan.source_to_canvas.apply_rect(&dirty_region(live)).inflated(14.0);
            let area =
                shown.whole_pixels(&area).map_or(area, |[x, y, w, h]| Rect::new(f64::from(x), f64::from(y), f64::from(w), f64::from(h)));
            // Repaint the live annotation over everything restored, not just its new area: a
            // freehand stroke's earlier tail lies outside it.
            // The union is a box that can reach past both areas: restore all of it, so nothing is
            // drawn twice (the highlighter multiplies).
            let paint = dirty.map_or(area, |d| d.union(&area));
            shown.restore(base, &paint);
            shown.overlay(live, doc, assets, &self.plan, &paint);
            dirty = Some(paint);
            self.last_dirty = Some(area);
        }
        if !base_fresh {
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
