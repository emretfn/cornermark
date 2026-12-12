//! How the camera shows over a recording (Swift `CameraBubble.swift`): a bubble in a cell of the grid,
//! or the whole picture while a full-screen span runs. Recording (R4), the editor's preview and the
//! export (V4) all place it with [`layout`], so it lands in the same place wherever it is drawn.

use crate::document::raw_enum;
use crate::geometry::{Rect, Size};
use crate::grid_position::GridPosition;

raw_enum!(
    /// Swift `CameraBubble.Shape`.
    CameraShape { Circle = "circle", Square = "square", Rectangle = "rectangle" }
);

raw_enum!(
    /// Swift `CameraBubble.Size`.
    CameraSize { Small = "small", Medium = "medium", Large = "large" }
);

impl CameraSize {
    /// The bubble's height as a share of the picture's short side.
    pub fn fraction(self) -> f64 {
        match self {
            CameraSize::Small => 0.22,
            CameraSize::Medium => 0.3,
            CameraSize::Large => 0.42,
        }
    }
}

/// A stretch of the video, in seconds, in which the camera fills the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraSpan {
    pub from: f64,
    pub to: f64,
}

/// Swift `CameraBubble`. `full_screen` is sorted by `from` ([`CameraBubble::with_spans`]).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraBubble {
    pub is_visible: bool,
    pub shape: CameraShape,
    pub size: CameraSize,
    pub position: GridPosition,
    /// Shows the camera the way a mirror would, which is how people expect to see themselves.
    pub is_mirrored: bool,
    pub full_screen: Vec<CameraSpan>,
}

impl Default for CameraBubble {
    /// Swift `CameraBubble()`.
    fn default() -> CameraBubble {
        CameraBubble {
            is_visible: true,
            shape: CameraShape::Circle,
            size: CameraSize::Medium,
            position: GridPosition::BottomLeft,
            is_mirrored: true,
            full_screen: Vec::new(),
        }
    }
}

impl CameraBubble {
    /// The bubble with `spans`, as Swift's decoder keeps them: backwards spans dropped, sorted by `from`.
    pub fn with_spans(mut self, spans: Vec<CameraSpan>) -> CameraBubble {
        let mut spans: Vec<CameraSpan> = spans.into_iter().filter(|s| s.to >= s.from).collect();
        spans.sort_by(|a, b| a.from.total_cmp(&b.from));
        self.full_screen = spans;
        self
    }
}

/// Where the camera's picture goes in one frame, in points of the recorded area with the origin at
/// its top-left corner (Swift `CameraFrame`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFrame {
    pub rect: Rect,
    pub corner_radius: f64,
    pub is_mirrored: bool,
    /// 0 in the bubble, 1 when the camera fills the picture.
    pub fill: f64,
}

/// The rect an `image` of this size covers so it fills `rect` without stretching, centred,
/// cropping what spills over (Swift `CameraBubblePainter.aspectFill`).
pub fn aspect_fill(image: Size, rect: &Rect) -> Rect {
    if image.width <= 0.0 || image.height <= 0.0 {
        return *rect;
    }
    let k = (rect.width() / image.width).max(rect.height() / image.height);
    let (w, h) = (image.width * k, image.height * k);
    Rect::new(rect.mid_x() - w / 2.0, rect.mid_y() - h / 2.0, w, h)
}

/// Swift `CameraLayout`.
pub mod layout {
    use super::*;

    /// Seconds the camera takes to grow to the full picture and to shrink back.
    pub const TRANSITION: f64 = 0.3;
    /// A rectangle bubble is this much wider than tall.
    pub const RECTANGLE_ASPECT: f64 = 4.0 / 3.0;

    pub fn margin(area: Size) -> f64 {
        (area.width.min(area.height) * 0.04).round()
    }

    /// The bubble at rest in its cell of the grid.
    pub fn bubble_rect(bubble: &CameraBubble, area: Size) -> Rect {
        let short = area.width.min(area.height);
        let h = (short * bubble.size.fraction()).round();
        let w = if bubble.shape == CameraShape::Rectangle { (h * RECTANGLE_ASPECT).round() } else { h };
        bubble.position.place(Size::new(w, h), area, margin(area))
    }

    pub fn corner_radius(shape: CameraShape, rect: &Rect) -> f64 {
        let short = rect.width().min(rect.height());
        if shape == CameraShape::Circle { short / 2.0 } else { (short * 0.16).round() }
    }

    /// How far the camera has grown toward the full picture at `t`: it grows from each span's start
    /// and shrinks from its end, over [`TRANSITION`] seconds, so a span shorter than that never
    /// reaches the full picture.
    pub fn full_screen_amount(spans: &[CameraSpan], t: f64) -> f64 {
        fn ease(x: f64) -> f64 {
            let f = x.clamp(0.0, 1.0);
            f * f * f * (f * (f * 6.0 - 15.0) + 10.0)
        }
        let mut amount: f64 = 0.0;
        for span in spans.iter().filter(|s| t >= s.from) {
            amount = amount.max(ease((t - span.from) / TRANSITION).min(1.0 - ease((t - span.to) / TRANSITION)));
        }
        amount
    }

    /// `None` when the camera is hidden.
    pub fn frame(bubble: &CameraBubble, area: Size, t: f64) -> Option<CameraFrame> {
        if !bubble.is_visible || area.width <= 0.0 || area.height <= 0.0 {
            return None;
        }
        let rest = bubble_rect(bubble, area);
        let k = full_screen_amount(&bubble.full_screen, t);
        let mix = |a: f64, b: f64| a + (b - a) * k;
        let rect =
            Rect::new(mix(rest.min_x(), 0.0), mix(rest.min_y(), 0.0), mix(rest.width(), area.width), mix(rest.height(), area.height));
        Some(CameraFrame { rect, corner_radius: mix(corner_radius(bubble.shape, &rest), 0.0), is_mirrored: bubble.is_mirrored, fill: k })
    }
}
