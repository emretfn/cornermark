//! Draws the camera into a picture (Swift `CameraBubblePainter`): the recorder (R4), the editor's
//! preview and the export (V4) share it, so a bubble looks the same wherever it is drawn. The
//! values are fixed rather than design tokens, because a video must not change with the appearance.
//!
//! Every colour the painter adds is grey (the black shadow and fill, the white edge), so it draws
//! into RGBA and BGRA pixels alike, as long as the camera picture has the frame's channel order.

use cornermark_core::camera::{CameraFrame, aspect_fill};
use cornermark_core::geometry::{Rect, Size};
use tiny_skia::{Color, FillRule, FilterQuality, IntSize, LineCap, Mask, Pixmap, PixmapPaint, Transform};

use crate::paint::{Target, rounded_rect_path, shadowed};
use crate::pointer::Mapping;

/// The edge's white, at full strength (Swift `CameraBubblePainter.edge`).
pub const EDGE_ALPHA: f64 = 0.28;
/// The shadow's black, at full strength (Swift `CameraBubblePainter.shadow`).
pub const SHADOW_ALPHA: f64 = 0.35;

/// A camera picture: premultiplied 4-byte pixels (RGBA or BGRA), top row first.
#[derive(Clone)]
pub struct CameraPicture {
    pixmap: Pixmap,
}

impl std::fmt::Debug for CameraPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CameraPicture({}×{})", self.pixmap.width(), self.pixmap.height())
    }
}

impl CameraPicture {
    /// Copies `width` × `height` pixels whose rows start `stride` bytes apart.
    pub fn new(width: u32, height: u32, stride: usize, bytes: &[u8]) -> CameraPicture {
        let (w, h) = (width.max(1), height.max(1));
        let row = w as usize * 4;
        let mut data = vec![0u8; row * h as usize];
        if width > 0 && height > 0 {
            for (y, out) in data.chunks_exact_mut(row).enumerate() {
                let start = y * stride;
                if let Some(src) = bytes.get(start..start + row) {
                    out.copy_from_slice(src);
                }
            }
        }
        CameraPicture { pixmap: Pixmap::from_vec(data, IntSize::from_wh(w, h).expect("non-empty")).expect("sized buffer") }
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }
}

/// Pixels to draw into: premultiplied 4-byte pixels, rows `stride` bytes apart, top row first.
pub struct Frame<'a> {
    pub data: &'a mut [u8],
    pub width: u32,
    pub height: u32,
    pub stride: usize,
}

/// Draws `camera` in `placed` (points of a recorded area of `area` points, y down) into `frame`,
/// whose pixels cover the whole area (Swift `CameraCompositor.picture` + `CameraBubblePainter.draw`).
/// Only the pixels around the bubble are touched.
pub fn paint_camera(frame: &mut Frame<'_>, camera: &CameraPicture, placed: &CameraFrame, area: Size) {
    if area.width <= 0.0 || area.height <= 0.0 {
        return;
    }
    paint(frame, camera, placed, Mapping::filling(frame.width, frame.height, area.width, area.height), true);
}

/// [`paint_camera`] into pixels that show the recorded area through `map` (an export frame's
/// placement, or a layer over part of one).
pub fn paint_camera_mapped(frame: &mut Frame<'_>, camera: &CameraPicture, placed: &CameraFrame, map: Mapping) {
    paint(frame, camera, placed, map, true);
}

