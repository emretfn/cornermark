//! One sound track written beside the video, on the video's timeline (Swift `AudioTrackWriter`,
//! `AudioPlacement`, `Resampler`).
//!
//! Chunks wait until the video's timeline is settled for their moment, so a pause that starts
//! after they arrive still leaves them out. The track has no holes: silence fills a gap, and sound
//! that would overlap what is written is dropped, so every later sample stays where the clock put
//! it. Every track is 48 kHz; a device at another rate (or one that changes rate mid-recording, as
//! a Bluetooth headset does) is resampled.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_platform::audio::AudioSettings;

use crate::RecordingError;
use crate::audio::AudioChunk;
use crate::encoder::{AudioEncoder, Encoders};
use crate::writer::{Mapping, RecordingPause};

/// Which sound a track holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TrackKind {
    /// The Microphone track.
    Microphone,
    /// The System audio track.
    System,
}

impl TrackKind {
    /// Swift's raw value, for the log.
    pub fn name(self) -> &'static str {
        match self {
            TrackKind::Microphone => "microphone",
            TrackKind::System => "system",
        }
    }
}

/// What one sound track holds once it is finished (Swift `AudioTrackReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrackReport {
    pub kind: TrackKind,
    pub path: PathBuf,
    pub rate: f64,
    pub channels: usize,
    /// Samples per channel in the file, padded with silence to the video's length.
    pub frames: usize,
    /// Silence put where the source sent nothing, in seconds.
    pub filled: f64,
}

impl AudioTrackReport {
    pub fn duration(&self) -> f64 {
        if self.rate > 0.0 { self.frames as f64 / self.rate } else { 0.0 }
    }
}

/// Where some samples of a chunk land in the video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// The first sample of the chunk this piece holds, and how many.
    pub offset: usize,
    pub count: usize,
    /// The video time of its first sample.
    pub video_time: f64,
}

/// The pieces of a chunk of `frames` samples starting `start` seconds after the first frame, up to
/// `until` seconds, and how many of its samples that used up (Swift `AudioPlacement.place`).
/// Samples before the first frame or inside a pause are used up and land nowhere.
pub fn place(start: f64, frames: usize, rate: f64, pauses: &[RecordingPause], until: f64) -> (Vec<Piece>, usize) {
    let end = start + frames as f64 / rate;
    let stop = end.min(until);
    if stop <= start {
        return (Vec::new(), 0);
    }
    let used = frames.min(((stop - start) * rate).round().max(0.0) as usize);
    let mut pieces = Vec::new();
    let (mut from, mut shift) = (0.0f64, 0.0f64);
    let last = RecordingPause { from: f64::INFINITY, to: f64::INFINITY };
    for gap in pauses.iter().chain(std::iter::once(&last)) {
        let (a, b) = (from.max(start), gap.from.min(stop));
        if b > a {
            let first = ((a - start) * rate).round().max(0.0) as usize;
            let upto = used.min(((b - start) * rate).round().max(0.0) as usize);
            if upto > first {
                pieces.push(Piece { offset: first, count: upto - first, video_time: start + first as f64 / rate - shift });
            }
        }
        if gap.from == f64::INFINITY {
            break;
        }
        shift += gap.to - gap.from;
        from = gap.to;
    }
    (pieces, used)
}

/// Changes the rate of planar float sound with a windowed-sinc filter that keeps its state between
/// calls, so consecutive pieces join without a click (Swift uses `AVAudioConverter` at its best
/// quality; this is the portable equivalent).
pub struct Resampler {
    /// Input samples per output sample.
    step: f64,
    cutoff: f64,
    half: usize,
    table: Vec<f32>,
    history: Vec<Vec<f32>>,
    /// The input index of `history[*][0]`.
    base: i64,
    /// Input samples received.
    received: i64,
    /// Output samples made.
    made: i64,
}

const PHASES: usize = 512;
const ZEROS: usize = 24;

impl Resampler {
    pub fn new(from: f64, to: f64, channels: usize) -> Option<Resampler> {
        if !(from > 0.0 && to > 0.0 && channels > 0) {
            return None;
        }
        let ratio = to / from;
        let cutoff = ratio.min(1.0) * 0.97;
        let half = (ZEROS as f64 / cutoff).ceil() as usize;
        // The kernel h(d) for d in [0, half], sampled PHASES times per input sample.
        let n = half * PHASES + 2;
        let table = (0..n)
            .map(|i| {
                let d = i as f64 / PHASES as f64;
                let x = d * cutoff;
                let sinc = if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                // Blackman window over [-half, half].
                let w = if d >= half as f64 {
                    0.0
                } else {
                    let p = std::f64::consts::PI * (d / half as f64 + 1.0);
                    0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos()
                };
                (cutoff * sinc * w) as f32
            })
            .collect();
        Some(Resampler {
            step: from / to,
            cutoff,
            half,
            table,
            history: vec![Vec::new(); channels],
            base: 0,
            received: 0,
            made: 0,
        })
    }

