//! One tall (or wide) picture from successive frames of a scrolling view (Swift `ScrollStitcher`).
//!
//! Pure: frames in, outcomes and a page out, no screen and no clock, so it is fast to test.
//! Internally everything is "lines along the scroll axis": rows for vertical scrolling, columns
//! for horizontal (frames are transposed on the way in and out), so there is one matcher.
//!
//! Swift keeps premultiplied RGBA; [`Bitmap`] is straight alpha. Frames are premultiplied on the
//! way in and the page is un-premultiplied on the way out, so translucent pixels hash and match as
//! they do in Swift. Screen captures are opaque, where both forms are the same bytes.

use cornermark_core::selection::ScrollOutcome;

use crate::Bitmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    Vertical,
    Horizontal,
}

/// Swift `ScrollStitcher.Options`.
#[derive(Clone, Debug, PartialEq)]
pub struct StitchOptions {
    pub axis: Axis,
    /// Lines pinned at the start (header or left rail) and end (footer or right rail) of every
    /// frame. `None` detects them as the lines that are identical between consecutive frames.
    pub sticky_start: Option<usize>,
    pub sticky_end: Option<usize>,
    /// Upper bound for auto-detected sticky regions, per side, as a fraction of the frame.
    pub max_sticky_fraction: f64,
    /// Fewest overlapping lines a match may rest on, capped at a quarter of the scrolling area.
    pub min_overlap: usize,
    /// Share of overlapping lines allowed to differ (cursor blink, tiny animations).
    pub mismatch_tolerance: f64,
}

impl Default for StitchOptions {
    fn default() -> StitchOptions {
        StitchOptions {
            axis: Axis::Vertical,
            sticky_start: None,
            sticky_end: None,
            max_sticky_fraction: 0.4,
            min_overlap: 24,
            mismatch_tolerance: 0.01,
        }
    }
}

/// One frame as lines along the scroll axis.
struct Lines {
    bytes: Vec<u8>,
    count: usize,
    line_bytes: usize,
    hashes: Vec<u64>,
    /// False for single-colour lines. Matches made only of those say nothing about the offset.
    informative: Vec<bool>,
}

impl Lines {
    fn new(frame: &Bitmap, axis: Axis) -> Lines {
        let (w, h) = (frame.width() as usize, frame.height() as usize);
        let premultiplied = premultiply(frame.rgba());
        let (bytes, count, line_bytes) = match axis {
            Axis::Vertical => (premultiplied, h, w * 4),
            Axis::Horizontal => (transpose(&premultiplied, w, h), w, h * 4),
        };
        let hashes = (0..count).map(|i| hash(&bytes[i * line_bytes..(i + 1) * line_bytes])).collect();
        let informative = (0..count).map(|i| is_varied(&bytes[i * line_bytes..(i + 1) * line_bytes])).collect();
        Lines { bytes, count, line_bytes, hashes, informative }
    }
}

/// Whether any pixel of the line differs from its neighbour in the top six bits of a colour channel.
fn is_varied(line: &[u8]) -> bool {
    let pixels = line.as_chunks::<4>().0;
    pixels.iter().zip(&pixels[1..]).any(|(a, b)| (0..3).any(|c| a[c] & 0xFC != b[c] & 0xFC))
}

/// FNV-1a over the top six bits of each channel, so compression noise does not break equality.
fn hash(line: &[u8]) -> u64 {
    line.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &b| (h ^ u64::from(b & 0xFC)).wrapping_mul(0x0000_0100_0000_01B3))
}

/// Pixel `(x, y)` of a `w`×`h` picture moves to `(y, x)` of an `h`×`w` one.
fn transpose(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let (s, d) = ((y * w + x) * 4, (x * h + y) * 4);
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

fn premultiply(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for p in out.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] != 255) {
        let a = u32::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
    out
}

fn unpremultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] != 255) {
        let a = u32::from(p[3]);
        for c in &mut p[..3] {
            *c = (u32::from(*c) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
        }
    }
}

fn common_prefix(a: &[u64], b: &[u64]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn common_suffix(a: &[u64], b: &[u64]) -> usize {
    a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count()
}

#[derive(Default)]
pub struct ScrollStitcher {
    options: StitchOptions,
    data: Vec<u8>,
    line_bytes: usize,
    previous: Option<Lines>,
    /// Sticky sizes are measured once, on the first pair of frames that matches, and then kept:
    /// re-measuring per pair would let coincidentally blank lines change what counts as footer.
    locked_sticky: Option<(usize, usize)>,
    /// Last accepted frame's trailing sticky lines. Held apart from `data` so the footer appears
    /// once, at the end.
    footer: Vec<u8>,
}

impl std::fmt::Debug for ScrollStitcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollStitcher").field("options", &self.options).field("lines", &self.line_count()).finish_non_exhaustive()
    }
}

impl ScrollStitcher {
    pub fn new(options: StitchOptions) -> ScrollStitcher {
        ScrollStitcher { options, ..ScrollStitcher::default() }
    }

    pub fn options(&self) -> &StitchOptions {
        &self.options
    }

    /// Lines accumulated so far along the scroll axis.
    pub fn line_count(&self) -> usize {
        (self.data.len() + self.footer.len()).checked_div(self.line_bytes).unwrap_or(0)
    }

