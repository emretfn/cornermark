//! Voice cleanup (Swift `VoiceCleanupRenderer`, `Biquad`, `Loudness`): the Microphone track
//! through Low cut, Noise removal, Noise gate and Leveling, always in that order, into a new
//! track of the same length, rate and channels. It runs offline, as fast as the machine allows,
//! on decoded samples, and never touches the recorded file. Track level comes after it, in the mix.
//!
//! Low cut, Noise gate and Leveling are pure DSP, written to give Swift's samples (F1's
//! `fixtures/golden/voice`). Noise removal is the system's voice isolation (V6, [`VoiceIsolation`]),
//! handed in as a [`NoiseRemovalUnit`]; without one the step is left out and the report says so, as Swift
//! does on a Mac without the unit.

use std::collections::VecDeque;

use cornermark_core::project::VoiceCleanup;
use cornermark_platform::audio as platform;

/// Frames cleaned at a time (Swift `VoiceCleanupRenderer.chunk`).
pub const CHUNK: usize = 16_384;

/// The Voice cleanup a plain MP4 recording gets: every step on at the project defaults (Swift
/// `AudioMux.recordingCleanup`).
pub fn recording_cleanup() -> VoiceCleanup {
    VoiceCleanup { is_on: true, ..VoiceCleanup::default() }
}

/// The system's Noise removal unit where this build has one (Swift `NoiseRemoval.apple`): a
/// [`NoiseRemoval`] over the platform's [`SoundIsolation`](platform::SoundIsolation) on macOS (None
/// on a Mac without the unit; then the step is left out and every render that asks for it reports
/// it unavailable), over [`Rnnoise`](crate::rnnoise::Rnnoise) elsewhere (W4; Windows has no voice
/// isolation of its own, docs/windows-deviations.md).
pub fn system_noise_removal() -> Option<&'static NoiseRemovalUnit> {
    #[cfg(target_os = "macos")]
    fn make(strength: f64, channels: usize, rate: f64) -> Option<Box<dyn CleanupStep>> {
        let isolation = platform::SoundIsolation::new(channels, rate, NoiseRemoval::SLICE).ok()?;
        Some(Box::new(NoiseRemoval::new(Box::new(isolation), strength, channels)))
    }
    #[cfg(not(target_os = "macos"))]
    fn make(strength: f64, channels: usize, rate: f64) -> Option<Box<dyn CleanupStep>> {
        let isolation = crate::rnnoise::Rnnoise::new(channels, rate);
        Some(Box::new(NoiseRemoval::new(Box::new(isolation), strength, channels)))
    }
    static UNIT: fn(f64, usize, f64) -> Option<Box<dyn CleanupStep>> = make;
    let available = cfg!(not(target_os = "macos")) || platform::SoundIsolation::available();
    available.then_some(&UNIT as &NoiseRemovalUnit)
}

impl VoiceIsolation for platform::SoundIsolation {
    fn latency(&self) -> usize {
        platform::SoundIsolation::latency(self)
    }
    fn feed(&mut self, channels: &[&[f32]]) {
        platform::SoundIsolation::feed(self, channels)
    }
    fn render(&mut self, frames: usize, out: &mut [Vec<f32>]) -> bool {
        platform::SoundIsolation::render(self, frames, out)
    }
}

/// Whether Noise removal can run here; the audio panel greys the step out when it cannot.
pub fn noise_removal_available() -> bool {
    system_noise_removal().is_some()
}

/// What a render had to leave out (Swift `VoiceCleanupReport`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceCleanupReport {
    /// Noise removal was asked for, but its unit could not be made or failed, so the sound
    /// skipped that step.
    pub noise_removal_unavailable: bool,
}

/// A cleaned track.
#[derive(Clone, Debug, PartialEq)]
pub struct Cleaned {
    /// One array per channel, as long as the recorded ones.
    pub channels: Vec<Vec<f32>>,
    pub report: VoiceCleanupReport,
}

/// One Voice cleanup step fed the track chunk after chunk from start to end (Swift
/// `CleanupStep`). A step keeps whatever it needs between chunks, so one instance cleans one track.
pub trait CleanupStep: Send {
    /// How many frames late the step gives its sound back; the renderer takes it out again.
    fn delay(&self) -> usize {
        0
    }
    /// Changes the first `frames` samples of every channel in place.
    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize);
    /// The step stopped working part way; what it wrote is not to be trusted.
    fn failed(&self) -> bool {
        false
    }
}

