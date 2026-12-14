//! A synthetic display that films known frames, with no screen and no permission involved (Swift
//! `FixtureFrameSource`, with a scene made to survive H.264 so a test can read every decoded frame
//! back).
//!
//! The scene, in display points with a top-left origin, is a gradient: red grows to the right,
//! green downwards, blue is fixed at [`BLUE`]. So a decoded pixel says where on the display it came
//! from. Over it, across the middle fifth of every frame, a band of [`BITS`] black or white blocks
//! spells the frame's number in binary, most significant bit on the left. [`frame_number`] reads it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cornermark_core::geometry::Rect;

use crate::RecordingError;
use crate::audio::Clicks;
use crate::options::{FrameFormat, PixelDensity, RecordingOptions, frame_format, global_area, source_rect};
use crate::source::{BgraFrame, FailureSink, FrameSink, FrameSource, Pixels, VideoFrame};

/// Blocks in the frame-number band.
pub const BITS: u32 = 12;
/// The scene's blue.
pub const BLUE: u8 = 96;

/// The display every isolated recording uses (Swift `FixtureFrameSource.displayFrame`), in global points.
pub const DISPLAY_FRAME: Rect = Rect::new(0.0, 0.0, 1280.0, 720.0);

/// How a synthetic source delivers.
#[derive(Clone, Debug, PartialEq)]
pub enum Pacing {
    /// `frames` pictures from `start` itself, exactly `1/fps` apart, the first at `origin_ns`;
    /// `skipping` leaves holes.
    Scripted { frames: u32, skipping: BTreeSet<u32>, origin_ns: i64 },
    /// At the real rate on a thread of its own until `stop`.
    Realtime,
    /// Only when [`Manual::advance`] is called, `1/fps` apart.
    Manual(Manual),
}

impl Pacing {
    pub fn scripted(frames: u32) -> Pacing {
        Pacing::Scripted { frames, skipping: BTreeSet::new(), origin_ns: 0 }
    }
}

/// The handle a test advances a manual source with.
#[derive(Clone, Default)]
pub struct Manual(Arc<Mutex<Option<NextFrame>>>);

/// Delivers a manual source's next picture.
type NextFrame = Box<dyn FnMut() + Send>;

impl std::fmt::Debug for Manual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Manual")
    }
}

impl PartialEq for Manual {
    fn eq(&self, other: &Manual) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Manual {
    /// Delivers the next `frames` pictures, on this thread.
    pub fn advance(&self, frames: u32) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(next) = guard.as_mut() {
            for _ in 0..frames {
                next();
            }
        }
    }
}

/// Nanoseconds on the recording clock: the host clock the screen stream and live sound are
/// stamped on (Swift `recordingClockNow`), so synthetic and live sources share it.
pub fn clock_ns() -> i64 {
    cornermark_platform::audio::host_clock_ns()
}

/// The scene's colour at display point `(x, y)` (top-left origin) on a display of `size` points: `[b, g, r]`.
pub fn scene_colour(x: f64, y: f64, size: (f64, f64)) -> [u8; 3] {
    let r = (x / size.0 * 255.0).clamp(0.0, 255.0).round() as u8;
    let g = (y / size.1 * 255.0).clamp(0.0, 255.0).round() as u8;
    [BLUE, g, r]
}

/// The band's rows: the middle fifth.
fn band(height: u32) -> (u32, u32) {
    (height * 2 / 5, height * 3 / 5)
}

/// Reads the frame number from a decoded picture, or `None` when a block is neither black nor white.
pub fn frame_number(frame: &BgraFrame) -> Option<u32> {
    let (top, bottom) = band(frame.height);
    let y = (top + bottom) / 2;
    let mut n = 0;
    for bit in 0..BITS {
        let x = (frame.width * (2 * bit + 1)) / (2 * BITS);
        let [b, g, r, _] = frame.pixel(x, y);
        let level = (u32::from(b) + u32::from(g) + u32::from(r)) / 3;
        let on = match level {
            0..=60 => false,
            196..=255 => true,
            _ => return None,
        };
        n = (n << 1) | u32::from(on);
    }
    Some(n)
}

/// Where the frames' pixels come from on the display.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    format: FrameFormat,
    /// The filmed area, display points, top-left origin.
    source: Rect,
    display: (f64, f64),
}

/// Draws frame `number`; a white frame when `flash` says a click happened since the frame
/// before, at `previous_ns`.
fn render_at(g: &Geometry, number: u32, flash: Option<Clicks>, previous_ns: i64, time_ns: i64) -> BgraFrame {
    if flash.is_some_and(|c| c.clicked_between(previous_ns as f64 / 1e9, time_ns as f64 / 1e9)) {
        let (w, h) = (g.format.width, g.format.height);
        return BgraFrame::packed(w, h, vec![255u8; w as usize * h as usize * 4]);
    }
    render(g, number)
}

