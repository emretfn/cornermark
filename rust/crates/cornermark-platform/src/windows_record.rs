//! The pure side of recording on Windows (W3; no Windows API here, so it is tested on every OS):
//! how often the screen stream hands a frame on, where its picture is cut from and where it goes
//! in the recording's frame, which format the camera is opened in and how its picture becomes the
//! fixed size a recording expects, how WASAPI's samples read, and how much of a fragmented MP4 cut
//! off by a crash is whole.

use std::io::{Read, Seek, SeekFrom};

use crate::media::BgraFrame;

// MARK: Pacing

/// Spaces the stream's frames as ScreenCaptureKit's `minimumFrameInterval` does for Swift: at
/// least 0.92 of a frame apart (8% headroom keeps a 60 Hz display at 60 fps, as on macOS).
/// Windows.Graphics.Capture hands over every frame the desktop composes, up to the display's
/// refresh rate.
#[derive(Clone, Debug)]
pub struct Pacer {
    min_ns: i64,
    last: Option<i64>,
}

impl Pacer {
    pub fn new(fps: u32) -> Pacer {
        Pacer { min_ns: (0.92e9 / f64::from(fps.max(1))).round() as i64, last: None }
    }

    /// Whether a frame composed at `time_ns` goes on; it then counts as the last one.
    pub fn admit(&mut self, time_ns: i64) -> bool {
        if self.last.is_some_and(|last| time_ns - last < self.min_ns) {
            return false;
        }
        self.last = Some(time_ns);
        true
    }
}

// MARK: Geometry

/// The pixels `[x, y, w, h]` of a display capture `content` pixels big that a display-local
/// point rect `[x, y, w, h]` (top-left origin, the stream's `source_rect`) covers at `scale`
/// pixels per point; `None` is the whole display. Kept inside the picture.
pub fn source_pixels(rect: Option<[f64; 4]>, scale: f64, content: (u32, u32)) -> [u32; 4] {
    let (cw, ch) = content;
    let Some([x, y, w, h]) = rect else { return [0, 0, cw, ch] };
    let px = |v: f64| (v * scale).round().max(0.0) as u32;
    let (x, y) = (px(x).min(cw), px(y).min(ch));
    [x, y, px(w).min(cw - x), px(h).min(ch - y)]
}

/// Where a `src` picture goes in a `dst` frame keeping its shape, centred: `[x, y, w, h]`. A
/// display area or a window keeps the frame filled; a window resized while it is recorded is
/// fitted into the frame the recording started with.
pub fn fit(src: (u32, u32), dst: (u32, u32)) -> [u32; 4] {
    if src.0 == 0 || src.1 == 0 || dst.0 == 0 || dst.1 == 0 {
        return [0, 0, 0, 0];
    }
    let s = (f64::from(dst.0) / f64::from(src.0)).min(f64::from(dst.1) / f64::from(src.1));
    let w = ((f64::from(src.0) * s).round() as u32).min(dst.0);
    let h = ((f64::from(src.1) * s).round() as u32).min(dst.1);
    [(dst.0 - w) / 2, (dst.1 - h) / 2, w, h]
}

