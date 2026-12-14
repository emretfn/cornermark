//! Where recorded sound comes from (Swift `AudioSource.swift`): the microphone, what the computer
//! plays, or a formula in tests and scripted instances, so nothing in a test ever listens to a real
//! device or opens a permission prompt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cornermark_core::audio_level::AudioLevel;
use cornermark_platform::audio::{self as platform, CaptureError, PcmPacket};

/// A run of sound. `time` is the first sample's moment, in seconds, on the clock the pictures use
/// (the recording clock), so the recorder can place it beside the video. Every channel holds the
/// same number of samples, as floats where 1 is full scale.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioChunk {
    pub time: f64,
    pub rate: f64,
    pub channels: Vec<Vec<f32>>,
}

impl AudioChunk {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn end(&self) -> f64 {
        self.time + self.frames() as f64 / self.rate
    }

    pub fn level(&self) -> AudioLevel {
        AudioLevel::measure(&self.channels)
    }

    /// A live packet on the recording clock.
    pub fn from_packet(p: PcmPacket) -> AudioChunk {
        AudioChunk { time: p.time_ns as f64 / 1e9, rate: p.rate, channels: p.channels }
    }
}

/// Where a source hands its chunks, on a thread of its choosing.
pub type ChunkSink = Arc<dyn Fn(AudioChunk) + Send + Sync>;

/// Why a sound source is not recorded (Swift `AudioUnavailable`; `Display` = its description).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioUnavailable {
    NotPermitted,
    NoDevice,
    Failed(String),
}

impl std::fmt::Display for AudioUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioUnavailable::NotPermitted => f.write_str("notPermitted"),
            AudioUnavailable::NoDevice => f.write_str("noDevice"),
            AudioUnavailable::Failed(m) => write!(f, "failed({m})"),
        }
    }
}

impl From<CaptureError> for AudioUnavailable {
    fn from(e: CaptureError) -> AudioUnavailable {
        match e {
            CaptureError::NotPermitted => AudioUnavailable::NotPermitted,
            CaptureError::NoDevice => AudioUnavailable::NoDevice,
            CaptureError::Failed(m) => AudioUnavailable::Failed(m),
        }
    }
}

/// Where recorded sound comes from. Chunks arrive until `stop`; a source that cannot start says
/// why and delivers nothing.
pub trait AudioSource: Send {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable>;
    fn stop(&mut self);
    /// For the log: `scripted` or `live`.
    fn kind(&self) -> &'static str {
        "live"
    }
}

/// A microphone (Swift `MicrophoneDevice`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicrophoneDevice {
    pub id: String,
    pub name: String,
}

/// The recording clock now, in seconds: the synthetic clock (`synthetic::clock_ns`).
pub fn clock_now() -> f64 {
    crate::synthetic::clock_ns() as f64 / 1e9
}

/// The real microphone (Swift `LiveMicrophoneSource`). It never asks for access: without it,
/// `start` answers `NotPermitted` and opens nothing.
pub struct LiveMicrophone {
    device_id: Option<String>,
    capture: Option<platform::Capture>,
}

impl LiveMicrophone {
    /// `None`, or an id no device has, records from the system's default input.
    pub fn new(device_id: Option<String>) -> LiveMicrophone {
        LiveMicrophone { device_id, capture: None }
    }

    /// The microphones the system has. Listing needs no access and shows no prompt.
    pub fn devices() -> Vec<MicrophoneDevice> {
        platform::microphones().into_iter().map(|d| MicrophoneDevice { id: d.id, name: d.name }).collect()
    }
}

impl AudioSource for LiveMicrophone {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        let capture = platform::open_microphone(self.device_id.as_deref(), Box::new(move |p| deliver(AudioChunk::from_packet(p))))?;
        eprintln!("cornermark: microphone running name={}", capture.name());
        self.capture = Some(capture);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(c) = self.capture.take() {
            let name = c.name();
            c.stop();
            eprintln!("cornermark: microphone closed name={name}");
        }
    }
}

/// What the computer plays, read by the system apart from the screen (Windows loopback).
#[derive(Default)]
pub struct LoopbackAudio {
    capture: Option<platform::Capture>,
}

impl AudioSource for LoopbackAudio {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        self.capture = Some(platform::open_system_audio(Box::new(move |p| deliver(AudioChunk::from_packet(p))))?);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(c) = self.capture.take() {
            c.stop();
        }
    }
}

