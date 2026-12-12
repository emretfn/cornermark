//! A video becomes an animated GIF (Swift `GifConverter`, `GifAssembler`).
//!
//! The video's own timeline decides what is in the GIF, so a recording's pauses, already absent
//! from its file, are absent from the GIF too. The GIF shows `fps` pictures a second at most: each
//! slot of `1/fps` s shows the latest video frame at or before it, and a picture held for several
//! slots becomes one GIF frame with a longer delay. Delays are whole hundredths, rounded from the
//! slot times, so they never drift. Every GIF loops forever.
//!
//! As ImageIO does for Swift, the frames go to the palette in batches of about 15 million pixels:
//! each batch gets one palette of at most 255 colours, written as every frame's own (local) table;
//! the file has no global palette. A pixel that shows what the frame before it showed is written
//! transparent (disposal "keep"), which is where most of a screen recording's size goes away.
//!
//! The work runs off the caller's thread too: the system decoder feeds `workers` threads that scale
//! the shown frames, and one more thread builds each batch's palette and compresses its frames,
//! again on `workers` threads. The file is the same whatever `workers` is.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

use cornermark_platform::media::{self, BgraFrame};

/// How a video becomes a GIF (Swift `GifOptions`). The defaults keep a screen recording readable
/// at a size a chat or an issue tracker takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GifOptions {
    /// Pictures a second. GIF delays are whole hundredths, so the rate is kept between 1 and 50.
    pub fps: u32,
    /// The longest side in pixels. A smaller video keeps its size.
    pub max_pixel: u32,
}

impl GifOptions {
    pub fn new(fps: i64, max_pixel: i64) -> GifOptions {
        GifOptions { fps: fps.clamp(1, 50) as u32, max_pixel: max_pixel.clamp(16, i64::from(u32::MAX)) as u32 }
    }
}

impl Default for GifOptions {
    fn default() -> GifOptions {
        GifOptions::new(15, 960)
    }
}

/// What a conversion made (Swift `GifReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct GifReport {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub frames: usize,
    /// The sum of the frame delays, in seconds.
    pub duration: f64,
    pub bytes: u64,
}

/// Why a GIF was not made (Swift `GifError`; `Display` = its description).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GifError {
    Unreadable(String),
    Encoder(String),
}

impl std::fmt::Display for GifError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GifError::Unreadable(m) => write!(f, "unreadable({m})"),
            GifError::Encoder(m) => write!(f, "encoder({m})"),
        }
    }
}

impl std::error::Error for GifError {}

/// Pixels one palette batch holds (Swift `GifConverter.batchPixels`, what ImageIO may hold at once).
pub const BATCH_PIXELS: usize = 15_000_000;

/// The threads a conversion uses by default (Swift `GifTuning.standard`): at most half the cores, at most 6.
pub fn standard_workers() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    (cores / 2).clamp(1, 6)
}

/// The GIF's size for a video of `natural` pixels: the longest side at most `max_pixel`, rounded.
pub fn size_for(natural: (u32, u32), max_pixel: u32) -> (u32, u32) {
    let (w, h) = (f64::from(natural.0), f64::from(natural.1));
    let k = (f64::from(max_pixel) / w.max(h)).min(1.0);
    (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1))
}

/// Where slot `slot` starts, in hundredths of a second.
pub fn centis(slot: usize, fps: u32) -> i64 {
    (slot as f64 * 100.0 / f64::from(fps)).round() as i64
}

/// Which video frames the GIF shows, and from which slot (Swift's reading loop). Frames arrive in
/// presentation order; [`Schedule::push`] answers a frame once the next one shows when it stops.
pub struct Schedule<T> {
    fps: u32,
    total: usize,
    slot: usize,
    latest: Option<T>,
}

impl<T> Schedule<T> {
    /// For a video `duration` seconds long, shown at `fps`.
    pub fn new(duration: f64, fps: u32) -> Schedule<T> {
        let total = ((duration * f64::from(fps) - 1e-6).ceil().max(1.0)) as usize;
        Schedule { fps, total, slot: 0, latest: None }
    }

    /// The slots the GIF lasts.
    pub fn total(&self) -> usize {
        self.total
    }

    fn time(&self, slot: usize) -> f64 {
        slot as f64 / f64::from(self.fps)
    }