/// `crop` of `frame` drawn into a black `width` × `height` frame where [`fit`] puts it: the
/// in-memory stand-in for the GPU's video processor when the driver has none.
pub fn place(frame: &BgraFrame, crop: [u32; 4], width: u32, height: u32) -> BgraFrame {
    let [cx, cy, cw, ch] = crop;
    let (cw, ch) = (cw.min(frame.width.saturating_sub(cx)), ch.min(frame.height.saturating_sub(cy)));
    let mut out = vec![0u8; width as usize * height as usize * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let [x, y, w, h] = fit((cw, ch), (width, height));
    if w == 0 || h == 0 {
        return BgraFrame::packed(width, height, out);
    }
    let row = cw as usize * 4;
    let mut cut = Vec::with_capacity(row * ch as usize);
    for r in 0..ch as usize {
        let start = (cy as usize + r) * frame.stride + cx as usize * 4;
        cut.extend_from_slice(&frame.data[start..start + row]);
    }
    let scaled = fill(&BgraFrame::packed(cw, ch, cut), w, h);
    let (dst_row, src_row) = (width as usize * 4, w as usize * 4);
    for r in 0..h as usize {
        let at = (y as usize + r) * dst_row + x as usize * 4;
        out[at..at + src_row].copy_from_slice(&scaled.data[r * src_row..(r + 1) * src_row]);
    }
    BgraFrame::packed(width, height, out)
}

// MARK: Camera

/// One of the camera's native formats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFormat {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// The native format to open the camera in for `want`-sized pictures (Swift asks AVFoundation for
/// 1280 × 720): one with at least 30 fps when there is one; among those the smallest that covers
/// `want`, the wanted shape first; when none covers it, the largest.
pub fn pick_camera_format(formats: &[CameraFormat], want: (u32, u32)) -> Option<usize> {
    let smooth: Vec<usize> = (0..formats.len()).filter(|&i| formats[i].fps >= 29.0).collect();
    let pool: Vec<usize> = if smooth.is_empty() { (0..formats.len()).collect() } else { smooth };
    let aspect = |f: &CameraFormat| f64::from(f.width) / f64::from(f.height.max(1));
    let wanted = f64::from(want.0) / f64::from(want.1.max(1));
    let off_shape = |f: &CameraFormat| (aspect(f) - wanted).abs() > 0.01;
    let area = |f: &CameraFormat| u64::from(f.width) * u64::from(f.height);
    let fps_off = |f: &CameraFormat| ((f.fps - 30.0).abs() * 1000.0) as u64;
    let covering: Vec<usize> = pool.iter().copied().filter(|&i| formats[i].width >= want.0 && formats[i].height >= want.1).collect();
    if !covering.is_empty() {
        return covering.into_iter().min_by_key(|&i| (off_shape(&formats[i]), area(&formats[i]), fps_off(&formats[i])));
    }
    pool.into_iter().max_by_key(|&i| (area(&formats[i]), !off_shape(&formats[i]), u64::MAX - fps_off(&formats[i])))
}

/// `frame` scaled to fill `width` × `height`, cut evenly from the sides that stick out (bilinear,
/// packed rows). The camera's picture always has the size a recording asked for, as
/// AVFoundation's video output gives it on macOS.
pub fn fill(frame: &BgraFrame, width: u32, height: u32) -> BgraFrame {
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let (dw, dh) = (width as usize, height as usize);
    let mut out = vec![0u8; dw * dh * 4];
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return BgraFrame::packed(width, height, out);
    }
    if (sw, sh) == (dw, dh) {
        for y in 0..dh {
            out[y * dw * 4..(y + 1) * dw * 4].copy_from_slice(&frame.data[y * frame.stride..y * frame.stride + dw * 4]);
        }
        return BgraFrame::packed(width, height, out);
    }
    let s = (dw as f64 / sw as f64).max(dh as f64 / sh as f64);
    // The part of the source that shows, in source pixels.
    let (cw, ch) = (dw as f64 / s, dh as f64 / s);
    let (ox, oy) = ((sw as f64 - cw) / 2.0, (sh as f64 - ch) / 2.0);
    let taps = |o: f64, d: usize, step: f64, max: usize| -> Vec<(usize, usize, f32)> {
        (0..d)
            .map(|i| {
                let v = (o + (i as f64 + 0.5) * step - 0.5).clamp(0.0, (max - 1) as f64);
                let a = v.floor() as usize;
                (a, (a + 1).min(max - 1), (v - a as f64) as f32)
            })
            .collect()
    };
    let xs = taps(ox, dw, cw / dw as f64, sw);
    let ys = taps(oy, dh, ch / dh as f64, sh);
    let src = &frame.data;
    for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
        let (r0, r1) = (y0 * frame.stride, y1 * frame.stride);
        let row = &mut out[y * dw * 4..(y + 1) * dw * 4];
        for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
            for c in 0..4 {
                let p = |r: usize, x: usize| f32::from(src[r + x * 4 + c]);
                let top = p(r0, x0) + (p(r0, x1) - p(r0, x0)) * fx;
                let bottom = p(r1, x0) + (p(r1, x1) - p(r1, x0)) * fx;
                row[x * 4 + c] = (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    BgraFrame::packed(width, height, out)
}

// MARK: WASAPI samples

/// How a WASAPI mix format's samples are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcmFormat {
    pub channels: usize,
    pub float: bool,
    pub bits: u16,
}

/// Whether [`planar`] reads this layout: 32-bit float, or 16-, 24- or 32-bit integers.
pub fn readable(f: PcmFormat) -> bool {
    f.float && f.bits == 32 || !f.float && matches!(f.bits, 16 | 24 | 32)
}

/// `frames` interleaved little-endian samples as one `Vec<f32>` per channel (−1…1). A buffer
/// shorter than it says gives what it holds.
pub fn planar(data: &[u8], f: PcmFormat, frames: usize) -> Vec<Vec<f32>> {
    let channels = f.channels.max(1);
    let mut out = vec![Vec::with_capacity(frames); channels];
    let width = usize::from(f.bits / 8).max(1);
    for i in 0..frames * channels {
        let at = i * width;
        let Some(bytes) = data.get(at..at + width) else { break };
        let v = match (f.float, f.bits) {
            (true, 32) => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            (false, 16) => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0,
            (false, 24) => (i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8) as f32 / 8_388_608.0,
            (false, 32) => i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        };
        out[i % channels].push(v);
    }
    out
}

// MARK: Fragments

/// What the top-level boxes of an MP4 say about its fragments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fragments {
    /// A `moov` box came before the first cut.
    pub has_moov: bool,
    /// Whole fragments: a `moof` and the `mdat` after it, both complete.
    pub fragments: usize,
    /// Bytes from the start to the end of the last whole fragment (0 without one).
    pub complete: u64,
}

/// Walks the top-level boxes of a (possibly cut-off) MP4 up to the first one that does not end
/// inside the file. A box whose size says "to the end of the file" (0) is one still being written
/// and counts as cut.
pub fn fragments(file: &mut (impl Read + Seek)) -> std::io::Result<Fragments> {
    let len = file.seek(SeekFrom::End(0))?;
    let mut f = Fragments::default();
    let (mut at, mut fragment_open) = (0u64, false);
    while at + 8 <= len {
        file.seek(SeekFrom::Start(at))?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header)?;
        let kind = [header[4], header[5], header[6], header[7]];
        let (size, header_len) = match u32::from_be_bytes([header[0], header[1], header[2], header[3]]) {
            0 => break,
            1 => {
                if at + 16 > len {
                    break;
                }
                let mut large = [0u8; 8];
                file.read_exact(&mut large)?;
                (u64::from_be_bytes(large), 16)
            }
            s => (u64::from(s), 8),
        };
        if size < header_len || at.checked_add(size).is_none_or(|end| end > len) {
            break;
        }
        match &kind {
            b"moov" => f.has_moov = true,
            b"moof" => fragment_open = true,
            b"mdat" if fragment_open => {
                fragment_open = false;
                f.fragments += 1;
                f.complete = at + size;
            }
            _ => {}
        }
        at += size;
    }
    Ok(f)
}