/// The screen stream's sound as a source (Swift `StreamAudio`). The stream starts and stops it,
/// so `start` only says where chunks go. Cheap to clone; clones share the sink.
#[derive(Clone, Default)]
pub struct StreamAudio(Arc<Mutex<Option<ChunkSink>>>);

impl StreamAudio {
    /// A packet from the stream, stamped on the host clock (the recording clock).
    pub fn receive(&self, packet: PcmPacket) {
        let sink = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(sink) = sink {
            sink(AudioChunk::from_packet(packet));
        }
    }
}

impl AudioSource for StreamAudio {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(deliver);
        Ok(())
    }

    fn stop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// The sample of `channel` at `t` seconds after the source started; `clock` is the same moment on
/// the recording clock.
pub type SampleFn = Arc<dyn Fn(f64, f64, usize) -> f32 + Send + Sync>;

/// Sound made from a formula (Swift `AudioPattern`).
#[derive(Clone)]
pub struct AudioPattern {
    pub channels: usize,
    pub rate: f64,
    pub sample: SampleFn,
}

/// A short full-scale burst at `epoch + n × period` seconds on the recording clock, for measuring
/// sync against a white frame in the picture (Swift `AudioPattern.Clicks`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clicks {
    pub epoch: f64,
    pub period: f64,
}

impl Clicks {
    pub const LENGTH: f64 = 0.004;

    fn phase_at(&self, clock: f64) -> f64 {
        let since = (clock - self.epoch) % self.period;
        if since < 0.0 { since + self.period } else { since }
    }

    /// True for the frame at `clock` when a click happened since the frame before it, one frame
    /// at `fps` earlier.
    pub fn is_first_frame(&self, clock: f64, fps: u32) -> bool {
        self.clicked_between(clock - 1.0 / f64::from(fps), clock)
    }

    /// True when a click happened after `previous` and no later than `clock`: the frame at
    /// `clock` is the first to show it, however long the source took since its last frame.
    pub fn clicked_between(&self, previous: f64, clock: f64) -> bool {
        let into = self.phase_at(clock);
        clock - previous >= self.period || into < clock - previous - 1e-6 || self.period - into < 1e-6
    }

    /// The burst's sample at `clock`, or `None` outside a burst.
    pub fn value(&self, clock: f64) -> Option<f32> {
        let into = self.phase_at(clock);
        (into < Self::LENGTH).then(|| (0.9 * (2.0 * std::f64::consts::PI * 2000.0 * into + std::f64::consts::FRAC_PI_2).sin()) as f32)
    }
}

impl AudioPattern {
    pub fn new(channels: usize, sample: impl Fn(f64, f64, usize) -> f32 + Send + Sync + 'static) -> AudioPattern {
        AudioPattern { channels, rate: 48_000.0, sample: Arc::new(sample) }
    }

    /// A voice-like hum: 180 Hz with two overtones, four syllables a second, about -18 dBFS.
    /// `silent` is the part of every `period` seconds of the recording clock with no sound;
    /// `left_only` puts the voice in the left of two channels.
    pub fn voice(silent: Option<(f64, f64)>, period: f64, left_only: bool) -> AudioPattern {
        use std::f64::consts::PI;
        AudioPattern::new(if left_only { 2 } else { 1 }, move |t, clock, channel| {
            if left_only && channel > 0 {
                return 0.0;
            }
            let local = if period > 0.0 { clock % period } else { t };
            if silent.is_some_and(|(a, b)| local >= a && local < b) {
                return 0.0;
            }
            let syllable = 0.55 + 0.45 * (2.0 * PI * 4.0 * t).sin();
            let tone = (2.0 * PI * 180.0 * t).sin() + 0.5 * (2.0 * PI * 360.0 * t).sin() + 0.25 * (2.0 * PI * 540.0 * t).sin();
            (0.07 * syllable * tone) as f32
        })
    }

    /// The scripted microphone: the voice, silent from 4 to 9 s of every 12 on the recording clock.
    pub fn microphone_tour() -> AudioPattern {
        AudioPattern::voice(Some((4.0, 9.0)), 12.0, false)
    }

    /// A stereo chime, an octave apart in each ear, plus `clicks`.
    pub fn chime(clicks: Option<Clicks>) -> AudioPattern {
        use std::f64::consts::PI;
        AudioPattern::new(2, move |t, clock, channel| {
            if let Some(v) = clicks.and_then(|c| c.value(clock)) {
                return v;
            }
            let note = t % 0.5;
            let envelope = (-note * 6.0).exp();
            let f = if channel == 0 { 523.25 } else { 1046.5 };
            (0.12 * envelope * (2.0 * PI * f * t).sin()) as f32
        })
    }

