//! Where the pointer is while a project records (Swift `PointerSource.swift`, `ScriptedPointer.swift`).
//! A project keeps the pointer out of its pictures and records it as a track of its own
//! ([`cornermark_core::project::PointerTrackBuilder`]), stamped on the same clock as the pictures.
//!
//! [`LivePointerSource`] polls the real pointer: reading a position needs no permission and shows no
//! prompt. Tests and isolated instances use [`ScriptedPointerSource`], which replays a
//! [`PointerScript`] and never touches the developer's mouse.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cornermark_core::geometry::{Point, Rect};

use crate::audio::clock_now;

/// One pointer position, in points of the filmed area with a top-left origin, stamped in seconds
/// on the recording clock (Swift `PointerReading`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerReading {
    pub time: f64,
    pub x: f64,
    pub y: f64,
}

/// Hears readings, on any thread, until `stop` returns.
pub type PointerSink = Arc<dyn Fn(PointerReading) + Send + Sync>;

/// The seam between the recorder and whatever knows where the pointer is (Swift `PointerSource`).
pub trait PointerSource: Send {
    /// `area` is what the pictures show, in global points (y up).
    fn start(&mut self, area: Rect, deliver: PointerSink);
    /// No reading reaches the sink after this returns.
    fn stop(&mut self);
    /// `"live"` or `"scripted"`, for the log.
    fn kind(&self) -> &'static str;
}

/// A global point (y up) as a point of `area` with a top-left origin (Swift `PointerGeometry.local`).
pub fn local(global: Point, area: &Rect) -> Point {
    Point::new(global.x - area.min_x(), area.max_y() - global.y)
}

/// Runs `tick(k)` every `1/rate` seconds on its own thread until stopped.
struct Ticker {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Ticker {
    fn start(rate: u32, mut tick: impl FnMut(u64) + Send + 'static) -> Ticker {
        let running = Arc::new(AtomicBool::new(true));
        let r = running.clone();
        let thread = std::thread::spawn(move || {
            let start = Instant::now();
            let mut k: u64 = 0;
            while r.load(Ordering::SeqCst) {
                tick(k);
                k += 1;
                let due = start + Duration::from_nanos(k * 1_000_000_000 / u64::from(rate.max(1)));
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
            }
        });
        Ticker { running, thread: Some(thread) }
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Reads the real pointer `rate` times a second (Swift `LivePointerSource`, 120 Hz).
pub struct LivePointerSource {
    rate: u32,
    ticker: Option<Ticker>,
}

impl LivePointerSource {
    pub fn new(rate: u32) -> LivePointerSource {
        LivePointerSource { rate, ticker: None }
    }
}

impl Default for LivePointerSource {
    fn default() -> LivePointerSource {
        LivePointerSource::new(120)
    }
}

impl PointerSource for LivePointerSource {
    fn start(&mut self, area: Rect, deliver: PointerSink) {
        self.ticker = Some(Ticker::start(self.rate, move |_| {
            if let Some((x, y)) = cornermark_platform::pointer_location() {
                let p = local(Point::new(x, y), &area);
                deliver(PointerReading { time: clock_now(), x: p.x, y: p.y });
            }
        }));
    }

    fn stop(&mut self) {
        if let Some(mut t) = self.ticker.take() {
            t.stop();
        }
    }

    fn kind(&self) -> &'static str {
        "live"
    }
}

impl Drop for LivePointerSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One stop of a scripted path, in fractions of the area from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// A pointer path in fractions of the filmed area, so it fits any size (Swift `PointerScript`).
#[derive(Clone, Debug, PartialEq)]
pub struct PointerScript {
    pub waypoints: Vec<Waypoint>,
    /// Starts over when the last waypoint passes. Otherwise the pointer stays there.
    pub loops: bool,
}

impl PointerScript {
    /// A lap around the area and back to the middle, one second a leg, with a rest at each corner.
    pub fn tour() -> PointerScript {
        let w = |t, x, y| Waypoint { t, x, y };
        PointerScript {
            waypoints: vec![
                w(0.0, 0.15, 0.20),
                w(0.6, 0.15, 0.20),
                w(1.6, 0.85, 0.20),
                w(2.2, 0.85, 0.20),
                w(3.2, 0.85, 0.80),
                w(3.8, 0.85, 0.80),
                w(4.8, 0.15, 0.80),
                w(5.4, 0.15, 0.80),
                w(6.4, 0.50, 0.50),
                w(7.0, 0.50, 0.50),
            ],
            loops: true,
        }
    }

