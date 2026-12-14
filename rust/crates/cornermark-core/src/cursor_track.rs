//! Where the pointer is and how much of it shows at a moment of the source video (Swift
//! `CursorTrack.swift`, `PointerPath`, `CriticalSpring`), from the recorded track and the viewer's
//! choices. Every answer is a closed form of the track and the time, so the preview and the export
//! agree at any frame rate.

use std::sync::{Arc, Mutex};

use crate::input::{ClickEvent, KeyEvent};
use crate::project::{CursorMotion, CursorSettings, CursorStyle, PointerSample, RecordingProject, pointer_position};

/// The pointer's look at one instant (Swift `CursorFrame`), in points of the recorded area, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub style: CursorStyle,
    /// Above 0: a pointer faded all the way out is no pointer.
    pub opacity: f64,
}

/// A critically damped spring that follows a target moving in a straight line (Swift `CriticalSpring`).
pub struct CriticalSpring;

impl CriticalSpring {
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

/// Swift `CursorTrack`.
pub struct CursorTrack;

impl CursorTrack {
    /// The spring's natural frequency in radians a second (lag ≈ 2 / rate s on a moving pointer).
    pub const SPRING_RATE: f64 = 14.0;
    /// How long a still pointer stays before Hide when not moving fades it out.
    pub const IDLE_DELAY: f64 = 1.5;
    pub const IDLE_FADE: f64 = 0.3;
    pub const TYPING_FADE: f64 = 0.15;
    pub const RETURN_FADE: f64 = 0.15;
    /// A press is a fixed shape from the click (the recording has no mouse-up time).
    pub const PRESS_DEPTH: f64 = 0.8;
    pub const PRESS_DOWN: f64 = 0.05;
    pub const PRESS_RELEASE: f64 = 0.18;
    pub const PRESS_LENGTH: f64 = Self::PRESS_DOWN + Self::PRESS_RELEASE;

    /// The pointer at source time `t`, `None` when hidden or faded out.
    pub fn frame(project: &RecordingProject, t: f64) -> Option<CursorFrame> {
        let settings = &project.edits.cursor;
        if !settings.is_visible {
            return None;
        }
        let path = PointerPath::of(&project.events.pointer)?;
        let opacity = visibility(&path, &project.events.keys, settings, t);
        if opacity <= 0.0 {
            return None;
        }
        let (x, y) = if settings.motion == CursorMotion::Smooth { path.smoothed(t) } else { path.recorded(t) };
        let (lo, hi) = CursorSettings::SCALE_RANGE;
        let mut scale = settings.scale.clamp(lo, hi);
        if settings.presses_on_click {
            scale *= press(&project.events.clicks, t);
        }
        Some(CursorFrame { x, y, scale, style: settings.style, opacity })
    }

