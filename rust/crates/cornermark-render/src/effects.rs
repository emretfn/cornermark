//! Redaction effects that read and rewrite the pixels already composited (Swift `PixelEffects`).
//! Plain integer and float math on the premultiplied buffer, so results are the same on every
//! machine and match Swift's byte for byte.

use cornermark_core::document::BlurMode;
use cornermark_core::geometry::Rect;
use tiny_skia::Pixmap;

/// Swift's `SplitMix64`.
pub(crate) struct SplitMix64(pub u64);

impl SplitMix64 {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

struct Region {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

fn region(rect: &Rect, pix: &Pixmap) -> Option<Region> {
    let bounds = Rect::new(0.0, 0.0, f64::from(pix.width()), f64::from(pix.height()));
    let r = rect.integral_clamped(&bounds);
    if r.is_null() || r.width() < 1.0 || r.height() < 1.0 {
        return None;
    }
    Some(Region { x: r.min_x() as usize, y: r.min_y() as usize, w: r.width() as usize, h: r.height() as usize })
}

fn read(reg: &Region, pix: &Pixmap) -> Vec<u8> {
    let stride = pix.width() as usize * 4;
    let mut out = Vec::with_capacity(reg.w * reg.h * 4);
    for row in 0..reg.h {
        let start = (reg.y + row) * stride + reg.x * 4;
        out.extend_from_slice(&pix.data()[start..start + reg.w * 4]);
    }
    out
}

fn write(px: &[u8], reg: &Region, pix: &mut Pixmap) {
    let stride = pix.width() as usize * 4;
    let data = pix.data_mut();
    for row in 0..reg.h {
        let start = (reg.y + row) * stride + reg.x * 4;
        data[start..start + reg.w * 4].copy_from_slice(&px[row * reg.w * 4..(row + 1) * reg.w * 4]);
    }
}

pub(crate) fn blur(rect: &Rect, mode: BlurMode, pix: &mut Pixmap) {
    let Some(reg) = region(rect, pix) else { return };
    let mut px = read(&reg, pix);
    let short = reg.w.min(reg.h) as f64;
    match mode {
        BlurMode::Smooth => gaussian(&mut px, reg.w, reg.h, (short * 0.12).clamp(6.0, 28.0)),
        BlurMode::Secure => {
            // One sample per block per channel survives, so no sharpening of the output can bring
            // back what the block averages already dropped.
            let block = 10.max((short / 4.0) as usize);
            px = coarse_upsample(&px, reg.w, reg.h, block);
            gaussian(&mut px, reg.w, reg.h, block as f64 * 0.3);
        }
    }
    write(&px, &reg, pix);
}

pub(crate) fn gaussian(px: &mut [u8], w: usize, h: usize, sigma: f64) {
    let mut scratch = px.to_vec();
    for radius in box_radii(sigma, 3) {
        if radius > 0 {
            box_pass(px, &mut scratch, w, h, radius, true);
            box_pass(&scratch, px, w, h, radius, false);
        }
    }
}

fn box_radii(sigma: f64, n: usize) -> Vec<usize> {
    let nd = n as f64;
    let ideal = (12.0 * sigma * sigma / nd + 1.0).sqrt();
    let mut wl = ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    wl = wl.max(1);
    let wu = wl + 2;
    let m = ((12.0 * sigma * sigma - nd * (wl * wl) as f64 - 4.0 * nd * wl as f64 - 3.0 * nd) / (-4.0 * wl as f64 - 4.0)).round() as i64;
    (0..n as i64).map(|i| (((if i < m { wl } else { wu }) - 1) / 2) as usize).collect()
}

fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, n) = if horizontal { (h, w) } else { (w, h) };
    let step = if horizontal { 4 } else { w * 4 };
    let line_step = if horizontal { w * 4 } else { 4 };
    let window = (2 * r + 1) as i64;
    let r = r as i64;
    for line in 0..lines {
        let base = line * line_step;
        for c in 0..4 {
            let at = |i: i64| i64::from(src[base + (i.clamp(0, n as i64 - 1) as usize) * step + c]);
            let mut sum: i64 = (-r..=r).map(at).sum();
            for i in 0..n as i64 {
                dst[base + i as usize * step + c] = ((sum + window / 2) / window) as u8;
                sum += at(i + r + 1) - at(i - r);
            }
        }
    }
}

