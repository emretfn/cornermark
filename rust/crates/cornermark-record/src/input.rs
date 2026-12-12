//! Clicks and key presses while recording (Swift `InputSource.swift`, `InputCompositor.swift`):
//! the [`InputSource`] seam, the live source over the platform's tap or hooks, a scripted source
//! for tests and scripted instances, and the compositor that draws the marks into the frames.
//!
//! Times are seconds on the recording clock ([`crate::audio::clock_now`]), the clock the pictures
//! are stamped with. Positions are points of the filmed area, top-left origin.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cornermark_core::geometry::{Rect, Size};
use cornermark_core::input::{
    ClickEvent, ClickHighlight, InputCapture, InputOverlay, InputOverlayState, KeyEvent, KeyLabel, KeyLabelStyle, KeyModifiers,
    KeystrokeDisplay,
};
use cornermark_platform::input::{InputWatch, RawInput, RawKey, WatchError};
use cornermark_render::input::{InputFrame, InputInk, paint_input};

use crate::audio::clock_now;
use crate::source::{BgraFrame, Pixels, VideoFrame};

/// A click or a key press, stamped with its time on the recording clock.
#[derive(Clone, Debug, PartialEq)]
pub enum InputReading {
    Click(ClickEvent),
    Key(KeyEvent),
}

impl InputReading {
    pub fn t(&self) -> f64 {
        match self {
            InputReading::Click(c) => c.t,
            InputReading::Key(k) => k.t,
        }
    }

    fn shifted(mut self, seconds: f64) -> InputReading {
        match &mut self {
            InputReading::Click(c) => c.t += seconds,
            InputReading::Key(k) => k.t += seconds,
        }
        self
    }
}

/// Why clicks and keys are not watched (Swift `InputUnavailable`; `Display` = its description).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputUnavailable {
    NotPermitted,
    TapFailed,
}

impl std::fmt::Display for InputUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            InputUnavailable::NotPermitted => "notPermitted",
            InputUnavailable::TapFailed => "tapFailed",
        })
    }
}

/// Where readings go. Called on any thread until `stop` returns.
pub type InputSink = Arc<dyn Fn(InputReading) + Send + Sync>;

/// The seam between the recorder and whatever sees clicks and keys (Swift `InputSource`).
pub trait InputSource: Send {
    /// `area` is what the pictures show, in global points (y up).
    fn start(&mut self, area: Rect, deliver: InputSink) -> Result<(), InputUnavailable>;
    fn stop(&mut self);
    /// `"live"` or `"scripted"`, for the log.
    fn kind(&self) -> &'static str;
}

/// The real clicks and keys (Swift `LiveInputSource`). `start` never asks for Input Monitoring:
/// without it, it answers `NotPermitted` and creates nothing.
pub struct LiveInputSource {
    capture: InputCapture,
    watch: Option<InputWatch>,
}

impl LiveInputSource {
    pub fn new(capture: InputCapture) -> LiveInputSource {
        LiveInputSource { capture, watch: None }
    }

    /// One system event as a reading, or `None` when it is not kept: a key while secure input is
    /// on (a password field has the focus), a repeat from a held key, a key the mode leaves out,
    /// or a click outside the area (Swift `LiveInputSource.reading`).
    pub fn reading(raw: &RawInput, capture: &InputCapture, area: Rect, style: KeyLabelStyle, time: f64) -> Option<InputReading> {
        match raw {
            RawInput::Press { x, y } => {
                if !capture.clicks {
                    return None;
                }
                let (px, py) = (x - area.min_x(), area.max_y() - y);
                if px < 0.0 || py < 0.0 || px > area.width() || py > area.height() {
                    return None;
                }
                Some(InputReading::Click(ClickEvent { t: time, x: px, y: py }))
            }
            RawInput::Key(k) => {
                if capture.keys.is_none() || k.secure || k.repeat {
                    return None;
                }
                let special = match style {
                    KeyLabelStyle::Mac => u16::try_from(k.code).ok().and_then(KeyLabel::special_mac),
                    KeyLabelStyle::Windows => KeyLabel::special_windows(k.code),
                };
                let mut key = KeyLabel::make(special, &k.base, &k.typed, modifiers(k), style)?;
                if !capture.admits_key(key.is_command) {
                    return None;
                }
                key.t = time;
                Some(InputReading::Key(key))
            }
        }
    }
}

fn modifiers(k: &RawKey) -> KeyModifiers {
    let mut m = KeyModifiers::empty();
    for (on, flag) in [
        (k.control, KeyModifiers::CONTROL),
        (k.option, KeyModifiers::OPTION),
        (k.shift, KeyModifiers::SHIFT),
        (k.command, KeyModifiers::COMMAND),
    ] {
        if on {
            m = m | flag;
        }
    }
    m
}