    fn kernel(&self, d: f64) -> f32 {
        let d = d.abs() * PHASES as f64;
        let i = d as usize;
        if i + 1 >= self.table.len() {
            return 0.0;
        }
        let f = (d - i as f64) as f32;
        self.table[i] * (1.0 - f) + self.table[i + 1] * f
    }

    /// `planar` at the new rate, as far as the filter has got. `last` also gives what it still
    /// holds, and ends its use.
    pub fn convert(&mut self, planar: &[Vec<f32>], last: bool) -> Vec<Vec<f32>> {
        let channels = self.history.len();
        let n = planar.first().map_or(0, Vec::len);
        if n > 0 {
            for c in 0..channels {
                let source = &planar[c.min(planar.len() - 1)];
                self.history[c].extend_from_slice(&source[..n]);
            }
        }
        self.received += n as i64;
        let half = self.half as i64;
        let mut out = vec![Vec::new(); channels];
        let total = if last { (self.received as f64 / self.step).ceil() as i64 } else { i64::MAX };
        loop {
            let pos = self.made as f64 * self.step;
            if self.made >= total {
                break;
            }
            let centre = pos.floor() as i64;
            if !last && centre + half >= self.received {
                break;
            }
            for (c, channel) in out.iter_mut().enumerate() {
                let h = &self.history[c];
                let mut sum = 0.0f32;
                for k in (centre - half + 1)..=(centre + half) {
                    let at = k - self.base;
                    if at < 0 || at as usize >= h.len() {
                        continue;
                    }
                    sum += h[at as usize] * self.kernel(pos - k as f64);
                }
                channel.push(sum);
            }
            self.made += 1;
        }
        // Keep only what the next outputs still reach.
        let keep_from = ((self.made as f64 * self.step).floor() as i64 - half).max(self.base);
        let drop = (keep_from - self.base).max(0) as usize;
        if drop > 0 {
            for h in &mut self.history {
                h.drain(..drop.min(h.len()));
            }
            self.base += drop as i64;
        }
        let _ = self.cutoff;
        out
    }
}

/// Sound that follows on at one source rate, through one resampler (Swift `Run`).
struct Run {
    rate: f64,
    resampler: Option<Resampler>,
    /// The track sample its first sample landed on.
    start: i64,
    /// Source samples given to it so far.
    consumed: i64,
}

impl Run {
    /// Where its next source sample lands on the track.
    fn cursor(&self, track_rate: f64) -> i64 {
        self.start + (self.consumed as f64 * track_rate / self.rate).round() as i64
    }
}

struct State {
    pending: Vec<AudioChunk>,
    encoder: Option<Box<dyn AudioEncoder>>,
    channels: usize,
    run: Option<Run>,
    written: i64,
    filled: i64,
    finished: bool,
    failure: Option<String>,
}

/// Writes one sound track as AAC in an M4A file (Swift `AudioTrackWriter`).
pub struct AudioTrackWriter {
    pub kind: TrackKind,
    path: PathBuf,
    mono: bool,
    real_time: bool,
    encoders: Arc<dyn Encoders>,
    mapping: Arc<dyn Fn() -> Mapping + Send + Sync>,
    state: Mutex<State>,
}

impl AudioTrackWriter {
    /// A difference this small between where a chunk belongs and where the track has got to is
    /// clock jitter, not a gap.
    pub const TOLERANCE: f64 = 0.002;
    /// Every track is written at this rate.
    pub const RATE: f64 = 48_000.0;

