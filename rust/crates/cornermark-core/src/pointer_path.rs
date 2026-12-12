//! A recorded pointer track read for drawing (Swift `PointerPath` in `CursorTrack.swift`, and
//! `CriticalSpring` in `ZoomFollow.swift`): straight lines between samples, a critically damped
//! spring's state at every sample, and the stretches in which the pointer moved. The camera that
//! follows the pointer (V3) and the drawn pointer (V4) both read it.

use std::sync::{Arc, Mutex};

use crate::project::{PointerSample, pointer_position};

/// A critically damped spring chasing a target that moves in a straight line, solved exactly, so
/// no step size can go unstable (Swift `CriticalSpring`).
pub mod critical_spring {
    /// The position and speed `tau` seconds after (`x`, `v`), while the target runs from `g0` to
    /// `g1` over `span` seconds at natural frequency `w`.
    pub fn advance(x: f64, v: f64, g0: f64, g1: f64, span: f64, tau: f64, w: f64) -> (f64, f64) {
        let slope = if span > 0.0 { (g1 - g0) / span } else { 0.0 };
        let decay = (-w * tau).exp();
        let u0 = x - g0 + 2.0 * slope / w;
        let k = v - slope + w * u0;
        let u = (u0 + k * tau) * decay;
        let du = (k - w * (u0 + k * tau)) * decay;
        (g0 + slope * tau + u - 2.0 * slope / w, slope + du)
    }
}

/// The pointer spring's natural frequency in radians a second (Swift `CursorTrack.springRate`).
pub const SPRING_RATE: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spring {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
}

/// Swift `PointerPath`. Build it once per track: every answer is a closed form of the track and
/// the time.
#[derive(Clone, Debug, PartialEq)]
pub struct PointerPath {
    samples: Vec<PointerSample>,
    springs: Vec<Spring>,
    move_starts: Vec<f64>,
    move_ends: Vec<f64>,
}

impl PointerPath {
    /// Far below a pixel: two samples this close are the same still pointer.
    pub const STILL_TOLERANCE: f64 = 0.001;

    /// `None` for an empty track.
    pub fn new(samples: &[PointerSample]) -> Option<PointerPath> {
        let first = *samples.first()?;
        let mut springs = Vec::with_capacity(samples.len());
        springs.push(Spring { x: first.x, y: first.y, vx: 0.0, vy: 0.0 });
        let (mut starts, mut ends): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        for pair in samples.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let last = springs[springs.len() - 1];
            let dt = b.t - a.t;
            if dt <= 0.0 || dt.is_nan() {
                springs.push(last);
                continue;
            }
            springs.push(Self::advance(last, a, b, dt));
            if (b.x - a.x).abs() <= Self::STILL_TOLERANCE && (b.y - a.y).abs() <= Self::STILL_TOLERANCE {
                continue;
            }
            match ends.last_mut() {
                Some(end) if *end >= a.t => *end = b.t,
                _ => {
                    starts.push(a.t);
                    ends.push(b.t);
                }
            }
        }
        Some(PointerPath { samples: samples.to_vec(), springs, move_starts: starts, move_ends: ends })
    }

    /// The path of `samples`, built at most once while it is in use (Swift `PointerPath.of`): the
    /// editor and an export ask for the same track every frame.
    pub fn of(samples: &[PointerSample]) -> Option<Arc<PointerPath>> {
        if samples.is_empty() {
            return None;
        }
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.iter().position(|p| p.samples == samples) {
            let path = cache.remove(hit);
            cache.insert(0, path.clone());
            return Some(path);
        }
        let path = Arc::new(PointerPath::new(samples)?);
        cache.insert(0, path.clone());
        cache.truncate(4);
        Some(path)
    }

    pub fn samples(&self) -> &[PointerSample] {
        &self.samples
    }

    /// The pointer as recorded: straight lines between samples.
    pub fn recorded(&self, t: f64) -> (f64, f64) {
        pointer_position(&self.samples, t).unwrap_or((self.samples[0].x, self.samples[0].y))
    }

    /// The recorded path through the spring (Cursor motion Smooth).
    pub fn smoothed(&self, t: f64) -> (f64, f64) {
        let (first, last) = (self.samples[0], self.samples[self.samples.len() - 1]);
        if t <= first.t {
            return (first.x, first.y);
        }
        let i = if t >= last.t { self.samples.len() - 1 } else { self.segment(t) };
        let a = self.samples[i];
        let b = self.samples.get(i + 1).copied().unwrap_or(a);
        let s = Self::advance(self.springs[i], a, b, t - a.t);
        (s.x, s.y)
    }

    /// The still stretch around `t`: since the last move ended, or the video began, until the
    /// next move starts. `None` while moving.
    pub fn still_stretch(&self, t: f64) -> Option<(f64, f64)> {
        let low = self.move_starts.partition_point(|s| *s <= t);
        let next = self.move_starts.get(low).copied().unwrap_or(f64::INFINITY);
        if low == 0 {
            return Some((0.0, next));
        }
        if t < self.move_ends[low - 1] {
            return None;
        }
        Some((self.move_ends[low - 1], next))
    }

    /// The sample that starts the straight line through `t`, for `first.t < t < last.t`.
    fn segment(&self, t: f64) -> usize {
        let (mut low, mut high) = (0, self.samples.len() - 1);
        while high - low > 1 {
            let mid = (low + high) / 2;
            if self.samples[mid].t <= t {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }

    /// The exact state `tau` seconds after `state`, while the target runs from `a` toward `b`.
    fn advance(state: Spring, a: PointerSample, b: PointerSample, tau: f64) -> Spring {
        let span = b.t - a.t;
        let (x, vx) = critical_spring::advance(state.x, state.vx, a.x, b.x, span, tau, SPRING_RATE);
        let (y, vy) = critical_spring::advance(state.y, state.vy, a.y, b.y, span, tau, SPRING_RATE);
        Spring { x, y, vx, vy }
    }
}

static CACHE: Mutex<Vec<Arc<PointerPath>>> = Mutex::new(Vec::new());