    /// A decoded frame at `t` seconds. Returns the frame before it with the slot it shows from,
    /// when it shows at all (a frame replaced within one slot never does).
    pub fn push(&mut self, t: f64, frame: T) -> Option<(T, usize)> {
        if self.slot >= self.total {
            return None;
        }
        let mut shown = None;
        if let Some(latest) = self.latest.take()
            && self.time(self.slot) < t - 1e-6
        {
            shown = Some((latest, self.slot));
            while self.slot < self.total && self.time(self.slot) < t - 1e-6 {
                self.slot += 1;
            }
        }
        self.latest = Some(frame);
        shown
    }

    /// The last frame, shown from its slot to the end, once the video ends.
    pub fn finish(&mut self) -> Option<(T, usize)> {
        if self.slot >= self.total {
            return None;
        }
        self.latest.take().map(|f| (f, self.slot))
    }
}

/// Turns the video at `video` into an animated GIF at `gif` (Swift `GifConverter.convert`).
/// `workers` caps the threads that scale and encode frames; the file is the same whatever it is.
/// A GIF already at `gif` is replaced; nothing is left there when the conversion fails.
pub fn convert(video: &Path, gif: &Path, options: &GifOptions, workers: Option<usize>) -> Result<GifReport, GifError> {
    let info = media::video_info(video).map_err(|e| GifError::Unreadable(e.to_string()))?;
    let duration = info.duration_ns as f64 / 1e9;
    if duration <= 0.0 || info.width < 1 || info.height < 1 {
        return Err(GifError::Unreadable("empty video".into()));
    }
    let (width, height) = size_for((info.width, info.height), options.max_pixel);
    let workers = workers.unwrap_or_else(standard_workers).max(1);
    let _ = std::fs::remove_file(gif);
    let file = std::fs::File::create(gif).map_err(|e| GifError::Encoder(format!("cannot create {}: {e}", gif.display())))?;
    let made = run(video, file, Plan { width, height, fps: options.fps, duration, workers });
    match made {
        Ok((frames, centis)) => {
            let bytes = std::fs::metadata(gif).map(|m| m.len()).unwrap_or(0);
            Ok(GifReport { path: gif.to_path_buf(), width, height, frames, duration: centis as f64 / 100.0, bytes })
        }
        Err(e) => {
            let _ = std::fs::remove_file(gif);
            Err(e)
        }
    }
}

#[derive(Clone, Copy)]
struct Plan {
    width: u32,
    height: u32,
    fps: u32,
    duration: f64,
    workers: usize,
}

/// Decodes on this thread, scales on `workers` threads, assembles on one more. Returns the frames
/// written and their delays' sum in hundredths.
fn run(video: &Path, file: std::fs::File, plan: Plan) -> Result<(usize, i64), GifError> {
    let mut schedule = Schedule::<BgraFrame>::new(plan.duration, plan.fps);
    let total = schedule.total();
    std::thread::scope(|scope| {
        let (work, jobs) = mpsc::sync_channel::<(usize, usize, BgraFrame)>(plan.workers * 2);
        let jobs = Arc::new(Mutex::new(jobs));
        let (scaled, results) = mpsc::sync_channel::<(usize, usize, Vec<u8>)>(plan.workers * 2);
        for _ in 0..plan.workers {
            let (jobs, scaled) = (jobs.clone(), scaled.clone());
            scope.spawn(move || {
                loop {
                    let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((seq, start, frame)) = job else { break };
                    if scaled.send((seq, start, scale(&frame, plan.width, plan.height))).is_err() {
                        break;
                    }
                }
            });
        }
        drop((jobs, scaled));
        let assembler = scope.spawn(move || assemble(results, file, plan, total));
        let mut seq = 0;
        let mut send = |shown: Option<(BgraFrame, usize)>| {
            if let Some((frame, start)) = shown
                && work.send((seq, start, frame)).is_ok()
            {
                seq += 1;
            }
        };
        let read = media::read_video(video, &mut |t, frame| send(schedule.push(t as f64 / 1e9, frame.clone())));
        send(schedule.finish());
        drop(send);
        drop(work);
        let assembled = assembler.join().unwrap_or_else(|_| Err(GifError::Encoder("the encoder stopped".into())));
        read.map_err(|e| GifError::Unreadable(e.to_string()))?;
        assembled
    })
}