    /// The scripted system sound: the chime with a click on every whole second of the recording clock.
    pub fn system_tour() -> AudioPattern {
        AudioPattern::chime(Some(Clicks { epoch: 0.0, period: 1.0 }))
    }

    /// Only the clicks, with silence between.
    pub fn clicks(clicks: Clicks, channels: usize) -> AudioPattern {
        AudioPattern::new(channels, move |_, clock, _| clicks.value(clock).unwrap_or(0.0))
    }

    /// Silence, as a muted microphone gives.
    pub fn silence(channels: usize) -> AudioPattern {
        AudioPattern::new(channels, |_, _, _| 0.0)
    }
}

/// How a scripted source delivers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioPacing {
    /// Chunks arrive as their moment passes, the pattern's zero at the clock's reading at `start`.
    Realtime,
    /// Every chunk of the first `seconds` arrives from `start` itself, the pattern's zero at
    /// `origin` seconds on the recording clock.
    Fixed { origin: f64, seconds: f64 },
}

/// Sound from a pattern (Swift `ScriptedAudioSource`).
pub struct ScriptedAudioSource {
    pub pattern: AudioPattern,
    pacing: AudioPacing,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ScriptedAudioSource {
    pub const CHUNK_FRAMES: usize = 480;

    pub fn new(pattern: AudioPattern, pacing: AudioPacing) -> ScriptedAudioSource {
        ScriptedAudioSource { pattern, pacing, running: Arc::default(), thread: None }
    }

    /// The microphones a scripted instance offers. None is a real device.
    pub fn microphones() -> Vec<MicrophoneDevice> {
        vec![
            MicrophoneDevice { id: "scripted.microphone".into(), name: "Test Microphone".into() },
            MicrophoneDevice { id: "scripted.interface".into(), name: "Test Interface, input 1 of 2".into() },
        ]
    }

    /// The scripted microphone an id names: the tour in one channel, or on the interface the same
    /// voice in the left of two. Any other id gets the first, as a missing device falls back.
    pub fn microphone(id: Option<&str>, pacing: AudioPacing) -> ScriptedAudioSource {
        let pattern = if id == Some("scripted.interface") {
            AudioPattern::voice(Some((4.0, 9.0)), 12.0, true)
        } else {
            AudioPattern::microphone_tour()
        };
        ScriptedAudioSource::new(pattern, pacing)
    }

    /// The chunk of `frames` samples starting at sample `index` after `origin`.
    pub fn chunk(pattern: &AudioPattern, origin: f64, index: usize, frames: usize) -> AudioChunk {
        let rate = pattern.rate;
        let channels = (0..pattern.channels)
            .map(|c| {
                (0..frames)
                    .map(|i| {
                        let t = (index + i) as f64 / rate;
                        (pattern.sample)(t, origin + t, c)
                    })
                    .collect()
            })
            .collect();
        AudioChunk { time: origin + index as f64 / rate, rate, channels }
    }
}

impl AudioSource for ScriptedAudioSource {
    fn start(&mut self, deliver: ChunkSink) -> Result<(), AudioUnavailable> {
        match self.pacing {
            AudioPacing::Fixed { origin, seconds } => {
                let total = (seconds * self.pattern.rate) as usize;
                let mut index = 0;
                while index < total {
                    let n = Self::CHUNK_FRAMES.min(total - index);
                    deliver(Self::chunk(&self.pattern, origin, index, n));
                    index += n;
                }
            }
            AudioPacing::Realtime => {
                let origin = clock_now();
                let pattern = self.pattern.clone();
                self.running.store(true, Ordering::SeqCst);
                let running = self.running.clone();
                self.thread = Some(std::thread::spawn(move || {
                    let mut made = 0usize;
                    while running.load(Ordering::SeqCst) {
                        let due = ((clock_now() - origin) * pattern.rate) as usize;
                        while due.saturating_sub(made) >= Self::CHUNK_FRAMES {
                            deliver(Self::chunk(&pattern, origin, made, Self::CHUNK_FRAMES));
                            made += Self::CHUNK_FRAMES;
                        }
                        std::thread::sleep(Duration::from_millis(10));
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

impl Drop for ScriptedAudioSource {
    fn drop(&mut self) {
        self.stop();
    }
}
