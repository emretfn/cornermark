//! The pure half of Windows' text and QR recognition (W5), built and tested on every OS; the
//! Windows module (`windows.rs`, `text`) feeds Windows.Media.Ocr and calls these.
//!
//! - QR codes: Windows has no system decoder for a still picture (Windows.Media.Ocr reads text
//!   only; the point-of-service barcode scanner needs a camera), so a pure-Rust one (`rqrr`).
//! - Lines: Windows.Media.Ocr groups words into lines across a whole row of the picture, where
//!   Vision gives each block of text its own line; [`lines`] splits a line where its words are
//!   far apart, so two columns read as two lines, as on macOS.
//! - Boxes in Vision's convention: `[x, y, width, height]`, 0…1 of the picture, origin at the
//!   bottom left.

use crate::text::Found;

/// Every readable QR code in a `width` × `height` RGBA picture (straight alpha, top row first).
pub fn qr_codes(width: u32, height: u32, rgba: &[u8]) -> Vec<Found> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return Vec::new();
    }
    let mut picture = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| luma(&rgba[(y * w + x) * 4..][..4]));
    let mut found = Vec::new();
    for grid in picture.detect_grids() {
        let Ok((_, text)) = grid.decode() else { continue };
        let xs = grid.bounds.map(|p| p.x as f64);
        let ys = grid.bounds.map(|p| p.y as f64);
        let pixels = PixelRect {
            left: xs.iter().copied().fold(f64::MAX, f64::min),
            top: ys.iter().copied().fold(f64::MAX, f64::min),
            right: xs.iter().copied().fold(f64::MIN, f64::max),
            bottom: ys.iter().copied().fold(f64::MIN, f64::max),
        };
        found.push(Found { text, bounding_box: pixels.normalized(width, height) });
    }
    found
}

/// Rec. 601 luma of one straight-alpha pixel over white (a transparent pixel reads as paper).
fn luma(px: &[u8]) -> u8 {
    let y = (299 * px[0] as u32 + 587 * px[1] as u32 + 114 * px[2] as u32) / 1000;
    let a = px[3] as u32;
    ((y * a + 255 * (255 - a)) / 255) as u8
}

/// A box in a picture's pixels, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl PixelRect {
    /// From Windows' `Rect` (x, y, width, height; y down).
    pub fn from_xywh(x: f64, y: f64, width: f64, height: f64) -> PixelRect {
        PixelRect { left: x, top: y, right: x + width, bottom: y + height }
    }

    fn union(self, o: PixelRect) -> PixelRect {
        PixelRect {
            left: self.left.min(o.left),
            top: self.top.min(o.top),
            right: self.right.max(o.right),
            bottom: self.bottom.max(o.bottom),
        }
    }

    /// In Vision's convention for a `width` × `height` picture.
    pub fn normalized(self, width: u32, height: u32) -> [f64; 4] {
        let (w, h) = (width as f64, height as f64);
        [self.left / w, 1.0 - self.bottom / h, (self.right - self.left) / w, (self.bottom - self.top) / h].map(|v| v.clamp(0.0, 1.0))
    }
}

/// One word of a recognized line, left to right as the recognizer gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub bounds: PixelRect,
}

/// A gap between two words wider than this many times the line's height starts a new line.
const COLUMN_GAP: f64 = 2.0;

/// The lines of one recognizer line (`text` = Windows' `OcrLine.Text`, `words` its words) in a
/// `width` × `height` picture: one line, unless a gap between words is wider than twice the
/// line's height, where it splits. A split line's parts join their words the way Windows joined
/// the whole line (with spaces, or with nothing for scripts written without them).
pub fn lines(text: &str, words: &[Word], width: u32, height: u32) -> Vec<Found> {
    let Some(first) = words.first() else {
        return Vec::new();
    };
    let tall = words.iter().map(|w| w.bounds.bottom - w.bounds.top).fold(0.0, f64::max);
    let mut parts: Vec<(Vec<&str>, PixelRect)> = vec![(vec![first.text.as_str()], first.bounds)];
    for pair in words.windows(2) {
        let (before, word) = (&pair[0], &pair[1]);
        let gap = word.bounds.left - before.bounds.right;
        let part = parts.last_mut().expect("one part at least");
        if gap > COLUMN_GAP * tall {
            parts.push((vec![word.text.as_str()], word.bounds));
        } else {
            part.0.push(&word.text);
            part.1 = part.1.union(word.bounds);
        }
    }
    if parts.len() == 1 {
        return vec![Found { text: text.to_owned(), bounding_box: parts[0].1.normalized(width, height) }];
    }
    let joined: String = words.iter().map(|w| w.text.as_str()).collect();
    let separator = if text == joined { "" } else { " " };
    parts.into_iter().map(|(words, bounds)| Found { text: words.join(separator), bounding_box: bounds.normalized(width, height) }).collect()
}

/// The picture Windows.Media.Ocr is handed: BGRA, opaque (straight-alpha RGBA laid over white,
/// as [`qr_codes`] reads it), shrunk by a whole factor until neither side is over `max_side`
/// (`OcrEngine.MaxImageDimension`), each new pixel the mean of its block. Returns the width,
/// height and pixels; boxes are normalized, so the shrink does not move them.
pub fn ocr_picture(width: u32, height: u32, rgba: &[u8], max_side: u32) -> (u32, u32, Vec<u8>) {
    let factor = width.max(height).div_ceil(max_side.max(1)).max(1);
    if factor == 1 {
        let over_white = |v: u8, a: u32| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
        let bgra = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| {
            let a = a as u32;
            [over_white(b, a), over_white(g, a), over_white(r, a), 255]
        });
        return (width, height, bgra.collect());
    }
    let (w, h) = (width.div_ceil(factor), height.div_ceil(factor));
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 3];
            let mut n = 0;
            for sy in y * factor..((y + 1) * factor).min(height) {
                for sx in x * factor..((x + 1) * factor).min(width) {
                    let px = &rgba[(sy as usize * width as usize + sx as usize) * 4..][..4];
                    let a = px[3] as u32;
                    for (s, &v) in sum.iter_mut().zip(px) {
                        *s += (v as u32 * a + 255 * (255 - a)) / 255;
                    }
                    n += 1;
                }
            }
            let o = &mut out[(y as usize * w as usize + x as usize) * 4..][..4];
            o.copy_from_slice(&[(sum[2] / n) as u8, (sum[1] / n) as u8, (sum[0] / n) as u8, 255]);
        }
    }
    (w, h, out)
}