    /// Where a click's ring centres: on the drawn pointer, so under Smooth it meets the pressed
    /// pointer instead of leading it.
    pub fn anchor(click: &ClickEvent, project: &RecordingProject) -> (f64, f64) {
        match PointerPath::of(&project.events.pointer) {
            None => (click.x, click.y),
            Some(path) if project.edits.cursor.motion == CursorMotion::Smooth => path.smoothed(click.t),
            Some(path) => path.recorded(click.t),
        }
    }
}

/// The index of the first click at or after `from` (clicks sorted by time).
pub fn first_click_index(clicks: &[ClickEvent], from: f64) -> usize {
    clicks.partition_point(|c| c.t < from)
}

fn ease(x: f64) -> f64 {
    let u = x.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

fn press(clicks: &[ClickEvent], t: f64) -> f64 {
    let (depth, down, release) = (CursorTrack::PRESS_DEPTH, CursorTrack::PRESS_DOWN, CursorTrack::PRESS_RELEASE);
    let mut factor: f64 = 1.0;
    for click in &clicks[first_click_index(clicks, t - CursorTrack::PRESS_LENGTH)..] {
        let age = t - click.t;
        if age < 0.0 {
            break;
        }
        let f = if age < down { 1.0 - (1.0 - depth) * ease(age / down) } else { depth + (1.0 - depth) * ease((age - down) / release) };
        factor = factor.min(f);
    }
    factor
}

/// 1 shows the pointer in full, 0 hides it. Each hiding option fades out after its trigger and
/// fades back in just before the pointer's next move.
fn visibility(path: &PointerPath, keys: &[KeyEvent], settings: &CursorSettings, t: f64) -> f64 {
    if !(settings.hides_when_idle || settings.hides_when_typing) {
        return 1.0;
    }
    let Some((since, until)) = path.still_stretch(t) else { return 1.0 };
    let back = 1.0 - ease((until - t) / CursorTrack::RETURN_FADE);
    let mut opacity: f64 = 1.0;
    if settings.hides_when_idle {
        opacity = opacity.min((1.0 - ease((t - since - CursorTrack::IDLE_DELAY) / CursorTrack::IDLE_FADE)).max(back));
    }
    if settings.hides_when_typing
        && let Some(typed) = first_typing(keys, since, t)
    {
        opacity = opacity.min((1.0 - ease((t - typed) / CursorTrack::TYPING_FADE)).max(back));
    }
    opacity
}

/// The first key press without Command or Control in `from..=to`.
fn first_typing(keys: &[KeyEvent], from: f64, to: f64) -> Option<f64> {
    for key in &keys[keys.partition_point(|k| k.t < from)..] {
        if key.t > to {
            return None;
        }
        if !key.is_command {
            return Some(key.t);
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
}

/// A recorded pointer track read for drawing (Swift `PointerPath`): straight lines between
/// samples, the spring's state at every sample, and the stretches in which the pointer moved.
/// Built once per track and shared ([`PointerPath::of`]).
#[derive(Debug)]
pub struct PointerPath {
    samples: Vec<PointerSample>,
    springs: Vec<Spring>,
    move_starts: Vec<f64>,
    move_ends: Vec<f64>,
}

impl PointerPath {
    /// Two samples this close are the same still pointer.
    pub const STILL_TOLERANCE: f64 = 0.001;

    pub fn new(samples: &[PointerSample]) -> Option<PointerPath> {
        let first = *samples.first()?;
        let mut springs = Vec::with_capacity(samples.len());
        springs.push(Spring { x: first.x, y: first.y, vx: 0.0, vy: 0.0 });
        let (mut starts, mut ends): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
        for pair in samples.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let dt = b.t - a.t;
            let last = *springs.last().expect("a spring");
            if dt <= 0.0 {
                springs.push(last);
                continue;
            }
            springs.push(advance(last, &a, &b, dt));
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

    pub fn recorded(&self, t: f64) -> (f64, f64) {
        pointer_position(&self.samples, t).unwrap_or((self.samples[0].x, self.samples[0].y))
    }

    pub fn smoothed(&self, t: f64) -> (f64, f64) {
        let (first, last) = (self.samples[0], self.samples[self.samples.len() - 1]);
        if t <= first.t {
            return (first.x, first.y);
        }
        let i = if t >= last.t { self.samples.len() - 1 } else { self.segment(t) };
        let a = self.samples[i];
        let b = self.samples.get(i + 1).copied().unwrap_or(a);
        let s = advance(self.springs[i], &a, &b, t - a.t);
        (s.x, s.y)
    }

    /// The still stretch around `t` (since the last move ended, or 0, until the next move starts);
    /// `None` while moving.
    pub fn still_stretch(&self, t: f64) -> Option<(f64, f64)> {
        let low = self.move_starts.partition_point(|&s| s <= t);
        let next = self.move_starts.get(low).copied().unwrap_or(f64::INFINITY);
        if low == 0 {
            return Some((0.0, next));
        }
        if t < self.move_ends[low - 1] {
            return None;
        }
        Some((self.move_ends[low - 1], next))
    }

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

    /// The path of `samples`, built at most once while it is in use (the last four tracks asked
    /// for are kept), since the editor and an export draw the same track every frame.
    pub fn of(samples: &[PointerSample]) -> Option<Arc<PointerPath>> {
        if samples.is_empty() {
            return None;
        }
        static RECENT: Mutex<Vec<Arc<PointerPath>>> = Mutex::new(Vec::new());
        let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = recent.iter().position(|p| p.samples == samples) {
            let path = recent.remove(hit);
            recent.insert(0, path.clone());
            return Some(path);
        }
        let path = Arc::new(PointerPath::new(samples)?);
        recent.insert(0, path.clone());
        recent.truncate(4);
        Some(path)
    }
}

/// The exact state `tau` seconds after `state` while the target runs from `a` toward `b`.
fn advance(state: Spring, a: &PointerSample, b: &PointerSample, tau: f64) -> Spring {
    let (w, span) = (CursorTrack::SPRING_RATE, b.t - a.t);
    let (x, vx) = CriticalSpring::advance(state.x, state.vx, a.x, b.x, span, tau, w);
    let (y, vy) = CriticalSpring::advance(state.y, state.vy, a.y, b.y, span, tau, w);
    Spring { x, y, vx, vy }
}