/// Makes the Noise removal step for `(strength, channels, rate)`, or `None` where it cannot run.
pub type NoiseRemovalUnit = dyn Fn(f64, usize, f64) -> Option<Box<dyn CleanupStep>> + Send + Sync;

/// `channels` at `rate` cleaned as `settings` say. `settings.is_on` is the caller's business:
/// this cleans either way. Every channel is cleaned the same way, so a voice in one channel of
/// two stays where it was. `None` once `stop` answers true (checked a chunk at a time).
pub fn render(
    channels: &[Vec<f32>],
    rate: f64,
    settings: &VoiceCleanup,
    noise_removal: Option<&NoiseRemovalUnit>,
    stop: &dyn Fn() -> bool,
) -> Option<Cleaned> {
    let settings = settings.clamped();
    let (out, steps_failed, had_unit) = write(channels, rate, &settings, noise_removal, stop)?;
    if !settings.runs_noise_removal() || (had_unit && !steps_failed) {
        return Some(Cleaned { channels: out, report: VoiceCleanupReport::default() });
    }
    let report = VoiceCleanupReport { noise_removal_unavailable: true };
    if !had_unit {
        return Some(Cleaned { channels: out, report });
    }
    // The unit failed part way: the track is cleaned again from the start without it, so no
    // stretch carries half a step.
    let without = VoiceCleanup { noise_removal_on: false, ..settings };
    let (out, _, _) = write(channels, rate, &without, None, stop)?;
    Some(Cleaned { channels: out, report })
}

/// Cleans `channels`; also answers whether a step failed and whether Noise removal ran.
fn write(
    channels: &[Vec<f32>],
    rate: f64,
    settings: &VoiceCleanup,
    noise_removal: Option<&NoiseRemovalUnit>,
    stop: &dyn Fn() -> bool,
) -> Option<(Vec<Vec<f32>>, bool, bool)> {
    let count = channels.len();
    let mut steps = chain(settings, count, rate, noise_removal);
    let had_unit = settings.runs_noise_removal() && steps.len() > usize::from(settings.low_cut_on) + usize::from(settings.noise_gate_on);
    if !settings.leveling_on {
        let out = run(channels, &mut steps, None, stop)?;
        let failed = steps.iter().any(|s| s.failed());
        return Some((out, failed, had_unit));
    }
    // Leveling needs the loudness of the whole track before it can set any of it; the steps
    // before it measure on the way.
    let mut meter = LoudnessMeter::new(count, rate);
    let cleaned = if steps.is_empty() {
        meter.add(channels, channels.first().map_or(0, Vec::len));
        channels.to_vec()
    } else {
        run(channels, &mut steps, Some(&mut meter), stop)?
    };
    let failed = steps.iter().any(|s| s.failed());
    let out = Leveling { rate }.level(&cleaned, meter.integrated(), stop)?;
    Some((out, failed, had_unit))
}

/// The steps that are on and run chunk by chunk, in order: Low cut, Noise removal, Noise gate.
fn chain(settings: &VoiceCleanup, channels: usize, rate: f64, noise_removal: Option<&NoiseRemovalUnit>) -> Vec<Box<dyn CleanupStep>> {
    let mut steps: Vec<Box<dyn CleanupStep>> = Vec::new();
    if settings.low_cut_on {
        steps.push(Box::new(LowCut::new(settings.low_cut_frequency, channels, rate)));
    }
    if settings.runs_noise_removal()
        && let Some(step) = noise_removal.and_then(|make| make(settings.noise_removal_strength, channels, rate))
    {
        steps.push(step);
    }
    if settings.noise_gate_on {
        steps.push(Box::new(NoiseGate::new(settings.noise_gate_threshold, channels, rate)));
    }
    steps
}

