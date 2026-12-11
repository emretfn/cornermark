//! Canned displays and windows, with no system and no permission involved (Swift
//! `FixtureScreenSource`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cornermark_core::geometry::Point;

use crate::{Bitmap, CaptureFailure, DisplaySnapshot, ScreenSource, WindowCaptureOptions, WindowSnapshot, area};

/// A live frame for `display(id)`: the display id and how many fresh captures came before.
pub type LiveFrame = Box<dyn Fn(u32, usize) -> Option<Bitmap> + Send + Sync>;

/// Serves the displays and windows it was given. `fail` makes every call answer that failure.
#[derive(Default)]
pub struct FakeScreenSource {
    pub snapshots: Vec<DisplaySnapshot>,
    pub windows: Vec<WindowSnapshot>,
    /// A window's own picture; without one, the window is cut from the display under its centre.
    /// With `include_shadow` either is drawn on a margin with Swift's fixture drop shadow.
    pub window_images: HashMap<u32, Bitmap>,
    failure: Mutex<Option<CaptureFailure>>,
    live: Option<LiveFrame>,
    fresh: AtomicUsize,
    calls: Mutex<Vec<String>>,
}

impl std::fmt::Debug for FakeScreenSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeScreenSource").field("snapshots", &self.snapshots).field("windows", &self.windows).finish_non_exhaustive()
    }
}

impl FakeScreenSource {
    pub fn new(snapshots: Vec<DisplaySnapshot>) -> FakeScreenSource {
        FakeScreenSource { snapshots, ..FakeScreenSource::default() }
    }

    pub fn with_windows(mut self, windows: Vec<WindowSnapshot>) -> FakeScreenSource {
        self.windows = windows;
        self
    }

    /// Makes the screen change between fresh `display(id)` captures (Swift `liveFrame`).
    pub fn with_live_frames(mut self, live: LiveFrame) -> FakeScreenSource {
        self.live = Some(live);
        self
    }

    /// From now on every call fails with `failure` (`None` heals it).
    pub fn fail(&self, failure: Option<CaptureFailure>) {
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = failure;
    }

    /// The calls made so far, by name, in order: `displays`, `windows`, `window_image 7`, `display 2`.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn enter(&self, call: String) -> Result<(), CaptureFailure> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(call);
        match self.failure.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(f) => Err(f),
            None => Ok(()),
        }
    }
}

impl ScreenSource for FakeScreenSource {
    fn displays(&self) -> Result<Vec<DisplaySnapshot>, CaptureFailure> {
        self.enter("displays".into())?;
        Ok(self.snapshots.clone())
    }

    fn windows(&self) -> Result<Vec<WindowSnapshot>, CaptureFailure> {
        self.enter("windows".into())?;
        Ok(self.windows.clone())
    }

    fn window_image(&self, window: &WindowSnapshot, options: WindowCaptureOptions) -> Result<Bitmap, CaptureFailure> {
        self.enter(format!("window_image {}", window.id))?;
        let center = Point::new(window.frame.mid_x(), window.frame.mid_y());
        let display = self
            .snapshots
            .iter()
            .find(|d| d.geometry.frame.contains(center))
            .or(self.snapshots.first())
            .ok_or(CaptureFailure::NoDisplay)?;
        let body = match self.window_images.get(&window.id) {
            Some(image) => image.clone(),
            None => {
                area::crop(display, &window.frame).ok_or_else(|| CaptureFailure::Other("Fixture window is outside every display".into()))?
            }
        };
        Ok(if options.include_shadow { with_shadow(&body, display.geometry.scale) } else { body })
    }

    fn display(&self, id: u32) -> Result<DisplaySnapshot, CaptureFailure> {
        self.enter(format!("display {id}"))?;
        let mut snap = self.snapshots.iter().find(|d| d.geometry.id == id).cloned().ok_or(CaptureFailure::NoDisplay)?;
        let call = self.fresh.fetch_add(1, Ordering::SeqCst);
        if let Some(frame) = self.live.as_ref().and_then(|live| live(id, call)) {
            snap.image = frame;
        }
        Ok(snap)
    }
}