impl InputSource for LiveInputSource {
    fn start(&mut self, area: Rect, deliver: InputSink) -> Result<(), InputUnavailable> {
        if self.capture.is_empty() {
            return Ok(());
        }
        let capture = self.capture;
        let handler = Arc::new(move |raw: RawInput| {
            if let Some(r) = LiveInputSource::reading(&raw, &capture, area, KeyLabelStyle::CURRENT, clock_now()) {
                deliver(r);
            }
        });
        match cornermark_platform::input::watch(capture.clicks, capture.keys.is_some(), handler) {
            Ok(w) => {
                self.watch = Some(w);
                Ok(())
            }
            Err(WatchError::NotPermitted) => Err(InputUnavailable::NotPermitted),
            Err(WatchError::Failed(e)) => {
                eprintln!("cornermark: recording input tap failed: {e}");
                Err(InputUnavailable::TapFailed)
            }
        }
    }

    fn stop(&mut self) {
        self.watch = None;
    }

    fn kind(&self) -> &'static str {
        "live"
    }
}

/// A click of a script, in fractions of the filmed area so it fits any size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScriptClick {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// Clicks and key presses on a timeline (Swift `InputScript`).
#[derive(Clone, Debug, PartialEq)]
pub struct InputScript {
    pub clicks: Vec<ScriptClick>,
    pub keys: Vec<KeyEvent>,
    /// The script starts over after this many seconds. Zero plays it once.
    pub period: f64,
}

impl InputScript {
    /// Swift `InputScript.tour`.
    pub fn tour() -> InputScript {
        let c = |t, x, y| ScriptClick { t, x, y };
        let k = |t, label: &str, is_command| KeyEvent { t, label: label.into(), is_command };
        InputScript {
            clicks: vec![c(0.3, 0.15, 0.20), c(1.9, 0.85, 0.20), c(3.5, 0.85, 0.80), c(5.1, 0.15, 0.80), c(6.7, 0.50, 0.50)],
            keys: vec![
                k(0.9, "\u{21E7}\u{2318}4", true),
                k(2.4, "h", false),
                k(2.55, "e", false),
                k(2.7, "l", false),
                k(2.85, "l", false),
                k(3.0, "o", false),
                k(4.6, "\u{2318}S", true),
            ],
            period: 7.0,
        }
    }

    /// Every event from `from` up to but not including `to` seconds, with clicks placed in `area`
    /// and the script repeated.
    pub fn events(&self, from: f64, to: f64, area: Size) -> Vec<InputReading> {
        let mut out = Vec::new();
        let laps = if self.period > 0.0 { (to / self.period).ceil().max(1.0) as usize } else { 1 };
        for lap in 0..laps {
            let shift = lap as f64 * self.period;
            for c in &self.clicks {
                let t = c.t + shift;
                if t >= from && t < to {
                    out.push(InputReading::Click(ClickEvent { t, x: c.x * area.width, y: c.y * area.height }));
                }
            }
            for k in &self.keys {
                let t = k.t + shift;
                if t >= from && t < to {
                    out.push(InputReading::Key(KeyEvent { t, ..k.clone() }));
                }
            }
        }
        out.sort_by(|a, b| a.t().total_cmp(&b.t()));
        out
    }
}

/// How a scripted source delivers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputPacing {
    /// Readings arrive as their moment passes, the script's zero at the clock's reading at `start`.
    Realtime,
    /// Every reading of the first `seconds` arrives from `start` itself, the script's zero at `origin`.
    Fixed { origin: f64, seconds: f64 },
}

/// Replays a script (Swift `ScriptedInputSource`), so a test never touches the real input.
pub struct ScriptedInputSource {
    script: InputScript,
    capture: InputCapture,
    pacing: InputPacing,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ScriptedInputSource {
    pub fn new(script: InputScript, capture: InputCapture, pacing: InputPacing) -> ScriptedInputSource {
        ScriptedInputSource { script, capture, pacing, running: Arc::new(AtomicBool::new(false)), thread: None }
    }
}

fn keeps(capture: &InputCapture, r: &InputReading) -> bool {
    match r {
        InputReading::Click(_) => capture.clicks,
        InputReading::Key(k) => capture.admits_key(k.is_command),
    }
}

impl InputSource for ScriptedInputSource {
    fn start(&mut self, area: Rect, deliver: InputSink) -> Result<(), InputUnavailable> {
        let capture = self.capture;
        match self.pacing {
            InputPacing::Fixed { origin, seconds } => {
                for r in self.script.events(0.0, seconds, area.size).into_iter().filter(|r| keeps(&capture, r)) {
                    deliver(r.shifted(origin));
                }
            }
            InputPacing::Realtime => {
                let (script, running) = (self.script.clone(), self.running.clone());
                running.store(true, Ordering::SeqCst);
                let origin = clock_now();
                self.thread = Some(std::thread::spawn(move || {
                    let mut played = 0.0;
                    while running.load(Ordering::SeqCst) {
                        let now = clock_now() - origin;
                        for r in script.events(played, now, area.size).into_iter().filter(|r| keeps(&capture, r)) {
                            deliver(r.shifted(origin));
                        }
                        played = now;
                        std::thread::sleep(Duration::from_millis(4));
                    }
                }));
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    fn kind(&self) -> &'static str {
        "scripted"
    }
}

/// The marks a video draws (Swift `InputMarks`), and the colours to draw them in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputMarks {
    pub clicks: ClickHighlight,
    pub keystrokes: KeystrokeDisplay,
    pub ink: InputInk,
}

impl InputMarks {
    pub fn is_visible(&self) -> bool {
        self.clicks.is_visible || self.keystrokes.is_visible
    }
}

/// Draws the marks into each frame (Swift `InputCompositor`). A live stream sends no picture while
/// the screen is still, so a mark would freeze there: after a gap, the last clean picture is
/// repeated for each missed slot in which the marks changed.
pub struct InputCompositor {
    marks: InputMarks,
    fps: u32,
    area: Size,
    last_clean: Option<VideoFrame>,
    last_shown: InputOverlayState,
    marked: u32,
    filled: u32,
}

impl InputCompositor {
    pub fn new(marks: InputMarks, fps: u32, area: Size) -> InputCompositor {
        InputCompositor { marks, fps: fps.max(1), area, last_clean: None, last_shown: InputOverlayState::default(), marked: 0, filled: 0 }
    }