fn paint(frame: &mut Frame<'_>, camera: &CameraPicture, placed: &CameraFrame, map: Mapping, shadow: bool) {
    let rect = placed.rect;
    if rect.width() < 1.0 || rect.height() < 1.0 || frame.width == 0 || frame.height == 0 {
        return;
    }
    let bubbleness = 1.0 - placed.fill;
    // CoreGraphics' shadow counts in device pixels and ignores the context's scale and flip: a
    // positive height moves it up.
    let (shadow_dy, shadow_blur) = (-rect.height() * 0.02, rect.height() * 0.08);
    let shadow = shadow && bubbleness > 0.0;
    let reach = if shadow { shadow_blur * 1.5 + shadow_dy.abs() + 2.0 } else { 2.0 };
    let device = map.rect(&rect).inflated(reach);
    let bounds = Rect::new(0.0, 0.0, f64::from(frame.width), f64::from(frame.height));
    let region = device.integral_clamped(&bounds);
    if region.is_null() || region.is_empty() {
        return;
    }
    let (rx, ry, rw, rh) = (region.min_x() as usize, region.min_y() as usize, region.width() as usize, region.height() as usize);
    let Some(mut pix) = Pixmap::new(rw as u32, rh as u32) else { return };
    copy_rows(frame, &mut pix, rx, ry, true);

    let transform = map.shifted(rx as f64, ry as f64).transform();
    let radius = placed.corner_radius.min(rect.width().min(rect.height()) / 2.0);
    let Some(path) = rounded_rect_path(&rect, radius) else { return };
    {
        let mut t = Target { pix: &mut pix, transform, clip: None };
        if shadow {
            shadowed(&mut t, 0.0, shadow_dy, shadow_blur, SHADOW_ALPHA * bubbleness, |layer| {
                layer.fill(&path, Color::BLACK, FillRule::Winding);
            });
        }
    }
    if let Some(mut mask) = Mask::new(rw as u32, rh as u32) {
        mask.fill_path(&path, FillRule::Winding, true, transform);
        let target = aspect_fill(Size::new(f64::from(camera.width()), f64::from(camera.height())), &rect);
        let (kx, ky) = (target.width() / f64::from(camera.width()), target.height() / f64::from(camera.height()));
        // A mirrored picture turns across its own middle.
        let place = if placed.is_mirrored {
            Transform::from_row(-kx as f32, 0.0, 0.0, ky as f32, target.max_x() as f32, target.min_y() as f32)
        } else {
            Transform::from_row(kx as f32, 0.0, 0.0, ky as f32, target.min_x() as f32, target.min_y() as f32)
        };
        let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
        pix.draw_pixmap(0, 0, camera.pixmap.as_ref(), &paint, transform.pre_concat(place), Some(&mask));
    }
    if bubbleness > 0.0 {
        let inset = rect.inset_by(0.5, 0.5);
        if let Some(edge) = rounded_rect_path(&inset, (radius - 0.5).max(0.0)) {
            let mut t = Target { pix: &mut pix, transform, clip: None };
            let white = Color::from_rgba(1.0, 1.0, 1.0, (EDGE_ALPHA * bubbleness) as f32).unwrap_or(Color::WHITE);
            t.stroke(&edge, white, 1.0, LineCap::Butt, tiny_skia::BlendMode::SourceOver);
        }
    }
    copy_rows(frame, &mut pix, rx, ry, false);
}

/// Copies the region at (`x`, `y`) from the frame into `pix` (`into_pix`) or back.
fn copy_rows(frame: &mut Frame<'_>, pix: &mut Pixmap, x: usize, y: usize, into_pix: bool) {
    let row = pix.width() as usize * 4;
    let rows = pix.height() as usize;
    let data = pix.data_mut();
    for r in 0..rows {
        let start = (y + r) * frame.stride + x * 4;
        let Some(dst) = frame.data.get_mut(start..start + row) else { return };
        let ours = &mut data[r * row..(r + 1) * row];
        if into_pix { ours.copy_from_slice(dst) } else { dst.copy_from_slice(ours) }
    }
}

/// The camera as the bubble on screen shows it (Swift `CameraBubbleView`): `camera` filling a
/// `width` × `height` picture in the bubble's shape (`corner_radius` in its pixels), mirrored when
/// asked, with the bubble's edge, transparent outside the shape. Straight alpha. The window's
/// shadow is the system's, so none is painted.
pub fn bubble_picture(camera: &CameraPicture, width: u32, height: u32, corner_radius: f64, is_mirrored: bool) -> crate::Image {
    let (w, h) = (width.max(1), height.max(1));
    let mut data = vec![0u8; w as usize * h as usize * 4];
    let size = Size::new(f64::from(w), f64::from(h));
    let placed = CameraFrame { rect: Rect::new(0.0, 0.0, size.width, size.height), corner_radius, is_mirrored, fill: 0.0 };
    let map = Mapping::filling(w, h, size.width, size.height);
    paint(&mut Frame { data: &mut data, width: w, height: h, stride: w as usize * 4 }, camera, &placed, map, false);
    crate::image::demultiply_in_place(&mut data);
    crate::Image::new(w, h, data)
}