/// A system's voice isolation, the engine behind Noise removal: Apple's sound isolation unit on
/// macOS (`cornermark_platform::audio::SoundIsolation`), RNNoise elsewhere ([`crate::rnnoise`], W4). It is fed the
/// sound as it came in and answers only the voice, [`latency`](Self::latency) frames late. One
/// instance cleans one track.
pub trait VoiceIsolation: Send {
    /// How many frames late the answer comes.
    fn latency(&self) -> usize;
    /// Queues the next frames of every channel, all the same length.
    fn feed(&mut self, channels: &[&[f32]]);
    /// Writes the next `frames` frames of the answer (at most [`NoiseRemoval::SLICE`]) into the
    /// start of each channel of `out`. False when it cannot: what it wrote is not to be trusted.
    fn render(&mut self, frames: usize, out: &mut [Vec<f32>]) -> bool;
}

/// Noise removal (Swift `NoiseRemoval`): a [`VoiceIsolation`] keeps the voice and drops steady
/// background noise; strength mixes its answer with the sound as it came in, lined up to it. It
/// gives its sound back as late as the isolation, which the renderer takes back out.
pub struct NoiseRemoval {
    isolation: Box<dyn VoiceIsolation>,
    strength: f32,
    delay: usize,
    /// The sound as it came in, `delay` frames late, so it lines up with the answer.
    dry: Vec<VecDeque<f32>>,
    wet: Vec<Vec<f32>>,
    failed: bool,
}

impl NoiseRemoval {
    /// Frames handed to the isolation at a time (Swift `NoiseRemoval.slice`).
    pub const SLICE: usize = 4_096;

    pub fn new(isolation: Box<dyn VoiceIsolation>, strength: f64, channels: usize) -> NoiseRemoval {
        let delay = isolation.latency();
        NoiseRemoval {
            isolation,
            strength: strength.clamp(0.0, 1.0) as f32,
            delay,
            dry: vec![std::iter::repeat_n(0.0, delay).collect(); channels],
            wet: vec![vec![0.0; Self::SLICE]; channels],
            failed: false,
        }
    }
}