    pub fn new(
        kind: TrackKind,
        path: &Path,
        mono: bool,
        real_time: bool,
        encoders: Arc<dyn Encoders>,
        mapping: Arc<dyn Fn() -> Mapping + Send + Sync>,
    ) -> AudioTrackWriter {
        let _ = std::fs::remove_file(path);
        AudioTrackWriter {
            kind,
            path: path.to_path_buf(),
            mono,
            real_time,
            encoders,
            mapping,
            state: Mutex::new(State {
                pending: Vec::new(),
                encoder: None,
                channels: 0,
                run: None,
                written: 0,
                filled: 0,
                finished: false,
                failure: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn append(&self, chunk: AudioChunk) {
        let mut s = self.lock();
        if s.finished || chunk.frames() == 0 {
            return;
        }
        s.pending.push(chunk);
        let map = (self.mapping)();
        self.flush(&mut s, &map, None);
    }

    /// Writes what is left up to `video_end` seconds, pads the track with silence to that length,
    /// and closes the file. `None` when no sound ever arrived, so there is no file.
    pub fn finish(&self, video_end: f64) -> Result<Option<AudioTrackReport>, RecordingError> {
        let mut s = self.lock();
        let mut map = (self.mapping)();
        map.settled = f64::INFINITY;
        map.paused = false;
        self.flush(&mut s, &map, Some(video_end));
        if s.encoder.is_some() {
            let last = (video_end * Self::RATE).round() as i64;
            self.end_run(&mut s, Some(last));
            self.pad(&mut s, last);
        }
        s.finished = true;
        let Some(encoder) = s.encoder.take() else {
            return match s.failure.clone() {
                Some(f) => Err(RecordingError::Writer(f)),
                None => Ok(None),
            };
        };
        if let Some(f) = s.failure.clone() {
            encoder.cancel();
            return Err(RecordingError::Writer(f));
        }
        encoder.finish().map_err(RecordingError::Writer)?;
        Ok(Some(AudioTrackReport {
            kind: self.kind,
            path: self.path.clone(),
            rate: Self::RATE,
            channels: s.channels,
            frames: s.written as usize,
            filled: s.filled as f64 / Self::RATE,
        }))
    }

    pub fn cancel(&self) {
        let encoder = {
            let mut s = self.lock();
            s.finished = true;
            s.encoder.take()
        };
        if let Some(e) = encoder {
            e.cancel();
        }
        let _ = std::fs::remove_file(&self.path);
    }

    fn flush(&self, s: &mut State, map: &Mapping, end: Option<f64>) {
        let Some(origin) = map.origin else { return };
        let until = if map.paused { f64::INFINITY } else { map.settled };
        let mut keep = Vec::new();
        for chunk in std::mem::take(&mut s.pending) {
            let start = chunk.time - origin;
            let (pieces, used) = place(start, chunk.frames(), chunk.rate, &map.pauses, until);
            // While paused, everything after the settled end lies inside the pause and is never written.
            let pieces: Vec<Piece> = if map.paused {
                pieces.into_iter().filter_map(|p| trimmed(p, map.settled - start, chunk.rate)).collect()
            } else {
                pieces
            };
            for piece in &pieces {
                self.write(s, &chunk, piece, end);
            }
            if used < chunk.frames() && !map.paused {
                keep.push(AudioChunk {
                    time: chunk.time + used as f64 / chunk.rate,
                    rate: chunk.rate,
                    channels: chunk.channels.iter().map(|c| c[used..].to_vec()).collect(),
                });
            }
        }
        s.pending = keep;
    }

    fn write(&self, s: &mut State, chunk: &AudioChunk, piece: &Piece, end: Option<f64>) {
        if !self.prepare(s, chunk.channels.len()) {
            return;
        }
        let rate = Self::RATE;
        let limit = end.map(|e| (e * rate).round() as i64);
        if s.run.as_ref().map(|r| r.rate) != Some(chunk.rate) {
            self.end_run(s, limit);
            let resampler = if chunk.rate == rate { None } else { Resampler::new(chunk.rate, rate, s.channels) };
            if chunk.rate != rate && resampler.is_none() {
                s.failure = Some(format!("sound at {} Hz cannot be resampled", chunk.rate));
                return;
            }
            s.run = Some(Run { rate: chunk.rate, resampler, start: s.written, consumed: 0 });
        }
        let Some(cursor) = s.run.as_ref().map(|r| r.cursor(rate)) else { return };
        let to_source = chunk.rate / rate;
        let mut at = (piece.video_time * rate).round() as i64;
        let (mut offset, mut count) = (piece.offset, piece.count);
        if (at - cursor).abs() <= (Self::TOLERANCE * rate) as i64 {
            at = cursor;
        }
        if let Some(limit) = limit
            && at >= limit
        {
            return;
        }
        if at > cursor {
            s.filled += at - cursor;
            let n = ((at - cursor) as f64 * to_source).round() as usize;
            let silence = vec![vec![0.0f32; n]; s.channels];
            self.feed(s, &silence, limit);
        }
        if at < cursor {
            let skip = ((cursor - at) as f64 * to_source).round() as usize;
            if skip >= count {
                return;
            }
            offset += skip;
            count -= skip;
        }
        if let (Some(limit), Some(run)) = (limit, s.run.as_ref()) {
            let room = ((limit - run.cursor(rate)) as f64 * to_source).round();
            count = count.min(room.max(0.0) as usize);
        }
        if count == 0 {
            return;
        }
        let mixed = self.mix(s.channels, &chunk.channels, offset, count);
        self.feed(s, &mixed, limit);
    }

    /// The track's channels of `count` samples from `offset`: every source channel mixed into one,
    /// or each kept, the last repeated when the source has fewer.
    fn mix(&self, channels: usize, source: &[Vec<f32>], offset: usize, count: usize) -> Vec<Vec<f32>> {
        if !self.mono {
            return (0..channels).map(|c| source[c.min(source.len() - 1)][offset..offset + count].to_vec()).collect();
        }
        let mut sum = vec![0.0f32; count];
        for c in source {
            for (i, s) in sum.iter_mut().enumerate() {
                *s += c[offset + i];
            }
        }
        let scale = 1.0 / source.len() as f32;
        vec![sum.into_iter().map(|v| v * scale).collect()]
    }

    /// Source samples through the current run's resampler onto the end of the track.
    fn feed(&self, s: &mut State, planar: &[Vec<f32>], limit: Option<i64>) {
        let n = planar.first().map_or(0, Vec::len);
        let Some(run) = s.run.as_mut() else { return };
        if n == 0 {
            return;
        }
        run.consumed += n as i64;
        let out = match run.resampler.as_mut() {
            Some(r) => r.convert(planar, false),
            None => planar.to_vec(),
        };
        self.encode_planar(s, &out, limit);
    }

    /// Writes what the resampler still holds and ends the run.
    fn end_run(&self, s: &mut State, limit: Option<i64>) {
        if let Some(mut run) = s.run.take()
            && let Some(r) = run.resampler.as_mut()
        {
            let rest = r.convert(&[], true);
            self.encode_planar(s, &rest, limit);
        }
    }

    fn encode_planar(&self, s: &mut State, planar: &[Vec<f32>], limit: Option<i64>) {
        let mut frames = planar.first().map_or(0, Vec::len) as i64;
        if let Some(limit) = limit {
            frames = frames.min(limit - s.written);
        }
        if frames <= 0 {
            return;
        }
        let channels = s.channels;
        let frames = frames as usize;
        let mut samples = vec![0.0f32; frames * channels];
        for c in 0..channels {
            let channel = &planar[c.min(planar.len() - 1)];
            for i in 0..frames {
                samples[i * channels + c] = channel[i];
            }
        }
        self.encode(s, &samples, frames);
    }

    fn pad(&self, s: &mut State, frame: i64) {
        let mut left = frame - s.written;
        if left <= 0 || s.channels == 0 {
            return;
        }
        s.filled += left;
        while left > 0 {
            let n = left.min(4096) as usize;
            let silence = vec![0.0f32; n * s.channels];
            self.encode(s, &silence, n);
            left -= n as i64;
        }
    }

    /// Opens the file on the first sound.
    fn prepare(&self, s: &mut State, source_channels: usize) -> bool {
        if s.encoder.is_some() {
            return true;
        }
        if s.failure.is_some() {
            return false;
        }
        let channels = if self.mono { 1 } else { source_channels.clamp(1, 2) };
        let settings = AudioSettings {
            rate: Self::RATE as u32,
            channels: channels as u32,
            bit_rate: if channels == 1 { 96_000 } else { 160_000 },
            real_time: self.real_time,
            // Like the video, a fragment closes every second so a crash leaves a readable track.
            fragment_seconds: Some(1.0),
        };
        match self.encoders.open_audio(&self.path, &settings) {
            Ok(e) => {
                s.encoder = Some(e);
                s.channels = channels;
                true
            }
            Err(e) => {
                s.failure = Some(e.to_string());
                false
            }
        }
    }

    fn encode(&self, s: &mut State, samples: &[f32], frames: usize) {
        let Some(encoder) = s.encoder.as_mut() else { return };
        match encoder.append(samples) {
            Ok(()) => s.written += frames as i64,
            Err(e) => s.failure = Some(e),
        }
    }
}

/// The part of a piece before `limit` seconds into its chunk, or `None` when none is.
fn trimmed(p: Piece, limit: f64, rate: f64) -> Option<Piece> {
    let cut = (limit * rate).round();
    if cut <= p.offset as f64 {
        return None;
    }
    Some(Piece { offset: p.offset, count: p.count.min(cut as usize - p.offset), video_time: p.video_time })
}
