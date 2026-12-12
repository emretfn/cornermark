//! Noise removal off macOS (W4): RNNoise (Xiph's recurrent network noise suppressor, through the
//! pure-Rust `nnnoiseless`) behind [`VoiceIsolation`], where macOS has Apple's sound isolation
//! unit. RNNoise is deterministic: the same sound gives the same answer on every run.
//!
//! RNNoise cleans 48 kHz sound in frames of 480 samples (10 ms) and answers each frame one frame
//! late. Other rates go to 48 kHz and back through a windowed-sinc resampler whose output times
//! are chosen so the whole answer is exactly [`latency`](VoiceIsolation::latency) whole frames
//! late, as [`NoiseRemoval`](crate::voice::NoiseRemoval) needs to line the dry sound up with it.

use std::collections::VecDeque;

use nnnoiseless::DenoiseState;

use crate::voice::VoiceIsolation;

/// The only rate RNNoise runs at.
pub const RATE: f64 = 48_000.0;
/// Samples RNNoise cleans at a time (10 ms).
const FRAME: usize = DenoiseState::FRAME_SIZE;
/// RNNoise works on 16-bit sample values held in floats.
const SCALE: f32 = 32_768.0;

/// RNNoise over every channel of a track at any rate (one network state per channel).
pub struct Rnnoise {
    channels: Vec<Channel>,
    latency: usize,
}

impl Rnnoise {
    /// Noise removal for `channels` channels at `rate` Hz.
    pub fn new(channels: usize, rate: f64) -> Rnnoise {
        let ratio = rate / RATE;
        let same = (ratio - 1.0).abs() < 1e-12;
        // The answer is cleaned sound `delay` frames late (RNNoise's own frame, at least), then
        // held back `extra` frames more so every frame asked for is always ready: the
        // resamplers look ahead, and RNNoise needs a whole frame before it answers any of it.
        let delay = (FRAME as f64 * ratio).ceil() as usize;
        let (up, down) = if same { (0, 0.0) } else { (Sinc::new(ratio).reach, Sinc::new(1.0 / ratio).reach as f64 * ratio) };
        let needed = ((2 * FRAME - 1) as f64 * ratio + down).ceil() as usize + up + if same { 0 } else { 2 };
        let extra = needed.saturating_sub(delay);
        let channels = (0..channels).map(|_| Channel::new(ratio, same, delay, extra)).collect();
        Rnnoise { channels, latency: delay + extra }
    }
}

impl VoiceIsolation for Rnnoise {
    fn latency(&self) -> usize {
        self.latency
    }

    fn feed(&mut self, channels: &[&[f32]]) {
        for (channel, input) in self.channels.iter_mut().zip(channels) {
            channel.feed(input);
        }
    }

    fn render(&mut self, frames: usize, out: &mut [Vec<f32>]) -> bool {
        self.channels.iter_mut().zip(out.iter_mut()).all(|(channel, out)| channel.render(frames, out))
    }
}

/// One channel: track rate → 48 kHz → RNNoise → track rate.
struct Channel {
    state: Box<DenoiseState<'static>>,
    /// Track rate ÷ 48 kHz; `same` when that is 1 and no resampling happens.
    ratio: f64,
    same: bool,
    /// Whole track frames the cleaned sound lies behind the sound fed in.
    delay: usize,
    /// The sound as fed in, at the track rate.
    input: Line,
    up: Sinc,
    /// 48 kHz samples made so far (the next one's index).
    made: u64,
    /// 48 kHz sound waiting for a whole RNNoise frame.
    pending: Vec<f32>,
    /// RNNoise's answer at 48 kHz: frame `k` out is input frame `k - 1` cleaned.
    cleaned: Line,
    down: Sinc,
    /// Track-rate samples of the answer made so far (the next one's index, before `extra`).
    answered: u64,
    /// The answer, ready to hand out (starts with `extra` frames of silence).
    out: VecDeque<f32>,
    frame: Vec<f32>,
}

impl Channel {
    fn new(ratio: f64, same: bool, delay: usize, extra: usize) -> Channel {
        Channel {
            state: DenoiseState::new(),
            ratio,
            same,
            delay,
            input: Line::default(),
            up: Sinc::new(ratio),
            made: 0,
            pending: Vec::with_capacity(FRAME),
            cleaned: Line::default(),
            down: Sinc::new(1.0 / ratio),
            answered: 0,
            out: std::iter::repeat_n(0.0, extra).collect(),
            frame: vec![0.0; FRAME],
        }
    }