impl CleanupStep for NoiseRemoval {
    fn delay(&self) -> usize {
        self.delay
    }

    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize) {
        if self.failed {
            return;
        }
        let count = channels.len().min(self.dry.len());
        let fed: Vec<&[f32]> = channels[..count].iter().map(|c| &c[..frames]).collect();
        self.isolation.feed(&fed);
        for (d, c) in self.dry.iter_mut().zip(&fed) {
            d.extend(c.iter());
        }
        let mut done = 0;
        while done < frames {
            let n = Self::SLICE.min(frames - done);
            if !self.isolation.render(n, &mut self.wet) {
                self.failed = true;
                return;
            }
            let s = self.strength;
            for ((data, wet), dry) in channels[..count].iter_mut().zip(&self.wet).zip(&self.dry) {
                for i in 0..n {
                    data[done + i] = s * wet[i] + (1.0 - s) * dry[done + i];
                }
            }
            done += n;
        }
        for d in &mut self.dry[..count] {
            d.drain(..frames);
        }
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// All of `input`, a chunk at a time, through `steps`, and into `meter` as it comes out. Steps
/// that look ahead give their sound back late: the first frames out are dropped and as many
/// silent frames are fed in after the end, so the track keeps its length.
fn run(
    input: &[Vec<f32>],
    steps: &mut [Box<dyn CleanupStep>],
    mut meter: Option<&mut LoudnessMeter>,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Vec<f32>>> {
    let count = input.len();
    let length = input.first().map_or(0, Vec::len);
    let delay: usize = steps.iter().map(|s| s.delay()).sum();
    let mut out: Vec<Vec<f32>> = vec![Vec::with_capacity(length); count];
    let mut buffer: Vec<Vec<f32>> = vec![vec![0.0; CHUNK]; count];
    let (mut skip, mut tail, mut at) = (delay, delay, 0usize);
    let mut clean = |buffer: &mut Vec<Vec<f32>>, frames: usize, out: &mut Vec<Vec<f32>>| {
        for step in steps.iter_mut() {
            step.process(buffer, frames);
        }
        let dropped = skip.min(frames);
        skip -= dropped;
        if frames > dropped {
            for (o, b) in out.iter_mut().zip(buffer.iter()) {
                o.extend_from_slice(&b[dropped..frames]);
            }
            if let Some(m) = meter.as_deref_mut() {
                let kept: Vec<&[f32]> = buffer.iter().map(|b| &b[dropped..frames]).collect();
                m.add_slices(&kept, frames - dropped);
            }
        }
    };
    while at < length {
        if stop() {
            return None;
        }
        let frames = CHUNK.min(length - at);
        for (b, i) in buffer.iter_mut().zip(input) {
            b[..frames].copy_from_slice(&i[at..at + frames]);
        }
        at += frames;
        clean(&mut buffer, frames, &mut out);
    }
    while tail > 0 {
        let frames = CHUNK.min(tail);
        tail -= frames;
        for b in buffer.iter_mut() {
            b[..frames].fill(0.0);
        }
        clean(&mut buffer, frames, &mut out);
    }
    Some(out)
}

/// A biquad filter in direct form I, run in doubles, keeping its history between calls (Swift `Biquad`).
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Biquad {
        Biquad { b0, b1, b2, a1, a2, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }

    /// A high-pass at `frequency` with quality `q` (Robert Bristow-Johnson's Audio EQ Cookbook).
    pub fn high_pass(frequency: f64, q: f64, rate: f64) -> Biquad {
        let w = 2.0 * std::f64::consts::PI * frequency.min(rate * 0.45) / rate;
        let (alpha, cosw) = (w.sin() / (2.0 * q), w.cos());
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + cosw) / 2.0 / a0;
        Biquad::new(b0, -(1.0 + cosw) / a0, b0, -2.0 * cosw / a0, (1.0 - alpha) / a0)
    }

    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Low cut: a 24 dB per octave Butterworth high-pass at `frequency`, two biquads in a row (Swift `LowCut`).
struct LowCut {
    sections: Vec<[Biquad; 2]>,
}

impl LowCut {
    /// The qualities of the two sections of a fourth-order Butterworth filter.
    const QUALITIES: [f64; 2] = [0.541_196_100_146_197, 1.306_562_964_876_376_6];

    fn new(frequency: f64, channels: usize, rate: f64) -> LowCut {
        let one = Self::QUALITIES.map(|q| Biquad::high_pass(frequency, q, rate));
        LowCut { sections: vec![one; channels] }
    }
}

impl CleanupStep for LowCut {
    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize) {
        for (data, sections) in channels.iter_mut().zip(self.sections.iter_mut()) {
            for s in sections.iter_mut() {
                for v in data[..frames].iter_mut() {
                    *v = s.run(f64::from(*v)) as f32;
                }
            }
        }
    }
}

/// Noise gate (Swift `NoiseGate`): silences the sound while its level, the RMS over 10 ms, stays
/// below `threshold` dBFS. It gives the sound back 10 ms late, so it judges each moment on the
/// 10 ms that follow, opens over a millisecond, holds 50 ms and fades out over 100 ms. All
/// channels open and close together, on the loudest of them.
struct NoiseGate {
    threshold: f64,
    attack: f32,
    release: f32,
    hold: usize,
    window: Vec<f64>,
    next: usize,
    sum: f64,
    waiting: Vec<Vec<f32>>,
    quiet: usize,
    gain: f32,
}

impl NoiseGate {
    fn new(threshold: f64, channels: usize, rate: f64) -> NoiseGate {
        let hold = (0.05 * rate) as usize;
        let window = ((0.01 * rate) as usize).max(1);
        NoiseGate {
            threshold: 10f64.powf(threshold / 10.0),
            attack: (1.0 / (0.001 * rate)) as f32,
            release: (1.0 / (0.1 * rate)) as f32,
            hold,
            window: vec![0.0; window],
            next: 0,
            sum: 0.0,
            waiting: vec![vec![0.0; window]; channels],
            quiet: hold,
            gain: 0.0,
        }
    }
}

impl CleanupStep for NoiseGate {
    fn delay(&self) -> usize {
        self.window.len()
    }

    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize) {
        let count = channels.len().min(self.waiting.len());
        let len = self.window.len();
        for i in 0..frames {
            let mut square = 0.0f64;
            for data in channels[..count].iter() {
                let v = f64::from(data[i]);
                square = square.max(v * v);
            }
            self.sum += square - self.window[self.next];
            self.window[self.next] = square;
            // The sample leaving the window now is the one given back.
            for (data, waiting) in channels[..count].iter_mut().zip(self.waiting.iter_mut()) {
                std::mem::swap(&mut data[i], &mut waiting[self.next]);
            }
            self.next = (self.next + 1) % len;
            // Recomputed once per window so rounding in the running sum never builds up.
            if self.next == 0 {
                self.sum = self.window.iter().fold(0.0, |a, b| a + b);
            }
            self.quiet = if self.sum / len as f64 >= self.threshold { 0 } else { (self.quiet + 1).min(self.hold) };
            self.gain = if self.quiet < self.hold { (self.gain + self.attack).min(1.0) } else { (self.gain - self.release).max(0.0) };
            for data in channels[..count].iter_mut() {
                data[i] *= self.gain;
            }
        }
    }
}

