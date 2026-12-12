//! Even margins around a capture's content (Swift `AutoBalance`).

use cornermark_core::geometry::Rect;
use tiny_skia::Pixmap;

/// Per-channel difference under which two pixels count as the same margin colour.
pub const TOLERANCE: i32 = 10;

/// Shrinks `crop` so the uniform margin on every side of `image` becomes equal to the smallest
/// one. A side with no margin therefore pulls every side down to zero.
pub(crate) fn balanced_crop(image: &Pixmap, crop: Rect) -> Rect {
    let bounds = Rect::new(0.0, 0.0, f64::from(image.width()), f64::from(image.height()));
    let crop = crop.integral_clamped(&bounds);
    if crop.is_null() {
        return crop;
    }
    let (x0, y0) = (crop.min_x() as usize, crop.min_y() as usize);
    let (w, h) = (crop.width() as usize, crop.height() as usize);
    let stride = image.width() as usize * 4;
    let data = image.data();
    let at = |x: usize, y: usize| (y0 + y) * stride + (x0 + x) * 4;
    let differs = |i: usize, r: usize| (0..4).any(|c| (i32::from(data[i + c]) - i32::from(data[r + c])).abs() > TOLERANCE);
    let row_uniform = |y: usize, r: usize| (0..w).all(|x| !differs(at(x, y), r));
    let col_uniform = |x: usize, r: usize, y0: usize, y1: usize| (y0..y1).all(|y| !differs(at(x, y), r));

    let (mid_x, mid_y) = (w / 2, h / 2);
    let mut top = 0;
    let top_ref = at(mid_x, 0);
    while top < h && row_uniform(top, top_ref) {
        top += 1;
    }
    if top >= h {
        return crop;
    }
    let mut bottom = 0;
    let bottom_ref = at(mid_x, h - 1);
    while bottom < h - top && row_uniform(h - 1 - bottom, bottom_ref) {
        bottom += 1;
    }
    let (ry0, ry1) = (top, h - bottom);
    let mut left = 0;
    let left_ref = at(0, mid_y);
    while left < w && col_uniform(left, left_ref, ry0, ry1) {
        left += 1;
    }
    let mut right = 0;
    let right_ref = at(w - 1, mid_y);
    while right < w - left && col_uniform(w - 1 - right, right_ref, ry0, ry1) {
        right += 1;
    }
    if left + right >= w {
        return crop;
    }
    let target = top.min(bottom).min(left).min(right);
    let (dl, dt, dr, db) = ((left - target) as f64, (top - target) as f64, (right - target) as f64, (bottom - target) as f64);
    Rect::new(crop.min_x() + dl, crop.min_y() + dt, crop.width() - dl - dr, crop.height() - dt - db)
}