    /// Adds the next frame and says what it did to the page.
    pub fn add(&mut self, frame: &Bitmap) -> ScrollOutcome {
        if frame.width() == 0 || frame.height() == 0 {
            return ScrollOutcome::Unreadable;
        }
        let cur = Lines::new(frame, self.options.axis);
        let Some(prev) = &self.previous else {
            self.data = cur.bytes.clone();
            self.line_bytes = cur.line_bytes;
            self.previous = Some(cur);
            return ScrollOutcome::Started;
        };
        if prev.count != cur.count || prev.line_bytes != cur.line_bytes {
            return ScrollOutcome::SizeMismatch;
        }
        if prev.hashes == cur.hashes {
            return ScrollOutcome::NoMovement;
        }

        let n = cur.count;
        let cap = (n as f64 * self.options.max_sticky_fraction.clamp(0.0, 0.49)) as usize;

        // Candidate sticky sizes, tried in order. Detected regions are first trimmed back to their
        // last varied line, because blank page margin that merely sits next to a header is not
        // part of it and would hide content that later scrolls into that margin. The untrimmed
        // size is the fallback for headers that really end in padding.
        let candidates: Vec<(usize, usize)> = match self.locked_sticky {
            Some(locked) => vec![locked],
            None => {
                let (start, end) = (self.options.sticky_start, self.options.sticky_end);
                let top = start.unwrap_or_else(|| common_prefix(&prev.hashes, &cur.hashes)).min(cap);
                let bottom = end.unwrap_or_else(|| common_suffix(&prev.hashes, &cur.hashes)).min(cap);
                let (mut t, mut b) = (if start.is_none() { top } else { 0 }, if end.is_none() { bottom } else { 0 });
                while t > 0 && !cur.informative[t - 1] {
                    t -= 1;
                }
                while b > 0 && !cur.informative[n - b] {
                    b -= 1;
                }
                let trimmed = (if start.is_none() { t } else { top }, if end.is_none() { b } else { bottom });
                if trimmed != (top, bottom) { vec![trimmed, (top, bottom)] } else { vec![(top, bottom)] }
            }
        };

        let mut found = None;
        let (mut saw_backward, mut saw_still) = (false, false);
        for (top, bottom) in candidates {
            let Some(shift) = self.best_shift(prev, &cur, top, bottom) else { continue };
            if shift > 0 {
                found = Some((shift as usize, top, bottom));
                break;
            }
            if shift < 0 {
                saw_backward = true;
            } else {
                saw_still = true;
            }
        }

        let Some((shift, top, bottom)) = found else {
            return if saw_backward {
                ScrollOutcome::ScrolledBackward
            } else if saw_still {
                ScrollOutcome::NoMovement
            } else {
                ScrollOutcome::NoOverlap
            };
        };

        let lb = self.line_bytes;
        let body_end = n - bottom;
        if self.locked_sticky.is_none() {
            self.locked_sticky = Some((top, bottom));
            // The first frame's own tail was stored as ordinary lines; it is the footer.
            let drop = bottom.min(self.line_count()) * lb;
            self.data.truncate(self.data.len() - drop);
        }
        self.data.extend_from_slice(&cur.bytes[(body_end - shift) * lb..body_end * lb]);
        self.footer = cur.bytes[body_end * lb..n * lb].to_vec();
        self.previous = Some(cur);
        ScrollOutcome::Appended { lines: shift as i32 }
    }

    /// Offset of `cur` relative to `prev` over the scrolling area between the sticky regions, or
    /// `None` if no offset explains it. Positive means the view moved forward.
    fn best_shift(&self, prev: &Lines, cur: &Lines, top: usize, bottom: usize) -> Option<isize> {
        let body_start = top;
        let body_n = cur.count as isize - bottom as isize - top as isize;
        if body_n < 8 {
            return None;
        }
        let min_overlap = 4.max((self.options.min_overlap as isize).min(body_n / 4));

        // Ranked by how many distinct (non-blank) lines agree, so an offset that merely lines up
        // blank margins with blank margins cannot beat the real one; then fewer mismatches, then
        // the smaller move.
        let mut best: Option<(isize, usize, usize)> = None;
        let reach = body_n - min_overlap;
        for shift in -reach..=reach {
            let overlap = (body_n - shift.abs()) as usize;
            let allowed = (overlap as f64 * self.options.mismatch_tolerance) as usize;
            // For shift > 0 the frame moved down: cur[r] == prev[r + shift].
            let p_off = body_start + shift.max(0) as usize;
            let c_off = body_start + (-shift).max(0) as usize;
            let (mut bad, mut evidence) = (0usize, 0usize);
            let mut r = 0;
            while r < overlap {
                if prev.hashes[p_off + r] != cur.hashes[c_off + r] {
                    bad += 1;
                    if bad > allowed {
                        break;
                    }
                } else if cur.informative[c_off + r] {
                    evidence += 1;
                }
                r += 1;
            }
            if r != overlap {
                continue;
            }
            let better = match best {
                None => true,
                Some((b_shift, b_bad, b_evidence)) => {
                    evidence > b_evidence || (evidence == b_evidence && (bad < b_bad || (bad == b_bad && shift.abs() < b_shift.abs())))
                }
            };
            if better {
                best = Some((shift, bad, evidence));
            }
        }
        best.map(|(shift, _, _)| shift)
    }

    /// The stitched page so far, `None` before the first frame.
    pub fn image(&self) -> Option<Bitmap> {
        if self.line_bytes == 0 || self.data.is_empty() {
            return None;
        }
        let count = self.line_count();
        let across = self.line_bytes / 4;
        let mut lines = Vec::with_capacity(self.data.len() + self.footer.len());
        lines.extend_from_slice(&self.data);
        lines.extend_from_slice(&self.footer);
        let (w, h, mut rgba) = match self.options.axis {
            Axis::Vertical => (across, count, lines),
            Axis::Horizontal => (count, across, transpose(&lines, across, count)),
        };
        unpremultiply(&mut rgba);
        Some(Bitmap::new(w as u32, h as u32, rgba))
    }
}