/// Leveling's compressor (Swift `Compressor`): the sound times `gain`, then 3:1 above -20 dBFS
/// with a 6 dB soft knee, following the level in 5 ms and letting go in 150 ms.
struct Compressor {
    gain: f32,
    attack: f64,
    release: f64,
    envelope: f64,
}

impl Compressor {
    const THRESHOLD: f64 = -20.0;
    const RATIO: f64 = 3.0;
    const KNEE: f64 = 6.0;

    fn new(gain: f32, rate: f64) -> Compressor {
        Compressor { gain, attack: 1.0 - (-1.0 / (rate * 0.005)).exp(), release: 1.0 - (-1.0 / (rate * 0.15)).exp(), envelope: 0.0 }
    }
}

impl CleanupStep for Compressor {
    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize) {
        let slope = 1.0 / Self::RATIO - 1.0;
        let half = Self::KNEE / 2.0;
        for i in 0..frames {
            let mut power = 0.0f64;
            for data in channels.iter_mut() {
                data[i] *= self.gain;
                power = power.max(f64::from(data[i] * data[i]));
            }
            self.envelope += (power - self.envelope) * if power > self.envelope { self.attack } else { self.release };
            let over = 10.0 * (self.envelope + 1e-20).log10() - Self::THRESHOLD;
            let reduction = if over <= -half {
                0.0
            } else if over < half {
                slope * (over + half) * (over + half) / (2.0 * Self::KNEE)
            } else {
                slope * over
            };
            let scale = 10f64.powf(reduction / 20.0) as f32;
            for data in channels.iter_mut() {
                data[i] *= scale;
            }
        }
    }
}

/// Leveling (Swift `Leveling`): the compressor evens out loud and soft speech, then the whole
/// track is brought to [`Leveling::TARGET`] under a true-peak ceiling, so it never clips.
pub struct Leveling {
    pub rate: f64,
}

impl Leveling {
    /// The loudness the track ends at, in LUFS.
    pub const TARGET: f64 = -16.0;
    /// The most Leveling raises a track's loudness, in dB.
    pub const BOOST: f64 = 40.0;
    const CORRECTIONS: usize = 3;

    /// The highest sample allowed, 1.5 dB under full scale.
    pub fn ceiling() -> f32 {
        10f64.powf(-1.5 / 20.0) as f32
    }

    fn decibels(loudness: f64, goal: f64) -> f64 {
        if loudness.is_finite() { goal - loudness } else { 0.0 }
    }

    fn factor(decibels: f64) -> f32 {
        10f64.powf(decibels / 20.0) as f32
    }

