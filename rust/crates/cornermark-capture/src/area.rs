//! Turns a selection in global points into one picture cut from the frozen displays it touches
//! (Swift `AreaCompositor` and `ImageCrop`).

use cornermark_core::geometry::Rect;

use crate::{Bitmap, DisplaySnapshot};

/// An area capture and its pixels per point.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaComposite {
    pub image: Bitmap,
    pub point_scale: f64,
}

/// The pixel rect (top-left origin) a global-points rect covers in a display's picture, clipped to
/// the picture: `[x, y, width, height]`. `None` when nothing is left.
pub fn pixel_rect(rect: &Rect, display: &DisplaySnapshot) -> Option<[u32; 4]> {
    let f = &display.geometry.frame;
    let image = &display.image;
    let sx = f64::from(image.width()) / f.width();
    let sy = f64::from(image.height()) / f.height();
    // Swift `.rounded()`: half away from zero, as `f64::round`.
    let x0 = ((rect.min_x() - f.min_x()) * sx).round();
    let x1 = ((rect.max_x() - f.min_x()) * sx).round();
    let y0 = ((f.max_y() - rect.max_y()) * sy).round();
    let y1 = ((f.max_y() - rect.min_y()) * sy).round();
    let (cx0, cy0) = (x0.max(0.0), y0.max(0.0));
    let (cx1, cy1) = (x1.min(f64::from(image.width())), y1.min(f64::from(image.height())));
    if cx1 - cx0 < 1.0 || cy1 - cy0 < 1.0 {
        return None;
    }
    Some([cx0 as u32, cy0 as u32, (cx1 - cx0) as u32, (cy1 - cy0) as u32])
}

/// The part of `display` under `rect`, as its own picture (Swift `ImageCrop.crop`).
pub fn crop(display: &DisplaySnapshot, rect: &Rect) -> Option<Bitmap> {
    let [x, y, w, h] = pixel_rect(rect, display)?;
    Some(display.image.crop(x, y, w, h))
}

/// `None` when the rect lies on no display. A rect inside one display is an exact crop at that
/// display's scale; one across displays is drawn at the largest scale it touches, each piece
/// resampled to it, with the space between displays left transparent.
pub fn composite(rect: &Rect, displays: &[DisplaySnapshot]) -> Option<AreaComposite> {
    let parts: Vec<&DisplaySnapshot> = displays.iter().filter(|d| !d.geometry.frame.intersection(rect).is_empty()).collect();
    let first = parts.first()?;
    if parts.len() == 1 && first.geometry.frame.intersection(rect) == *rect {
        return crop(first, rect).map(|image| AreaComposite { image, point_scale: first.geometry.scale });
    }

    let scale = parts.iter().map(|d| d.geometry.scale).fold(f64::MIN, f64::max);
    let width = (rect.width() * scale).round();
    let height = (rect.height() * scale).round();
    if width < 1.0 || height < 1.0 {
        return None;
    }
    let (w, h) = (width as u32, height as u32);
    let mut canvas = vec![0u8; w as usize * h as usize * 4];
    for part in parts {
        let overlap = part.geometry.frame.intersection(rect);
        let Some([sx, sy, sw, sh]) = pixel_rect(&overlap, part) else { continue };
        // Neighbours round their shared edge the same way, so no seam opens between them. Swift
        // draws in a y-up canvas; rows here run top down, so y flips around the canvas height.
        let x0 = ((overlap.min_x() - rect.min_x()) * scale).round();
        let x1 = ((overlap.max_x() - rect.min_x()) * scale).round();
        let y0 = ((overlap.min_y() - rect.min_y()) * scale).round();
        let y1 = ((overlap.max_y() - rect.min_y()) * scale).round();
        let dest = [x0, height - y1, x1 - x0, y1 - y0];
        draw(&mut canvas, w, h, &part.image, [sx, sy, sw, sh], dest);
    }
    Some(AreaComposite { image: Bitmap::new(w, h, canvas), point_scale: scale })
}

/// Draws the `src` pixels of `image` into `dest` (`[x, y, w, h]`, top-left origin) of the canvas,
/// clipped to the canvas. Same size: copied. Otherwise bilinear, sampling pixel centres.
fn draw(canvas: &mut [u8], cw: u32, ch: u32, image: &Bitmap, src: [u32; 4], dest: [f64; 4]) {
    let [sx, sy, sw, sh] = src;
    let [dx, dy, dw, dh] = dest;
    if dw < 1.0 || dh < 1.0 {
        return;
    }
    let (dx, dy, dw, dh) = (dx as i64, dy as i64, dw as i64, dh as i64);
    let same = dw == i64::from(sw) && dh == i64::from(sh);
    let fx = f64::from(sw) / dw as f64;
    let fy = f64::from(sh) / dh as f64;
    for row in 0..dh {
        let cy = dy + row;
        if cy < 0 || cy >= i64::from(ch) {
            continue;
        }
        for col in 0..dw {
            let cx = dx + col;
            if cx < 0 || cx >= i64::from(cw) {
                continue;
            }
            let px = if same {
                image.pixel(sx + col as u32, sy + row as u32)
            } else {
                bilinear(image, [sx, sy, sw, sh], (col as f64 + 0.5) * fx - 0.5, (row as f64 + 0.5) * fy - 0.5)
            };
            let i = (cy as usize * cw as usize + cx as usize) * 4;
            canvas[i..i + 4].copy_from_slice(&px);
        }
    }
}

/// The colour at `(u, v)` in the source rect's pixel space (pixel centres at integers), edges
/// clamped. Mixed in premultiplied form, as CoreGraphics does.
fn bilinear(image: &Bitmap, src: [u32; 4], u: f64, v: f64) -> [u8; 4] {
    let [sx, sy, sw, sh] = src;
    let clamp = |t: f64, n: u32| t.clamp(0.0, f64::from(n - 1));
    let (u, v) = (clamp(u, sw), clamp(v, sh));
    let (u0, v0) = (u.floor(), v.floor());
    let (u1, v1) = ((u0 + 1.0).min(f64::from(sw - 1)), (v0 + 1.0).min(f64::from(sh - 1)));
    let (tu, tv) = (u - u0, v - v0);
    let at = |x: f64, y: f64| {
        let p = image.pixel(sx + x as u32, sy + y as u32);
        let a = f64::from(p[3]) / 255.0;
        [f64::from(p[0]) * a, f64::from(p[1]) * a, f64::from(p[2]) * a, f64::from(p[3])]
    };
    let (p00, p10, p01, p11) = (at(u0, v0), at(u1, v0), at(u0, v1), at(u1, v1));
    let mut out = [0.0f64; 4];
    for c in 0..4 {
        let top = p00[c] + (p10[c] - p00[c]) * tu;
        let bottom = p01[c] + (p11[c] - p01[c]) * tu;
        out[c] = top + (bottom - top) * tv;
    }
    let alpha = out[3];
    if alpha <= 0.0 {
        return [0, 0, 0, 0];
    }
    let a = alpha / 255.0;
    let channel = |c: f64| (c / a).round().clamp(0.0, 255.0) as u8;
    [channel(out[0]), channel(out[1]), channel(out[2]), alpha.round().clamp(0.0, 255.0) as u8]
}
