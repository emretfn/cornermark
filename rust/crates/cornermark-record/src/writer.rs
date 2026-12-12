//! Frames on the source's clock into one encoded file (Swift `RecordingWriter`): the first frame
//! becomes time 0, a frame not later than the last is dropped, a live source that outruns the
//! encoder loses frames while an offline one waits, and a pause leaves its time out of the video.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::RecordingError;
use crate::encoder::{Encoders, VideoEncoder, VideoSettings};
use crate::options::{FrameFormat, bit_rate};
use crate::source::VideoFrame;

/// A stretch of the source clock a pause kept out of the video, in seconds after the first frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordingPause {
    pub from: f64,
    pub to: f64,
}

impl RecordingPause {
    /// A source time as a video time; a time inside a pause has none (Swift `RecordingPause.videoTime`).
    pub fn video_time(t: f64, pauses: &[RecordingPause]) -> Option<f64> {
        let mut shift = 0.0;
        for p in pauses {
            if t >= p.to {
                shift += p.to - p.from;
            } else if t > p.from {
                return None;
            }
        }
        Some(t - shift)
    }
}

/// What a finished file holds (Swift `RecordingReport`, the video part).
#[derive(Clone, Debug, PartialEq)]
pub struct WriterReport {
    pub path: PathBuf,
    pub format: FrameFormat,
    pub frames_written: usize,
    /// Slots at the target rate between the first and last frame that no frame filled.
    pub frames_dropped: usize,
    /// Seconds from the first to the last frame.
    pub duration: f64,
    pub file_bytes: u64,
    pub bit_rate: u64,
    /// The first frame's time on the source clock, in seconds.
    pub first_frame_time: f64,
    pub pauses: Vec<RecordingPause>,
}

impl WriterReport {
    pub fn drop_rate(&self) -> f64 {
        let total = self.frames_written + self.frames_dropped;
        if total == 0 { 0.0 } else { self.frames_dropped as f64 / total as f64 }
    }
}

struct State {
    encoder: Option<Box<dyn VideoEncoder>>,
    origin: Option<i64>,
    last: i64,
    written: usize,
    finished: bool,
    paused: bool,
    resuming: bool,
    /// Source time pauses removed so far.
    removed: i64,
    pauses: Vec<RecordingPause>,
}

/// How source times land on the video's timeline so far (Swift `RecordingWriter.Mapping`). Sound
/// recorded beside the video follows it, so a pause leaves the same stretch out of both. Seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapping {
    /// The first frame's time on the source clock.
    pub origin: Option<f64>,
    pub pauses: Vec<RecordingPause>,
    /// The source time, after the first frame, up to which no later pause can change the answer.
    pub settled: f64,
    pub paused: bool,
}

pub struct RecordingWriter {
    state: Mutex<State>,
    path: PathBuf,
    real_time: bool,
    pub format: FrameFormat,
    pub bit_rate: u64,
}

/// How long an offline source waits for the encoder before a frame is given up (Swift: 10 000 × 1 ms).
const OFFLINE_WAIT: Duration = Duration::from_secs(10);

fn secs(ns: i64) -> f64 {
    ns as f64 / 1e9
}