    /// `source`, measured at `loudness`, levelled.
    pub fn level(&self, source: &[Vec<f32>], loudness: f64, stop: &dyn Fn() -> bool) -> Option<Vec<Vec<f32>>> {
        let count = source.len();
        // A nearly silent track is raised by BOOST at most, so its hiss does not end up as loud as speech.
        let goal = if loudness.is_finite() { Self::TARGET.min(loudness + Self::BOOST) } else { Self::TARGET };
        let mut meter = LoudnessMeter::new(count, self.rate);
        let mut compressor: Vec<Box<dyn CleanupStep>> =
            vec![Box::new(Compressor::new(Self::factor(Self::decibels(loudness, goal)), self.rate))];
        let leveled = run(source, &mut compressor, Some(&mut meter), stop)?;
        // The limiter takes loudness out of peaky speech, so the limited sound is measured and the
        // gain corrected by what it missed, a few times at most (Swift's loop, step for step).
        let mut gain = Self::decibels(meter.integrated(), goal);
        let mut slope = 1.0f64;
        let mut last: Option<(f64, f64)> = None;
        let mut closest: Option<(f64, f64)> = None;
        for _ in 0..Self::CORRECTIONS {
            if stop() {
                return None;
            }
            let mut limited = LoudnessMeter::new(count, self.rate);
            self.normalize(&leveled, Self::factor(gain), |chunk, frames| limited.add_slices(chunk, frames));
            let loudness = limited.integrated();
            let miss = goal - loudness;
            if !loudness.is_finite() {
                break;
            }
            if closest.is_none_or(|(_, m)| miss.abs() < m.abs()) {
                closest = Some((gain, miss));
            }
            if miss.abs() <= 0.3 {
                break;
            }
            if let Some((last_gain, last_loudness)) = last {
                let moved = (loudness - last_loudness) / (gain - last_gain);
                if moved.is_nan() || moved <= 0.1 {
                    gain = closest.map_or(gain, |c| c.0);
                    break;
                }
                slope = moved.min(1.0);
            }
            last = Some((gain, loudness));
            gain += miss / slope;
        }
        let mut out: Vec<Vec<f32>> = vec![Vec::with_capacity(source.first().map_or(0, Vec::len)); count];
        self.normalize(&leveled, Self::factor(gain), |chunk, frames| {
            for (o, c) in out.iter_mut().zip(chunk) {
                o.extend_from_slice(&c[..frames]);
            }
        });
        Some(out)
    }

    /// `source` times `gain`, handed to `write` a chunk at a time, under a limiter that looks
    /// 5 ms ahead and finds the peaks between samples (BS.1770 true peak, 4 times oversampled).
    fn normalize(&self, source: &[Vec<f32>], gain: f32, mut write: impl FnMut(&[&[f32]], usize)) {
        let length = source.first().map_or(0, Vec::len);
        let mut limiter = Limiter::new(source.len(), length, self.rate);
        let mut frame = vec![0.0f32; source.len()];
        for i in 0..length {
            for (f, s) in frame.iter_mut().zip(source) {
                *f = s[i] * gain;
            }
            limiter.take(&frame, &mut write);
        }
        frame.fill(0.0);
        while limiter.known < limiter.read && limiter.known < length {
            limiter.take(&frame, &mut write);
        }
        while limiter.written < limiter.known {
            limiter.emit(&mut write);
        }
        if limiter.filled > 0 {
            let slices: Vec<&[f32]> = limiter.output.iter().map(Vec::as_slice).collect();
            write(&slices, limiter.filled);
        }
    }
}

/// Leveling's look-ahead limiter (Swift `Leveling.normalize`'s state, step for step).
struct Limiter {
    ceiling: f32,
    length: usize,
    look: usize,
    release: f64,
    span: usize,
    /// Frames read but not yet written, by frame number modulo `span`.
    delay: Vec<Vec<f32>>,
    peaks: Vec<TruePeak>,
    /// The gain each frame needs to stay under the ceiling, increasing from front to back.
    needed: VecDeque<(usize, f64)>,
    /// The last `look` lowest gains, averaged, so the gain glides down in time for each peak.
    recent: Vec<f64>,
    sum: f64,
    level: f64,
    read: usize,
    known: usize,
    written: usize,
    before: f32,
    output: Vec<Vec<f32>>,
    filled: usize,
}

impl Limiter {
    fn new(channels: usize, length: usize, rate: f64) -> Limiter {
        let look = ((rate * 0.005) as usize).max(1);
        let span = look + TruePeak::TAPS;
        Limiter {
            ceiling: Leveling::ceiling(),
            length,
            look,
            release: 1.0 - (-1.0 / (rate * 0.1)).exp(),
            span,
            delay: vec![vec![0.0; span]; channels],
            peaks: vec![TruePeak::default(); channels],
            needed: VecDeque::new(),
            recent: vec![1.0; look],
            sum: look as f64,
            level: 1.0,
            read: 0,
            known: 0,
            written: 0,
            before: 0.0,
            output: vec![vec![0.0; CHUNK]; channels],
            filled: 0,
        }
    }