/// Takes scaled frames in order, works out each one's delay, and writes them batch by batch.
fn assemble(
    results: mpsc::Receiver<(usize, usize, Vec<u8>)>,
    file: std::fs::File,
    plan: Plan,
    total: usize,
) -> Result<(usize, i64), GifError> {
    let mut out = Writer::new(std::io::BufWriter::new(file), plan.width, plan.height)?;
    let capacity = (BATCH_PIXELS / (plan.width as usize * plan.height as usize)).max(4);
    let mut batch = Batch { frames: Vec::with_capacity(capacity), capacity, carry: None, workers: plan.workers };
    let (mut frames, mut sum) = (0usize, 0i64);
    let mut pending = BTreeMap::new();
    let mut next = 0;
    // The picture on screen from slot `.1`, waiting to learn how long it stays.
    let mut held: Option<(Vec<u8>, usize)> = None;
    for (seq, start, rgb) in results {
        pending.insert(seq, (start, rgb));
        while let Some((start, rgb)) = pending.remove(&next) {
            next += 1;
            if let Some((image, from)) = held.take() {
                let delay = centis(start, plan.fps) - centis(from, plan.fps);
                batch.add(image, delay, &mut out)?;
                frames += 1;
                sum += delay;
            }
            held = Some((rgb, start));
        }
    }
    if let Some((image, from)) = held {
        let delay = (centis(total, plan.fps) - centis(from, plan.fps)).max(1);
        batch.add(image, delay, &mut out)?;
        frames += 1;
        sum += delay;
    }
    batch.flush(&mut out)?;
    out.finish()?;
    Ok((frames, sum))
}