    /// Pictures that carry marks so far, and how many of them filled a gap in the stream.
    pub fn counts(&self) -> (u32, u32) {
        (self.marked, self.filled)
    }

    /// Forgets the last clean picture, so a pause leaves no filled slots behind it.
    pub fn forget(&mut self) {
        self.last_clean = None;
    }

    pub fn pictures(&mut self, frame: VideoFrame, clicks: &[ClickEvent], keys: &[KeyEvent]) -> Vec<VideoFrame> {
        let mut out = Vec::new();
        let step = 1.0 / f64::from(self.fps);
        let now = frame.time_ns as f64 / 1e9;
        if let Some(last) = self.last_clean.clone() {
            let mut slot = last.time_ns as f64 / 1e9 + step;
            while slot < now - step / 2.0 {
                let state = self.state(clicks, keys, slot);
                if state != self.last_shown {
                    let pixels = self.draw(&state, &last.pixels);
                    out.push(VideoFrame { pixels, time_ns: (slot * 1e9).round() as i64 });
                    self.filled += 1;
                    self.last_shown = state;
                }
                slot += step;
            }
        }
        let state = self.state(clicks, keys, now);
        let pixels = self.draw(&state, &frame.pixels);
        out.push(VideoFrame { pixels, time_ns: frame.time_ns });
        self.last_shown = state;
        self.last_clean = Some(frame);
        out
    }

    fn state(&self, clicks: &[ClickEvent], keys: &[KeyEvent], t: f64) -> InputOverlayState {
        InputOverlay::state(clicks, keys, &self.marks.clicks, &self.marks.keystrokes, t)
    }

    fn draw(&mut self, state: &InputOverlayState, source: &Pixels) -> Pixels {
        if state.is_empty() {
            return source.clone();
        }
        let bgra = match source {
            Pixels::Bgra(b) => b.clone(),
            Pixels::Native(n) => n.to_bgra(),
        };
        let mut data = bgra.data.to_vec();
        let mut frame = InputFrame { data: &mut data, width: bgra.width, height: bgra.height, stride: bgra.stride, bgra: true };
        paint_input(&mut frame, state, self.area, &self.marks.clicks, &self.marks.keystrokes, &self.marks.ink);
        self.marked += 1;
        Pixels::Bgra(BgraFrame { width: bgra.width, height: bgra.height, stride: bgra.stride, data: data.into() })
    }
}

/// The clicks and keys a recording keeps, as they arrive (any thread), for the compositor and the report.
#[derive(Clone, Default)]
pub struct InputLog(Arc<Mutex<(Vec<ClickEvent>, Vec<KeyEvent>)>>);

impl InputLog {
    /// Only recent events can still show: a ring lasts under a second, a badge shows at most its last characters.
    pub const RECENT_CLICKS: usize = 32;
    pub const RECENT_KEYS: usize = 2 * KeystrokeDisplay::MAX_CHARACTERS;

    pub fn add(&self, r: InputReading) {
        let mut l = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match r {
            InputReading::Click(c) => l.0.push(c),
            InputReading::Key(k) => l.1.push(k),
        }
    }

    /// Everything so far.
    pub fn all(&self) -> (Vec<ClickEvent>, Vec<KeyEvent>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn recent(&self) -> (Vec<ClickEvent>, Vec<KeyEvent>) {
        let l = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let tail = |n: usize, len: usize| len.saturating_sub(n);
        (l.0[tail(Self::RECENT_CLICKS, l.0.len())..].to_vec(), l.1[tail(Self::RECENT_KEYS, l.1.len())..].to_vec())
    }
}