    fn emit(&mut self, write: &mut impl FnMut(&[&[f32]], usize)) {
        while self.needed.front().is_some_and(|n| n.0 < self.written) {
            self.needed.pop_front();
        }
        let need = self.needed.front().map_or(1.0, |n| n.1);
        let slot = self.written % self.look;
        self.sum += need - self.recent[slot];
        self.recent[slot] = need;
        let glide = self.sum / self.look as f64;
        self.level = if glide < self.level { glide } else { self.level + (glide - self.level) * self.release };
        let at = self.written % self.span;
        for (out, delay) in self.output.iter_mut().zip(&self.delay) {
            out[self.filled] = (delay[at] * self.level as f32).clamp(-self.ceiling, self.ceiling);
        }
        self.filled += 1;
        self.written += 1;
        if self.filled == CHUNK {
            let slices: Vec<&[f32]> = self.output.iter().map(Vec::as_slice).collect();
            write(&slices, CHUNK);
            self.filled = 0;
        }
    }

    /// Takes in the next frame; past the end, silence that only lets the last peaks be found.
    fn take(&mut self, frame: &[f32], write: &mut impl FnMut(&[&[f32]], usize)) {
        let mut peak = 0.0f32;
        let at = self.read % self.span;
        for ((v, delay), tp) in frame.iter().zip(self.delay.iter_mut()).zip(self.peaks.iter_mut()) {
            if self.read < self.length {
                delay[at] = *v;
            }
            peak = peak.max(tp.add(*v));
        }
        self.read += 1;
        let Some(frame) = (self.read - 1).checked_sub(TruePeak::LAG) else { return };
        if frame >= self.length {
            return;
        }
        let highest = self.before.max(peak);
        self.before = peak;
        let need = if highest > self.ceiling { f64::from(self.ceiling / highest) } else { 1.0 };
        while self.needed.back().is_some_and(|n| n.1 >= need) {
            self.needed.pop_back();
        }
        self.needed.push_back((frame, need));
        self.known = frame + 1;
        while self.known - self.written >= self.look {
            self.emit(write);
        }
    }
}

/// One channel's true peak as BS.1770 finds it: 4 times oversampled by a windowed sinc (Swift `TruePeak`).
#[derive(Clone)]
struct TruePeak {
    history: [f32; TruePeak::TAPS],
    next: usize,
}

impl Default for TruePeak {
    fn default() -> TruePeak {
        TruePeak { history: [0.0; TruePeak::TAPS], next: 0 }
    }
}

impl TruePeak {
    const TAPS: usize = 12;
    const LAG: usize = Self::TAPS / 2;

    fn weights() -> &'static [[f32; TruePeak::TAPS]; 4] {
        static WEIGHTS: std::sync::OnceLock<[[f32; TruePeak::TAPS]; 4]> = std::sync::OnceLock::new();
        WEIGHTS.get_or_init(|| {
            let mut all = [[0.0f32; TruePeak::TAPS]; 4];
            for (phase, out) in all.iter_mut().enumerate() {
                let raw: Vec<f64> = (0..TruePeak::TAPS)
                    .map(|k| {
                        let t = (k as f64 - TruePeak::LAG as f64) + phase as f64 / 4.0;
                        let pi = std::f64::consts::PI;
                        let sinc = if t == 0.0 { 1.0 } else { (pi * t).sin() / (pi * t) };
                        sinc * 0.5 * (1.0 + (pi * t / (TruePeak::LAG as f64 + 0.5)).cos())
                    })
                    .collect();
                let total = raw.iter().fold(0.0, |a, b| a + b);
                for (o, r) in out.iter_mut().zip(&raw) {
                    *o = (r / total) as f32;
                }
            }
            all
        })
    }

    /// Takes the next sample and gives back the highest the sound reaches from `LAG` samples back
    /// to the sample after it.
    fn add(&mut self, sample: f32) -> f32 {
        self.history[self.next] = sample;
        self.next = (self.next + 1) % Self::TAPS;
        let mut peak = 0.0f32;
        for phase in Self::weights() {
            let mut value = 0.0f32;
            for (k, w) in phase.iter().enumerate() {
                value += w * self.history[(self.next + 2 * Self::TAPS - 1 - k) % Self::TAPS];
            }
            peak = peak.max(value.abs());
        }
        peak
    }
}

