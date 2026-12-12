//! The crop tool's state (Swift `CropAspect`, `CropDraft`, `Gesture.CropDrag` and
//! `CanvasView+Crop`'s press and drag). The draft is kept in source pixels, so it stays on the
//! content; a drag works in the canvas pixels of the whole, uncropped picture, through Core's
//! `crop_geometry` (Swift `CropGeometry`).

use cornermark_core::crop_geometry;
use cornermark_core::geometry::{Point, Rect};
use cornermark_l10n::tr;
use cornermark_render::RenderPlan;

/// How far a press may be from a handle and still take it, in screen points.
pub const HANDLE_REACH: f64 = 10.0;
/// How near an edge comes to the canvas edges and centre lines before it snaps, in screen points.
pub const SNAP: f64 = 8.0;

/// The crop's shape (Swift `CropAspect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CropAspect {
    #[default]
    Free,
    Original,
    Square,
    FourThree,
    ThreeTwo,
    SixteenNine,
    NineSixteen,
}

impl CropAspect {
    pub const ALL: [CropAspect; 7] = [
        CropAspect::Free,
        CropAspect::Original,
        CropAspect::Square,
        CropAspect::FourThree,
        CropAspect::ThreeTwo,
        CropAspect::SixteenNine,
        CropAspect::NineSixteen,
    ];

    pub fn title(self) -> String {
        match self {
            CropAspect::Free => tr("Free"),
            CropAspect::Original => tr("Original"),
            CropAspect::Square => "1:1".into(),
            CropAspect::FourThree => "4:3".into(),
            CropAspect::ThreeTwo => "3:2".into(),
            CropAspect::SixteenNine => "16:9".into(),
            CropAspect::NineSixteen => "9:16".into(),
        }
    }

    /// Width / height, or `None` when free. `Original` takes the shown canvas's ratio.
    pub fn ratio(self, original: (f64, f64)) -> Option<f64> {
        match self {
            CropAspect::Free => None,
            CropAspect::Original => (original.1 > 0.0).then(|| original.0 / original.1),
            CropAspect::Square => Some(1.0),
            CropAspect::FourThree => Some(4.0 / 3.0),
            CropAspect::ThreeTwo => Some(1.5),
            CropAspect::SixteenNine => Some(16.0 / 9.0),
            CropAspect::NineSixteen => Some(9.0 / 16.0),
        }
    }
}

/// The crop being edited, in source pixels (Swift `CropDraft`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropDraft {
    pub rect: Rect,
    pub aspect: CropAspect,
}

/// What a press on the crop canvas took hold of (Swift `Gesture.CropDrag`), in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CropDrag {
    Fresh { anchor: Point },
    Move { grab: Point, original: Rect },
    Resize { x: i32, y: i32, original: Rect },
}

fn canvas_bounds(plan: &RenderPlan) -> Rect {
    Rect::new(0.0, 0.0, plan.canvas_size.width, plan.canvas_size.height)
}

/// The draft in canvas pixels.
pub fn display_rect(draft: &CropDraft, plan: &RenderPlan) -> Rect {
    plan.source_to_canvas.apply_rect(&draft.rect).standardized()
}

/// The eight handles of `r`: corners and edge midpoints, as (x, y, point).
pub fn handle_points(r: &Rect) -> Vec<(i32, i32, Point)> {
    let mut out = vec![];
    for y in -1..=1 {
        for x in -1..=1 {
            if x != 0 || y != 0 {
                out.push((x, y, Point::new(r.mid_x() + f64::from(x) * r.width() / 2.0, r.mid_y() + f64::from(y) * r.height() / 2.0)));
            }
        }
    }
    out
}

/// A press at canvas point `c` (Swift `pressCrop`); `magnification` is screen points per canvas
/// pixel, at least 1 as in Swift.
pub fn press(draft: &CropDraft, plan: &RenderPlan, c: Point, magnification: f64) -> CropDrag {
    let rect = display_rect(draft, plan);
    let reach = HANDLE_REACH / magnification.max(0.01);
    let bounds = canvas_bounds(plan);
    if let Some(&(x, y, _)) = handle_points(&rect).iter().find(|h| h.2.distance(c) <= reach) {
        CropDrag::Resize { x, y, original: rect }
    } else if rect.contains(c) {
        CropDrag::Move { grab: c, original: rect }
    } else {
        CropDrag::Fresh { anchor: Point::new(c.x.max(0.0).min(bounds.max_x()), c.y.max(0.0).min(bounds.max_y())) }
    }
}

/// The draft after dragging to canvas point `c` (Swift `dragCrop`). Shift keeps a free crop
/// square.
pub fn drag(draft: &CropDraft, drag: &CropDrag, plan: &RenderPlan, c: Point, magnification: f64, shift: bool) -> CropDraft {
    let bounds = canvas_bounds(plan);
    let snap = SNAP / magnification.max(0.01);
    let mut ratio = draft.aspect.ratio((bounds.width(), bounds.height()));
    if shift && ratio.is_none() {
        ratio = Some(1.0);
    }
    let display = match *drag {
        CropDrag::Resize { x, y, original } => crop_geometry::resized(&original, x, y, c, ratio, &bounds, snap),
        CropDrag::Move { grab, original } => crop_geometry::moved(&original, c - grab, &bounds, snap),
        CropDrag::Fresh { anchor } => {
            let zero = Rect::from_origin_size(anchor, cornermark_core::geometry::Size::new(0.0, 0.0));
            let (x, y) = (if c.x >= anchor.x { 1 } else { -1 }, if c.y >= anchor.y { 1 } else { -1 });
            crop_geometry::resized(&zero, x, y, c, ratio, &bounds, snap)
        }
    };
    CropDraft { rect: plan.canvas_to_source.apply_rect(&display).standardized(), aspect: draft.aspect }
}

/// The draft re-shaped to `aspect`, shrunk around its centre (Swift `setCropAspect`).
pub fn with_aspect(draft: &CropDraft, aspect: CropAspect, plan: &RenderPlan) -> CropDraft {
    let mut next = CropDraft { rect: draft.rect, aspect };
    let bounds = canvas_bounds(plan);
    if let Some(ratio) = aspect.ratio((bounds.width(), bounds.height())) {
        let display = display_rect(draft, plan);
        next.rect = plan.canvas_to_source.apply_rect(&crop_geometry::conformed(&display, ratio)).standardized();
    }
    next
}