    /// Each leg eases in and out, so the pointer starts and stops like a hand.
    pub fn position(&self, time: f64) -> Option<(f64, f64)> {
        let (first, last) = (self.waypoints.first()?, self.waypoints.last()?);
        let mut t = time.max(0.0);
        if self.loops && last.t > first.t {
            // Swift `truncatingRemainder`, which is Rust's `%` on floats.
            t = first.t + (t - first.t) % (last.t - first.t);
        }
        if t <= first.t {
            return Some((first.x, first.y));
        }
        if t >= last.t {
            return Some((last.x, last.y));
        }
        let Some(next) = self.waypoints.iter().position(|w| w.t > t) else { return Some((last.x, last.y)) };
        let (a, b) = (self.waypoints[next - 1], self.waypoints[next]);
        let f = (t - a.t) / (b.t - a.t);
        let e = f * f * (3.0 - 2.0 * f);
        Some((a.x + (b.x - a.x) * e, a.y + (b.y - a.y) * e))
    }
}

/// How a scripted pointer's readings arrive (Swift `ScriptedPointerSource.Pacing`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerPacing {
    /// `rate` readings a second for as long as the recording runs, the first stamped with the clock at `start`.
    Realtime,
    /// `count` readings arrive from `start` itself, exactly `1/rate` apart, the first stamped `origin`.
    Fixed { origin: f64, count: u32 },
}

/// Replays a [`PointerScript`] instead of reading the pointer (Swift `ScriptedPointerSource`).
pub struct ScriptedPointerSource {
    script: PointerScript,
    rate: u32,
    pacing: PointerPacing,
    ticker: Option<Ticker>,
}

impl ScriptedPointerSource {
    pub fn new(script: PointerScript, rate: u32, pacing: PointerPacing) -> ScriptedPointerSource {
        ScriptedPointerSource { script, rate, pacing, ticker: None }
    }

    /// The tour at 120 readings a second, in real time.
    pub fn tour() -> ScriptedPointerSource {
        ScriptedPointerSource::new(PointerScript::tour(), 120, PointerPacing::Realtime)
    }
}

fn reading(script: &PointerScript, rate: u32, area: &Rect, k: u64, origin: f64) -> Option<PointerReading> {
    let elapsed = k as f64 / f64::from(rate.max(1));
    let (x, y) = script.position(elapsed)?;
    Some(PointerReading { time: origin + elapsed, x: x * area.width(), y: y * area.height() })
}

impl PointerSource for ScriptedPointerSource {
    fn start(&mut self, area: Rect, deliver: PointerSink) {
        match self.pacing {
            PointerPacing::Fixed { origin, count } => {
                for k in 0..u64::from(count) {
                    if let Some(r) = reading(&self.script, self.rate, &area, k, origin) {
                        deliver(r);
                    }
                }
            }
            PointerPacing::Realtime => {
                let (script, rate, origin) = (self.script.clone(), self.rate, clock_now());
                self.ticker = Some(Ticker::start(rate, move |k| {
                    if let Some(r) = reading(&script, rate, &area, k, origin) {
                        deliver(r);
                    }
                }));
            }
        }
    }

    fn stop(&mut self) {
        if let Some(mut t) = self.ticker.take() {
            t.stop();
        }
    }

    fn kind(&self) -> &'static str {
        "scripted"
    }
}

impl Drop for ScriptedPointerSource {
    fn drop(&mut self) {
        self.stop();
    }
}