/// Integrated loudness in LUFS as ITU-R BS.1770-4 measures it (Swift `Loudness`).
pub struct Loudness;

impl Loudness {
    /// The loudness of `channels` at `rate`; minus infinity for silence. A lone channel counts on
    /// both speakers, as a finished video plays it.
    pub fn integrated(channels: &[Vec<f32>], rate: f64) -> f64 {
        let mut meter = LoudnessMeter::new(channels.len(), rate);
        meter.add(channels, channels.first().map_or(0, Vec::len));
        meter.integrated()
    }
}

/// Measures loudness as sound streams through it (Swift `LoudnessMeter`): K-weighted, in 400 ms
/// blocks every 100 ms, gated at -70 LUFS and then 10 LU below the mean.
pub struct LoudnessMeter {
    filters: Vec<[Biquad; 2]>,
    weight: f64,
    step: usize,
    step_power: f64,
    step_frames: usize,
    recent: VecDeque<f64>,
    blocks: Vec<f64>,
}

impl LoudnessMeter {
    /// The two K-weighting stages for any rate, from their analog prototypes.
    fn k_weighting(rate: f64) -> [Biquad; 2] {
        let pi = std::f64::consts::PI;
        let mut k = (pi * 1_681.974_450_955_533 / rate).tan();
        let mut q = 0.707_175_236_955_419_6;
        let vh = 10f64.powf(3.999_843_853_973_347 / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let mut a0 = 1.0 + k / q + k * k;
        let shelf = Biquad::new(
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        );
        k = (pi * 38.135_470_876_024_44 / rate).tan();
        q = 0.500_327_037_323_877_3;
        a0 = 1.0 + k / q + k * k;
        let high_pass = Biquad::new(1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0);
        [shelf, high_pass]
    }

    pub fn new(channels: usize, rate: f64) -> LoudnessMeter {
        LoudnessMeter {
            filters: vec![Self::k_weighting(rate); channels],
            weight: if channels == 1 { 2.0 } else { 1.0 },
            step: ((rate / 10.0).round() as usize).max(1),
            step_power: 0.0,
            step_frames: 0,
            recent: VecDeque::new(),
            blocks: Vec::new(),
        }
    }

    /// The first `frames` samples of every channel.
    pub fn add(&mut self, channels: &[Vec<f32>], frames: usize) {
        let slices: Vec<&[f32]> = channels.iter().map(Vec::as_slice).collect();
        self.add_slices(&slices, frames);
    }

    pub fn add_slices(&mut self, channels: &[&[f32]], frames: usize) {
        for i in 0..frames {
            let mut power = 0.0f64;
            for (samples, filters) in channels.iter().zip(self.filters.iter_mut()) {
                let mut x = f64::from(samples[i]);
                for f in filters.iter_mut() {
                    x = f.run(x);
                }
                power += x * x;
            }
            self.step_power += power * self.weight;
            self.step_frames += 1;
            if self.step_frames == self.step {
                self.recent.push_back(self.step_power);
                if self.recent.len() > 4 {
                    self.recent.pop_front();
                }
                if self.recent.len() == 4 {
                    self.blocks.push(self.recent.iter().fold(0.0, |a, b| a + b) / (4 * self.step) as f64);
                }
                self.step_power = 0.0;
                self.step_frames = 0;
            }
        }
    }

    /// The gated loudness of everything added so far; minus infinity when nothing is louder than
    /// the absolute gate.
    pub fn integrated(&self) -> f64 {
        let lufs = |p: f64| -0.691 + 10.0 * p.log10();
        let audible: Vec<f64> = self.blocks.iter().copied().filter(|&b| lufs(b) > -70.0).collect();
        if audible.is_empty() {
            return f64::NEG_INFINITY;
        }
        let relative = lufs(audible.iter().fold(0.0, |a, b| a + b) / audible.len() as f64) - 10.0;
        let kept: Vec<f64> = audible.into_iter().filter(|&b| lufs(b) > relative).collect();
        lufs(kept.iter().fold(0.0, |a, b| a + b) / kept.len() as f64)
    }
}