/// Swift `FixtureScreenSource.shadowMargin`: room around the window for its shadow, in points.
const SHADOW_MARGIN: f64 = 24.0;
/// The shadow's blur (CoreGraphics `setShadow(blur:)`), in points.
const SHADOW_BLUR: f64 = 18.0;
/// How far the shadow falls below the window, in points.
const SHADOW_DROP: f64 = 10.0;
const SHADOW_ALPHA: f64 = 0.55;

/// `body` on a transparent margin with the fixture's drop shadow under it (Swift
/// `FixtureScreenSource.image(of:options:)` with `includeShadow`): black at 0.55, blurred by a
/// Gaussian of sigma `blur / 2` cut off at `blur`, `drop` points down, everything times `scale`.
fn with_shadow(body: &Bitmap, scale: f64) -> Bitmap {
    let m = (SHADOW_MARGIN * scale) as usize;
    let drop = (SHADOW_DROP * scale).round() as usize;
    let (bw, bh) = (body.width() as usize, body.height() as usize);
    let (w, h) = (bw + 2 * m, bh + 2 * m);

    // The body's coverage, where the shadow falls.
    let mut mask = vec![0f32; w * h];
    for y in 0..bh {
        let ty = y + m + drop;
        if ty >= h {
            break;
        }
        for x in 0..bw {
            mask[ty * w + x + m] = f32::from(body.pixel(x as u32, y as u32)[3]) / 255.0;
        }
    }
    let kernel = gaussian(SHADOW_BLUR * scale / 2.0, (SHADOW_BLUR * scale).round() as usize);
    let blurred = blur_rows(&blur_cols(&mask, w, h, &kernel), w, h, &kernel);

    let mut px = vec![0u8; w * h * 4];
    for (i, a) in blurred.iter().enumerate() {
        let shadow = f64::from(*a) * SHADOW_ALPHA;
        let (x, y) = (i % w, i / w);
        let inside = x >= m && y >= m && x < m + bw && y < m + bh;
        let [r, g, b, ba] = if inside { body.pixel((x - m) as u32, (y - m) as u32) } else { [0, 0, 0, 0] };
        // The body over the black shadow, straight alpha.
        let top = f64::from(ba) / 255.0;
        let out = top + shadow * (1.0 - top);
        let o = &mut px[i * 4..i * 4 + 4];
        if out > 0.0 {
            let k = top / out;
            o[0] = (f64::from(r) * k).round() as u8;
            o[1] = (f64::from(g) * k).round() as u8;
            o[2] = (f64::from(b) * k).round() as u8;
            o[3] = (out * 255.0).round() as u8;
        }
    }
    Bitmap::new(w as u32, h as u32, px)
}

/// A normalized Gaussian of `sigma`, `radius` taps on each side.
fn gaussian(sigma: f64, radius: usize) -> Vec<f32> {
    let taps: Vec<f64> = (0..=2 * radius).map(|i| (-((i as f64 - radius as f64).powi(2)) / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f64 = taps.iter().sum();
    taps.iter().map(|t| (t / sum) as f32).collect()
}

fn blur_rows(src: &[f32], w: usize, h: usize, k: &[f32]) -> Vec<f32> {
    let r = k.len() / 2;
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0f32;
            for (j, t) in k.iter().enumerate() {
                let sx = x as isize + j as isize - r as isize;
                if sx >= 0 && (sx as usize) < w {
                    acc += src[y * w + sx as usize] * t;
                }
            }
            out[y * w + x] = acc;
        }
    }
    out
}

fn blur_cols(src: &[f32], w: usize, h: usize, k: &[f32]) -> Vec<f32> {
    let r = k.len() / 2;
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for (j, t) in k.iter().enumerate() {
            let sy = y as isize + j as isize - r as isize;
            if sy < 0 || sy as usize >= h {
                continue;
            }
            let (row, from) = (y * w, sy as usize * w);
            for x in 0..w {
                out[row + x] += src[from + x] * t;
            }
        }
    }
    out
}