/// Draws a decoded frame at the GIF's size as packed RGB, averaging the source pixels each GIF
/// pixel covers (a box filter: the GIF is never larger than the video).
pub fn scale(frame: &BgraFrame, width: u32, height: u32) -> Vec<u8> {
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; w * h * 3];
    if sw == 0 || sh == 0 {
        return out;
    }
    if (sw, sh) == (w, h) {
        for y in 0..h {
            let row = &frame.data[y * frame.stride..y * frame.stride + w * 4];
            for (o, px) in out[y * w * 3..(y + 1) * w * 3].as_chunks_mut::<3>().0.iter_mut().zip(row.as_chunks::<4>().0) {
                o.copy_from_slice(&[px[2], px[1], px[0]]);
            }
        }
        return out;
    }
    let xs = Taps::new(sw, w);
    let ys = Taps::new(sh, h);
    let mut row = vec![0f32; w * 3];
    let mut acc = vec![0f32; w * 3];
    for oy in 0..h {
        acc.iter_mut().for_each(|v| *v = 0.0);
        for &(sy, wy) in ys.of(oy) {
            let src = &frame.data[sy * frame.stride..sy * frame.stride + sw * 4];
            for ox in 0..w {
                let (mut r, mut g, mut b) = (0f32, 0f32, 0f32);
                for &(sx, wx) in xs.of(ox) {
                    let p = &src[sx * 4..sx * 4 + 3];
                    b += f32::from(p[0]) * wx;
                    g += f32::from(p[1]) * wx;
                    r += f32::from(p[2]) * wx;
                }
                row[ox * 3] = r;
                row[ox * 3 + 1] = g;
                row[ox * 3 + 2] = b;
            }
            for (a, v) in acc.iter_mut().zip(&row) {
                *a += v * wy;
            }
        }
        for (o, a) in out[oy * w * 3..(oy + 1) * w * 3].iter_mut().zip(&acc) {
            *o = (a + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// For each output pixel along one axis, the source pixels it covers and their shares.
struct Taps {
    starts: Vec<usize>,
    taps: Vec<(usize, f32)>,
}

impl Taps {
    fn new(source: usize, target: usize) -> Taps {
        let ratio = source as f64 / target as f64;
        let mut starts = Vec::with_capacity(target + 1);
        let mut taps = Vec::new();
        for o in 0..target {
            starts.push(taps.len());
            let (a, b) = (o as f64 * ratio, ((o + 1) as f64 * ratio).min(source as f64));
            if b - a < 1e-9 {
                taps.push(((a as usize).min(source - 1), 1.0));
                continue;
            }
            let mut s = a.floor() as usize;
            while (s as f64) < b && s < source {
                let cover = (b.min(s as f64 + 1.0) - a.max(s as f64)) / (b - a);
                if cover > 1e-9 {
                    taps.push((s, cover as f32));
                }
                s += 1;
            }
        }
        starts.push(taps.len());
        Taps { starts, taps }
    }

    fn of(&self, o: usize) -> &[(usize, f32)] {
        &self.taps[self.starts[o]..self.starts[o + 1]]
    }
}

/// Runs `f` for `0..n` on up to `workers` threads, results in order.
fn parallel<T: Send>(n: usize, workers: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let lanes = workers.min(n).max(1);
    if lanes == 1 {
        return (0..n).map(f).collect();
    }
    let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
    let f = &f;
    let parts: Vec<Vec<(usize, T)>> = std::thread::scope(|scope| {
        let handles: Vec<_> =
            (0..lanes).map(|lane| scope.spawn(move || (lane..n).step_by(lanes).map(|i| (i, f(i))).collect::<Vec<_>>())).collect();
        handles.into_iter().map(|h| h.join().expect("a GIF worker panicked")).collect()
    });
    for (i, v) in parts.into_iter().flatten() {
        out[i] = Some(v);
    }
    out.into_iter().map(|v| v.expect("every index ran")).collect()
}

/// Frames waiting for their palette.
struct Batch {
    frames: Vec<(Vec<u8>, i64)>,
    capacity: usize,
    /// The colours the last written frame left on screen, which the next batch's first frame is
    /// compared with.
    carry: Option<Vec<u8>>,
    workers: usize,
}

impl Batch {
    fn add<W: Write>(&mut self, rgb: Vec<u8>, delay: i64, out: &mut Writer<W>) -> Result<(), GifError> {
        self.frames.push((rgb, delay));
        if self.frames.len() >= self.capacity {
            self.flush(out)?;
        }
        Ok(())
    }

    fn flush<W: Write>(&mut self, out: &mut Writer<W>) -> Result<(), GifError> {
        if self.frames.is_empty() {
            return Ok(());
        }
        let frames = std::mem::take(&mut self.frames);
        let palette = Palette::of(&frames.iter().map(|f| f.0.as_slice()).collect::<Vec<_>>(), self.workers);
        let indices = parallel(frames.len(), self.workers, |n| palette.map(&frames[n].0));
        let carry = self.carry.take();
        let blocks = parallel(frames.len(), self.workers, |n| {
            let previous = |i: usize| -> Option<[u8; 3]> {
                if n == 0 {
                    carry.as_ref().map(|c| [c[i * 3], c[i * 3 + 1], c[i * 3 + 2]])
                } else {
                    Some(palette.colors[usize::from(indices[n - 1][i])])
                }
            };
            let shown: Vec<u8> = indices[n]
                .iter()
                .enumerate()
                .map(|(i, &k)| if previous(i) == Some(palette.colors[usize::from(k)]) { palette.transparent() } else { k })
                .collect();
            frame_block(out.width, out.height, &palette, &shown, frames[n].1)
        });
        if let Some(last) = indices.last() {
            self.carry = Some(last.iter().flat_map(|&k| palette.colors[usize::from(k)]).collect());
        }
        for block in blocks {
            out.write(&block?)?;
        }
        Ok(())
    }
}

/// One batch's colours and how each 5-bit-per-channel colour cell maps to them. The index after
/// the last colour is transparent.
struct Palette {
    colors: Vec<[u8; 3]>,
    lut: Vec<u8>,
}

const CELLS: usize = 1 << 15;
/// The most colours a palette holds; the 256th entry is the transparent one.
const MAX_COLORS: usize = 255;
/// k-means rounds after the median cut.
const REFINE_ROUNDS: usize = 3;

fn cell(r: u8, g: u8, b: u8) -> usize {
    (usize::from(r >> 3) << 10) | (usize::from(g >> 3) << 5) | usize::from(b >> 3)
}

/// A colour cell that holds pixels: how many, and their mean colour.
#[derive(Clone, Copy)]
struct Cell {
    index: usize,
    count: u64,
    mean: [f64; 3],
}

impl Palette {
    /// Median cut over every pixel of the batch: the box with the most squared error splits at its
    /// weighted median along its widest channel, until there are 255 boxes or none can split.
    fn of(frames: &[&[u8]], workers: usize) -> Palette {
        let lanes = workers.min(frames.len()).max(1);
        let parts = parallel(lanes, lanes, |lane| {
            let mut h = vec![[0u64; 4]; CELLS];
            for f in frames.iter().skip(lane).step_by(lanes) {
                for p in f.as_chunks::<3>().0 {
                    let c = &mut h[cell(p[0], p[1], p[2])];
                    c[0] += 1;
                    c[1] += u64::from(p[0]);
                    c[2] += u64::from(p[1]);
                    c[3] += u64::from(p[2]);
                }
            }
            h
        });
        let mut histogram = vec![[0u64; 4]; CELLS];
        for part in parts {
            for (a, b) in histogram.iter_mut().zip(part) {
                for k in 0..4 {
                    a[k] += b[k];
                }
            }
        }
        let cells: Vec<Cell> = histogram
            .iter()
            .enumerate()
            .filter(|(_, c)| c[0] > 0)
            .map(|(index, c)| {
                let n = c[0] as f64;
                Cell { index, count: c[0], mean: [c[1] as f64 / n, c[2] as f64 / n, c[3] as f64 / n] }
            })
            .collect();
        let mut boxes: Vec<Vec<Cell>> = if cells.is_empty() { Vec::new() } else { vec![cells] };
        let mut errors: Vec<f64> = boxes.iter().map(|b| error(b)).collect();
        while boxes.len() < MAX_COLORS {
            let Some((at, _)) =
                errors.iter().enumerate().filter(|(i, e)| boxes[*i].len() > 1 && **e > 0.0).max_by(|a, b| a.1.total_cmp(b.1))
            else {
                break;
            };
            let mut taken = boxes.swap_remove(at);
            errors.swap_remove(at);
            let channel = widest(&taken);
            taken.sort_by(|a, b| a.mean[channel].total_cmp(&b.mean[channel]).then(a.index.cmp(&b.index)));
            let half = taken.iter().map(|c| c.count).sum::<u64>() / 2;
            let mut seen = 0;
            let mut split = 1;
            for (i, c) in taken.iter().enumerate() {
                seen += c.count;
                if seen >= half {
                    split = (i + 1).clamp(1, taken.len() - 1);
                    break;
                }
            }
            let rest = taken.split_off(split);
            errors.push(error(&taken));
            boxes.push(taken);
            errors.push(error(&rest));
            boxes.push(rest);
        }
        // The order of the boxes does not depend on the threads, so neither does the file.
        let mut centres: Vec<[f64; 3]> = boxes
            .iter()
            .map(|b| {
                let n = b.iter().map(|c| c.count as f64).sum::<f64>();
                let m = |k: usize| b.iter().map(|c| c.mean[k] * c.count as f64).sum::<f64>() / n;
                [m(0), m(1), m(2)]
            })
            .collect();
        let cells: Vec<Cell> = boxes.into_iter().flatten().collect();
        // A few rounds of k-means move each colour to the mean of the cells nearest it.
        let mut nearest = vec![0usize; cells.len()];
        for round in 0..=REFINE_ROUNDS {
            let assigned = parallel(cells.len(), workers, |i| closest(&centres, &cells[i].mean));
            nearest = assigned;
            if round == REFINE_ROUNDS {
                break;
            }
            let mut sums = vec![[0f64; 4]; centres.len()];
            for (c, &k) in cells.iter().zip(&nearest) {
                let n = c.count as f64;
                sums[k][0] += n;
                for j in 0..3 {
                    sums[k][j + 1] += c.mean[j] * n;
                }
            }
            for (centre, s) in centres.iter_mut().zip(&sums) {
                if s[0] > 0.0 {
                    *centre = [s[1] / s[0], s[2] / s[0], s[3] / s[0]];
                }
            }
        }
        let colors: Vec<[u8; 3]> = centres.iter().map(|c| c.map(|v| v.round().clamp(0.0, 255.0) as u8)).collect();
        let mut lut = vec![0u8; CELLS];
        for (c, &k) in cells.iter().zip(&nearest) {
            lut[c.index] = k as u8;
        }
        Palette { colors, lut }
    }

    fn transparent(&self) -> u8 {
        self.colors.len() as u8
    }

    fn map(&self, rgb: &[u8]) -> Vec<u8> {
        rgb.as_chunks::<3>().0.iter().map(|p| self.lut[cell(p[0], p[1], p[2])]).collect()
    }

    /// The colour table as written: the colours, the transparent entry, padded to a power of two.
    fn table(&self) -> (Vec<u8>, u8) {
        let entries = (self.colors.len() + 1).next_power_of_two().max(4);
        let mut table: Vec<u8> = self.colors.iter().flatten().copied().collect();
        table.resize(entries * 3, 0);
        (table, entries.trailing_zeros() as u8)
    }
}

/// The index of the centre nearest `colour`.
fn closest(centres: &[[f64; 3]], colour: &[f64; 3]) -> usize {
    let mut best = (0, f64::INFINITY);
    for (k, c) in centres.iter().enumerate() {
        let d = (c[0] - colour[0]).powi(2) + (c[1] - colour[1]).powi(2) + (c[2] - colour[2]).powi(2);
        if d < best.1 {
            best = (k, d);
        }
    }
    best.0
}

/// A box's squared error around its mean, weighted by pixels.
fn error(cells: &[Cell]) -> f64 {
    let n = cells.iter().map(|c| c.count as f64).sum::<f64>();
    let mut total = 0.0;
    for k in 0..3 {
        let mean = cells.iter().map(|c| c.mean[k] * c.count as f64).sum::<f64>() / n;
        total += cells.iter().map(|c| (c.mean[k] - mean).powi(2) * c.count as f64).sum::<f64>();
    }
    total
}

/// The channel whose weighted spread is widest.
fn widest(cells: &[Cell]) -> usize {
    let n = cells.iter().map(|c| c.count as f64).sum::<f64>();
    (0..3)
        .map(|k| {
            let mean = cells.iter().map(|c| c.mean[k] * c.count as f64).sum::<f64>() / n;
            (k, cells.iter().map(|c| (c.mean[k] - mean).powi(2) * c.count as f64).sum::<f64>())
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(k, _)| k)
}

/// A frame's graphic control extension, image descriptor, colour table and compressed pixels.
fn frame_block(width: u32, height: u32, palette: &Palette, indices: &[u8], delay: i64) -> Result<Vec<u8>, GifError> {
    let (table, bits) = palette.table();
    let code_size = bits.max(2);
    let data =
        weezl::encode::Encoder::new(weezl::BitOrder::Lsb, code_size).encode(indices).map_err(|e| GifError::Encoder(format!("LZW: {e}")))?;
    let delay = delay.clamp(0, i64::from(u16::MAX)) as u16;
    let mut out = Vec::with_capacity(data.len() + data.len() / 255 + table.len() + 32);
    // Disposal 1 (keep), with a transparent index.
    out.extend_from_slice(&[0x21, 0xF9, 4, (1 << 2) | 1]);
    out.extend_from_slice(&delay.to_le_bytes());
    out.extend_from_slice(&[palette.transparent(), 0]);
    out.push(0x2C);
    for v in [0u16, 0, width as u16, height as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(0x80 | (bits - 1));
    out.extend_from_slice(&table);
    out.push(code_size);
    for chunk in data.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0);
    Ok(out)
}

/// The file: header with no global palette and the forever loop, frames, trailer (Swift `GifAssembler`).
struct Writer<W: Write> {
    out: W,
    width: u32,
    height: u32,
}

impl<W: Write> Writer<W> {
    fn new(mut out: W, width: u32, height: u32) -> Result<Writer<W>, GifError> {
        if width > u32::from(u16::MAX) || height > u32::from(u16::MAX) {
            return Err(GifError::Encoder(format!("{width}x{height} is too large for a GIF")));
        }
        let mut head = b"GIF89a".to_vec();
        head.extend_from_slice(&(width as u16).to_le_bytes());
        head.extend_from_slice(&(height as u16).to_le_bytes());
        head.extend_from_slice(&[0, 0, 0]);
        head.extend_from_slice(&[0x21, 0xFF, 11]);
        head.extend_from_slice(b"NETSCAPE2.0");
        head.extend_from_slice(&[3, 1, 0, 0, 0]);
        out.write_all(&head).map_err(io)?;
        Ok(Writer { out, width, height })
    }

    fn write(&mut self, block: &[u8]) -> Result<(), GifError> {
        self.out.write_all(block).map_err(io)
    }

    fn finish(mut self) -> Result<(), GifError> {
        self.out.write_all(&[0x3B]).map_err(io)?;
        self.out.flush().map_err(io)
    }
}

fn io(e: std::io::Error) -> GifError {
    GifError::Encoder(e.to_string())
}

/// A GIF read back: its blocks as written, and each frame as a viewer composes it.
#[derive(Clone, Debug)]
pub struct GifFile {
    pub width: u32,
    pub height: u32,
    /// The NETSCAPE2.0 loop count (0 = forever), `None` without one.
    pub loops: Option<u16>,
    pub global_palette: bool,
    pub frames: Vec<GifFrame>,
}

#[derive(Clone, Debug)]
pub struct GifFrame {
    /// Hundredths of a second.
    pub delay: u16,
    pub disposal: u8,
    pub transparent: bool,
    /// x, y, width, height of the frame's image descriptor.
    pub rect: [u32; 4],
    pub local_palette: bool,
    /// Entries in the frame's own colour table.
    pub palette_size: usize,
    pub interlaced: bool,
    /// The whole picture once this frame is drawn, RGBA (transparent where nothing was drawn).
    pub rgba: Vec<u8>,
}

/// Reads every frame of the GIF at `path`.
pub fn read(path: &Path) -> Result<GifFile, GifError> {
    read_frames(path, None)
}

/// The first picture of a GIF (Swift `VideoPoster` for a GIF): width, height, RGBA.
pub fn first_frame(path: &Path) -> Result<(u32, u32, Vec<u8>), GifError> {
    let file = read_frames(path, Some(1))?;
    let frame = file.frames.into_iter().next().ok_or_else(|| GifError::Unreadable("no frame".into()))?;
    Ok((file.width, file.height, frame.rgba))
}

fn read_frames(path: &Path, limit: Option<usize>) -> Result<GifFile, GifError> {
    let unreadable = |e: &dyn std::fmt::Display| GifError::Unreadable(e.to_string());
    let file = std::fs::File::open(path).map_err(|e| unreadable(&e))?;
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    let mut decoder = options.read_info(std::io::BufReader::new(file)).map_err(|e| unreadable(&e))?;
    let (width, height) = (u32::from(decoder.width()), u32::from(decoder.height()));
    let global = decoder.global_palette().map(<[u8]>::to_vec);
    let mut canvas = vec![0u8; width as usize * height as usize * 4];
    let mut frames = Vec::new();
    while limit.is_none_or(|n| frames.len() < n) {
        let Some(frame) = decoder.read_next_frame().map_err(|e| unreadable(&e))? else { break };
        let palette = frame.palette.clone().or_else(|| global.clone()).unwrap_or_default();
        let before = (frame.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
        let (left, top, w, h) = (usize::from(frame.left), usize::from(frame.top), usize::from(frame.width), usize::from(frame.height));
        for y in 0..h {
            for x in 0..w {
                let k = frame.buffer[y * w + x];
                let (cx, cy) = (left + x, top + y);
                if Some(k) == frame.transparent || cx >= width as usize || cy >= height as usize {
                    continue;
                }
                let c = usize::from(k) * 3;
                let rgb = palette.get(c..c + 3).unwrap_or(&[0, 0, 0]);
                let o = (cy * width as usize + cx) * 4;
                canvas[o..o + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        frames.push(GifFrame {
            delay: frame.delay,
            disposal: frame.dispose as u8,
            transparent: frame.transparent.is_some(),
            rect: [left as u32, top as u32, w as u32, h as u32],
            local_palette: frame.palette.is_some(),
            palette_size: frame.palette.as_ref().map_or(0, |p| p.len() / 3),
            interlaced: frame.interlaced,
            rgba: canvas.clone(),
        });
        match (frame.dispose, before) {
            (gif::DisposalMethod::Previous, Some(b)) => canvas = b,
            (gif::DisposalMethod::Background, _) => {
                for y in top..(top + h).min(height as usize) {
                    for x in left..(left + w).min(width as usize) {
                        let o = (y * width as usize + x) * 4;
                        canvas[o..o + 4].fill(0);
                    }
                }
            }
            _ => {}
        }
    }
    let loops = match decoder.repeat() {
        gif::Repeat::Infinite => Some(0),
        gif::Repeat::Finite(0) => None,
        gif::Repeat::Finite(n) => Some(n),
    };
    Ok(GifFile { width, height, loops, global_palette: global.is_some(), frames })
}