/// Draws frame `number`.
fn render(g: &Geometry, number: u32) -> BgraFrame {
    let (w, h) = (g.format.width as usize, g.format.height as usize);
    let mut data = vec![0u8; w * h * 4];
    let (sx, sy) = (g.source.width() / w as f64, g.source.height() / h as f64);
    for y in 0..h {
        let py = g.source.min_y() + (y as f64 + 0.5) * sy;
        for x in 0..w {
            let px = g.source.min_x() + (x as f64 + 0.5) * sx;
            let [b, gr, r] = scene_colour(px, py, g.display);
            let i = (y * w + x) * 4;
            data[i..i + 4].copy_from_slice(&[b, gr, r, 255]);
        }
    }
    let (top, bottom) = band(g.format.height);
    for bit in 0..BITS {
        let on = (number >> (BITS - 1 - bit)) & 1 == 1;
        let v = if on { 255 } else { 0 };
        let (x0, x1) = ((w as u32 * bit / BITS) as usize, (w as u32 * (bit + 1) / BITS) as usize);
        for y in top as usize..bottom as usize {
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
    }
    BgraFrame::packed(g.format.width, g.format.height, data)
}

/// A canned display showing the synthetic scene.
pub struct SyntheticFrameSource {
    display_frame: Rect,
    scale: f64,
    area: Option<Rect>,
    options: RecordingOptions,
    pacing: Pacing,
    geometry: Option<Geometry>,
    point_area: Rect,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    delivered: Arc<std::sync::atomic::AtomicU32>,
    flash: Option<Clicks>,
}

impl SyntheticFrameSource {
    /// `area` in global points (y up), `None` for the whole display.
    pub fn new(display_frame: Rect, scale: f64, area: Option<Rect>, options: RecordingOptions, pacing: Pacing) -> SyntheticFrameSource {
        SyntheticFrameSource {
            display_frame,
            scale,
            area,
            options,
            pacing,
            geometry: None,
            point_area: Rect::ZERO,
            running: Arc::default(),
            thread: None,
            delivered: Arc::default(),
            flash: None,
        }
    }

    /// Whole white pictures, each the first frame at or after a click of `clicks`, for measuring
    /// sound against the picture (Swift `FixtureFrameSource.flash`).
    pub fn with_flash(mut self, clicks: Clicks) -> SyntheticFrameSource {
        self.flash = Some(clicks);
        self
    }

    /// Pictures delivered so far.
    pub fn delivered(&self) -> Arc<std::sync::atomic::AtomicU32> {
        self.delivered.clone()
    }
}

impl FrameSource for SyntheticFrameSource {
    fn delivers_in_real_time(&self) -> bool {
        self.pacing == Pacing::Realtime
    }

    fn prepare(&mut self) -> Result<FrameFormat, RecordingError> {
        let rect = source_rect(&self.area.unwrap_or(self.display_frame), &self.display_frame)
            .ok_or_else(|| RecordingError::Source("The area is outside the display".into()))?;
        self.point_area = global_area(&rect, &self.display_frame);
        let scale = if self.options.density == PixelDensity::Standard { 1.0 } else { self.scale };
        let format = frame_format(&rect, scale, &self.options);
        self.geometry = Some(Geometry { format, source: rect, display: (self.display_frame.width(), self.display_frame.height()) });
        Ok(format)
    }

    fn point_area(&self) -> Rect {
        self.point_area
    }

    fn start(&mut self, deliver: FrameSink, _failed: FailureSink) -> Result<(), RecordingError> {
        if self.geometry.is_none() {
            self.prepare()?;
        }
        let g = self.geometry.expect("prepared");
        let frame_ns = g.format.frame_ns();
        let fps = i64::from(g.format.fps);
        // Exactly i/fps seconds, without the rounding of one frame's length piling up.
        let at = move |i: u32| i64::from(i) * 1_000_000_000 / fps;
        let delivered = self.delivered.clone();
        let flash = self.flash;
        match &self.pacing {
            Pacing::Scripted { frames, skipping, origin_ns } => {
                for i in (0..*frames).filter(|i| !skipping.contains(i)) {
                    let t = origin_ns + at(i);
                    deliver(VideoFrame { pixels: Pixels::Bgra(render_at(&g, i, flash, t - frame_ns, t)), time_ns: t });
                    delivered.fetch_add(1, Ordering::SeqCst);
                }
            }
            Pacing::Realtime => {
                // The first picture right away, as a live stream sends one when it starts.
                let first = clock_ns();
                deliver(VideoFrame { pixels: Pixels::Bgra(render_at(&g, 0, flash, first - frame_ns, first)), time_ns: first });
                delivered.fetch_add(1, Ordering::SeqCst);
                self.running.store(true, Ordering::SeqCst);
                let running = self.running.clone();
                self.thread = Some(std::thread::spawn(move || {
                    let start = Instant::now();
                    let slot = Duration::from_nanos(frame_ns as u64);
                    let (mut n, mut previous): (u32, i64) = (1, first);
                    while running.load(Ordering::SeqCst) {
                        let due = start + slot * n;
                        match due.checked_duration_since(Instant::now()) {
                            Some(wait) => std::thread::sleep(wait),
                            // Behind (a busy machine held this thread): like a screen stream, send
                            // the picture of now rather than every frame missed, at once.
                            None => n = n.max((start.elapsed().as_nanos() / slot.as_nanos()) as u32),
                        }
                        if !running.load(Ordering::SeqCst) {
                            break;
                        }
                        let t = clock_ns();
                        deliver(VideoFrame { pixels: Pixels::Bgra(render_at(&g, n, flash, previous, t)), time_ns: t });
                        delivered.fetch_add(1, Ordering::SeqCst);
                        previous = t;
                        n += 1;
                    }
                }));
            }
            Pacing::Manual(manual) => {
                let mut count: u32 = 0;
                let next = move || {
                    deliver(VideoFrame { pixels: Pixels::Bgra(render(&g, count)), time_ns: at(count) });
                    delivered.fetch_add(1, Ordering::SeqCst);
                    count += 1;
                };
                *manual.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(next));
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let Pacing::Manual(manual) = &self.pacing {
            manual.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }
}

impl Drop for SyntheticFrameSource {
    fn drop(&mut self) {
        self.stop();
    }
}