impl RecordingWriter {
    pub fn create(
        encoders: &dyn Encoders,
        path: &Path,
        format: FrameFormat,
        real_time: bool,
        bits_per_pixel: f64,
    ) -> Result<RecordingWriter, RecordingError> {
        let rate = bit_rate(format, bits_per_pixel);
        let settings = VideoSettings {
            width: format.width,
            height: format.height,
            fps: format.fps,
            bit_rate: rate,
            real_time,
            // A recording cut off by a crash stays readable up to its last second (Swift).
            fragment_seconds: Some(1.0),
        };
        let encoder = encoders.open(path, &settings)?;
        Ok(RecordingWriter {
            state: Mutex::new(State {
                encoder: Some(encoder),
                origin: None,
                last: 0,
                written: 0,
                finished: false,
                paused: false,
                resuming: false,
                removed: 0,
                pauses: Vec::new(),
            }),
            path: path.to_path_buf(),
            real_time,
            format,
            bit_rate: rate,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Appends one frame, or drops it (see the module notes).
    pub fn append(&self, frame: &VideoFrame) {
        let frame_ns = self.format.frame_ns();
        let mut s = self.lock();
        if s.finished || s.paused {
            return;
        }
        let origin = *s.origin.get_or_insert(frame.time_ns);
        let raw = frame.time_ns - origin;
        if s.resuming && s.written > 0 {
            // The first frame after a pause follows the last one before it by one frame.
            let next = s.last + frame_ns;
            let gap = raw - s.removed - next;
            if gap > 0 {
                let from = secs(next + s.removed);
                s.pauses.push(RecordingPause { from, to: secs(raw) });
                s.removed += gap;
            }
        }
        s.resuming = false;
        let pts = raw - s.removed;
        if s.written > 0 && pts <= s.last {
            return;
        }
        let waited = std::time::Instant::now();
        while !self.real_time && !s.encoder.as_ref().is_some_and(|e| e.is_ready()) && waited.elapsed() < OFFLINE_WAIT {
            drop(s);
            std::thread::sleep(Duration::from_millis(1));
            s = self.lock();
            if s.finished {
                return;
            }
        }
        let Some(encoder) = s.encoder.as_mut() else { return };
        if !encoder.is_ready() {
            return;
        }
        if encoder.append(&frame.pixels, pts).is_ok() {
            s.last = pts;
            s.written += 1;
        }
    }

    /// Frames stop reaching the file until `resume`; the time between is left out.
    pub fn pause(&self) {
        self.lock().paused = true;
    }

    pub fn resume(&self) {
        let mut s = self.lock();
        s.paused = false;
        s.resuming = true;
    }

    pub fn is_paused(&self) -> bool {
        self.lock().paused
    }

    /// How source times land on the video's timeline so far.
    pub fn mapping(&self) -> Mapping {
        let s = self.lock();
        let settled = if s.written == 0 { 0.0 } else { secs(s.last) + secs(s.removed) + 1.0 / f64::from(self.format.fps) };
        Mapping { origin: s.origin.map(secs), pauses: s.pauses.clone(), settled, paused: s.paused }
    }

    /// The length of the video so far, which a pause does not grow.
    pub fn seconds(&self) -> f64 {
        let s = self.lock();
        if s.written == 0 { 0.0 } else { secs(s.last) + 1.0 / f64::from(self.format.fps) }
    }

    pub fn finish(&self) -> Result<WriterReport, RecordingError> {
        let (encoder, count, last, first, pauses) = {
            let mut s = self.lock();
            s.finished = true;
            (s.encoder.take(), s.written, s.last, s.origin.map_or(0.0, secs), s.pauses.clone())
        };
        let Some(encoder) = encoder else { return Err(RecordingError::NoFrames) };
        if count == 0 {
            encoder.cancel();
            let _ = std::fs::remove_file(&self.path);
            return Err(RecordingError::NoFrames);
        }
        encoder.finish(last + self.format.frame_ns()).map_err(RecordingError::Writer)?;
        let last_s = secs(last);
        let slots = (last_s * f64::from(self.format.fps)).round() as usize + 1;
        Ok(WriterReport {
            path: self.path.clone(),
            format: self.format,
            frames_written: count,
            frames_dropped: slots.saturating_sub(count),
            duration: last_s,
            file_bytes: std::fs::metadata(&self.path).map_or(0, |m| m.len()),
            bit_rate: self.bit_rate,
            first_frame_time: first,
            pauses,
        })
    }

    /// Stops and deletes the file.
    pub fn cancel(&self) {
        let encoder = {
            let mut s = self.lock();
            s.finished = true;
            s.encoder.take()
        };
        if let Some(encoder) = encoder {
            encoder.cancel();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}