    fn feed(&mut self, samples: &[f32]) {
        if self.same {
            for &s in samples {
                self.push48(s);
            }
            return;
        }
        self.input.extend(samples);
        // A 48 kHz sample at time j / 48 000 needs the track's sound up to `reach` frames past it.
        loop {
            let at = self.made as f64 * self.ratio;
            if at.floor() as i64 + self.up.reach as i64 >= self.input.end() {
                break;
            }
            let s = self.up.at(&self.input, at);
            self.made += 1;
            self.push48(s);
        }
        self.input.forget_before(self.made as f64 * self.ratio - self.up.reach as f64 - 1.0);
    }

    fn push48(&mut self, sample: f32) {
        self.pending.push(sample * SCALE);
        if self.pending.len() < FRAME {
            return;
        }
        self.state.process_frame(&mut self.frame, &self.pending);
        self.pending.clear();
        if self.same {
            self.out.extend(self.frame.iter().map(|s| s / SCALE));
            return;
        }
        self.cleaned.extend(&self.frame);
        // Track sample n is the cleaned sound at track time n - delay, which RNNoise answered
        // FRAME samples later at 48 kHz.
        loop {
            let at = (self.answered as f64 - self.delay as f64) / self.ratio + FRAME as f64;
            if at.floor() as i64 + self.down.reach as i64 >= self.cleaned.end() {
                break;
            }
            let s = self.down.at(&self.cleaned, at) / SCALE;
            self.answered += 1;
            self.out.push_back(s);
        }
        let at = (self.answered as f64 - self.delay as f64) / self.ratio + FRAME as f64;
        self.cleaned.forget_before(at - self.down.reach as f64 - 1.0);
    }

    fn render(&mut self, frames: usize, out: &mut [f32]) -> bool {
        if self.out.len() < frames || out.len() < frames {
            return false;
        }
        for (o, s) in out.iter_mut().zip(self.out.drain(..frames)) {
            *o = s;
        }
        true
    }
}

/// A stretch of a sampled signal, indexed from its first sample ever; silence before it.
#[derive(Default)]
struct Line {
    samples: VecDeque<f32>,
    /// Index of `samples[0]`.
    start: i64,
}

impl Line {
    fn extend(&mut self, samples: &[f32]) {
        self.samples.extend(samples);
    }

    /// One past the last index held.
    fn end(&self) -> i64 {
        self.start + self.samples.len() as i64
    }

    fn get(&self, i: i64) -> f32 {
        if i < self.start {
            return 0.0;
        }
        self.samples.get((i - self.start) as usize).copied().unwrap_or(0.0)
    }

    fn forget_before(&mut self, time: f64) {
        let keep = (time.floor() as i64).max(self.start);
        let drop = ((keep - self.start) as usize).min(self.samples.len());
        self.samples.drain(..drop);
        self.start += drop as i64;
    }
}

/// A Blackman-windowed sinc low-pass for reading a signal between its samples, its cutoff a
/// little under the lower of the two Nyquist rates. Tabulated by phase.
struct Sinc {
    /// Samples read on each side of the time asked for.
    reach: usize,
    table: Vec<f32>,
}

impl Sinc {
    const ZEROS: f64 = 16.0;
    const PHASES: usize = 256;

    /// A reader taking `step` source samples per sample it reads (below 1 when it reads faster
    /// than the source was sampled).
    fn new(step: f64) -> Sinc {
        let cutoff = 0.95 * (1.0 / step).min(1.0);
        let reach = (Self::ZEROS / cutoff).ceil() as usize;
        let span = 2 * reach;
        let table = (0..=Self::PHASES * span)
            .map(|i| {
                let x = i as f64 / Self::PHASES as f64 - reach as f64;
                Self::kernel(x, cutoff, reach as f64) as f32
            })
            .collect();
        Sinc { reach, table }
    }

    fn kernel(x: f64, cutoff: f64, reach: f64) -> f64 {
        if x.abs() >= reach {
            return 0.0;
        }
        let t = std::f64::consts::PI * x * cutoff;
        let sinc = if t.abs() < 1e-12 { 1.0 } else { t.sin() / t };
        let a = std::f64::consts::PI * x / reach;
        let blackman = 0.42 + 0.5 * a.cos() + 0.08 * (2.0 * a).cos();
        cutoff * sinc * blackman
    }

    /// The signal at `time` (in source samples).
    fn at(&self, line: &Line, time: f64) -> f32 {
        let base = time.floor() as i64;
        let mut sum = 0.0f32;
        for k in (base - self.reach as i64 + 1)..=(base + self.reach as i64) {
            // Kernel position x = time - k, in [-reach, reach).
            let x = (time - k as f64) + self.reach as f64;
            let p = x * Self::PHASES as f64;
            let i = p.floor() as usize;
            let f = (p - i as f64) as f32;
            let w = self.table[i] + (self.table.get(i + 1).copied().unwrap_or(0.0) - self.table[i]) * f;
            sum += line.get(k) * w;
        }
        sum
    }
}