fn coarse_upsample(px: &[u8], w: usize, h: usize, block: usize) -> Vec<u8> {
    let (gw, gh) = (w.div_ceil(block), h.div_ceil(block));
    let mut grid = vec![0f32; gw * gh * 4];
    for gy in 0..gh {
        for gx in 0..gw {
            let mut sum = [0i64; 4];
            let mut count = 0;
            for y in gy * block..((gy + 1) * block).min(h) {
                for x in gx * block..((gx + 1) * block).min(w) {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        sum[c] += i64::from(px[i + c]);
                    }
                    count += 1;
                }
            }
            for c in 0..4 {
                grid[(gy * gw + gx) * 4 + c] = sum[c] as f32 / count as f32;
            }
        }
    }
    let mut out = vec![0u8; w * h * 4];
    let inv = 1.0 / block as f32;
    for y in 0..h {
        let fy = (y as f32 + 0.5) * inv - 0.5;
        let y0 = (fy.floor() as i64).clamp(0, gh as i64 - 1) as usize;
        let y1 = (y0 + 1).min(gh - 1);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..w {
            let fx = (x as f32 + 0.5) * inv - 0.5;
            let x0 = (fx.floor() as i64).clamp(0, gw as i64 - 1) as usize;
            let x1 = (x0 + 1).min(gw - 1);
            let tx = (fx - x0 as f32).clamp(0.0, 1.0);
            for c in 0..4 {
                let a = grid[(y0 * gw + x0) * 4 + c];
                let b = grid[(y0 * gw + x1) * 4 + c];
                let d = grid[(y1 * gw + x0) * 4 + c];
                let e = grid[(y1 * gw + x1) * 4 + c];
                let top = a + (b - a) * tx;
                let v = top + ((d + (e - d) * tx) - top) * ty;
                out[(y * w + x) * 4 + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Block averages with a deterministic per-block brightness jitter derived from `seed`.
/// Plain block averaging can be matched against rendered guesses of the hidden text; the jitter
/// makes each block's value depend on a secret the viewer does not have.
pub(crate) fn pixelate(rect: &Rect, block_size: i64, seed: u64, pix: &mut Pixmap) {
    let Some(reg) = region(rect, pix) else { return };
    let mut px = read(&reg, pix);
    let block = block_size.max(2) as usize;
    let (w, h) = (reg.w, reg.h);
    for by in (0..h).step_by(block) {
        for bx in (0..w).step_by(block) {
            let (x1, y1) = ((bx + block).min(w), (by + block).min(h));
            let mut sum = [0i64; 4];
            for y in by..y1 {
                for x in bx..x1 {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        sum[c] += i64::from(px[i + c]);
                    }
                }
            }
            let count = ((x1 - bx) * (y1 - by)) as i64;
            let mut avg = sum.map(|s| (s + count / 2) / count);
            // Keyed on grid position relative to the region so moving the annotation keeps its look.
            let (gx, gy) = ((bx / block) as u64, (by / block) as u64);
            let mut rng = SplitMix64(seed ^ gx.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ gy.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
            rng.next();
            let shift = (rng.next() % 21) as i64 - 10;
            let alpha = avg[3];
            for value in avg.iter_mut().take(3) {
                let chroma = (rng.next() % 5) as i64 - 2;
                *value = (*value + shift + chroma).max(0).min(alpha);
            }
            for y in by..y1 {
                for x in bx..x1 {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        px[i + c] = avg[c] as u8;
                    }
                }
            }
        }
    }
    write(&px, &reg, pix);
}
