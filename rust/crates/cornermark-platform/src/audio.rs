//! The sound side of the Recording sources and Media boundaries (Swift `AudioSource.swift`,
//! `AudioTrackWriter.swift`, `AudioMix.swift`'s `AudioMux`):
//!
//! - [`AacWriter`]: one sound track as AAC in an M4A file (AVAssetWriter; Media Foundation's AAC encoder).
//! - [`read_audio`]: every sample of a file's first sound track, decoded the way a player does.
//! - [`mux`]: a video's pictures copied as they are, with one mixed AAC track added.
//! - [`open_microphone`], [`microphones`], [`request_microphone_access`]: the live microphone.
//! - [`open_system_audio`]: what the computer plays, where it is not part of the screen stream
//!   (Windows WASAPI loopback; on macOS the `SCStream` delivers it, see [`crate::stream`]).
//! - [`Output`]: sound played on the default output device (CoreAudio's default output unit;
//!   WASAPI shared-mode render), for the video editor's preview.
//!
//! Nothing here asks for a permission except [`request_microphone_access`], which only the live
//! app calls when someone turns the microphone on. [`open_microphone`] reads the answer first and
//! opens nothing without it.

use std::path::Path;

pub use crate::media::MediaError;

/// How a sound track is encoded (Swift `AudioTrackWriter.prepare`).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSettings {
    pub rate: u32,
    /// 1 or 2.
    pub channels: u32,
    /// Bits a second: 96 000 for mono, 160 000 for stereo (Swift).
    pub bit_rate: u32,
    pub real_time: bool,
    /// Close a fragment this often (macOS), so a crash leaves a readable track.
    pub fragment_seconds: Option<f64>,
}

/// One sound track being written. Samples follow on without gaps; the first is at time 0.
pub struct AacWriter(super::os::audio::Writer);

impl AacWriter {
    /// Starts a file at `path`, replacing one already there.
    pub fn create(path: &Path, settings: &AudioSettings) -> Result<AacWriter, MediaError> {
        super::os::audio::Writer::create(path, settings).map(AacWriter)
    }

    /// Appends interleaved samples (`channels` per frame), where 1 is full scale.
    pub fn append(&mut self, interleaved: &[f32]) -> Result<(), MediaError> {
        self.0.append(interleaved)
    }

    /// Writes the end of the file and waits for it.
    pub fn finish(self) -> Result<(), MediaError> {
        self.0.finish()
    }

    /// Stops writing and deletes the file.
    pub fn cancel(self) {
        self.0.cancel()
    }
}

/// A sound file as decoded samples.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAudio {
    pub rate: f64,
    /// One array per channel, the encoder's delay removed.
    pub channels: Vec<Vec<f32>>,
    /// Whether the track is AAC.
    pub is_aac: bool,
}

impl DecodedAudio {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn duration(&self) -> f64 {
        if self.rate > 0.0 { self.frames() as f64 / self.rate } else { 0.0 }
    }
}

/// Every sample of the first sound track of `path`.
pub fn read_audio(path: &Path) -> Result<DecodedAudio, MediaError> {
    if !path.exists() {
        return Err(MediaError::Failed(format!("{} does not exist", path.display())));
    }
    super::os::audio::read_audio(path)
}

/// Copies the pictures of `video` as they are into `output` and adds one AAC track (48 kHz stereo,
/// 160 kbit/s, Swift `AudioMixReader.aacSettings`) holding `stereo`, interleaved left/right at 48 kHz.
pub fn mux(video: &Path, stereo: &[f32], output: &Path) -> Result<(), MediaError> {
    let _ = std::fs::remove_file(output);
    super::os::audio::mux(video, stereo, output)
}

/// A run of sound from a live device. `time_ns` is the first sample's moment on the host clock,
/// the clock the screen stream stamps its pictures on.
#[derive(Clone, Debug, PartialEq)]
pub struct PcmPacket {
    pub time_ns: i64,
    pub rate: f64,
    /// One array per channel, all the same length.
    pub channels: Vec<Vec<f32>>,
}

/// Where live sound goes, on a thread of the device's choosing.
pub type OnPacket = Box<dyn Fn(PcmPacket) + Send + Sync>;

/// A microphone the system lists. Listing needs no permission and shows no prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// Why live sound could not start (Swift `AudioUnavailable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    NotPermitted,
    NoDevice,
    Failed(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::NotPermitted => f.write_str("notPermitted"),
            CaptureError::NoDevice => f.write_str("noDevice"),
            CaptureError::Failed(m) => write!(f, "failed({m})"),
        }
    }
}

/// Live sound being read. Dropping it stops it too.
pub struct Capture(super::os::audio::Capture);

impl Capture {
    /// The device's name, for the log.
    pub fn name(&self) -> String {
        self.0.name()
    }

    /// Stops reading; no packet arrives after this returns.
    pub fn stop(self) {
        self.0.stop()
    }
}

/// The microphones the system has now.
pub fn microphones() -> Vec<Device> {
    super::os::audio::microphones()
}

/// Opens microphone `id`, or the system's default input for `None` or an id no device has. Reads
/// the permission first and opens nothing without it: this never shows the system prompt.
pub fn open_microphone(id: Option<&str>, on_packet: OnPacket) -> Result<Capture, CaptureError> {
    if crate::microphone_access() != crate::DeviceAccess::Allowed {
        return Err(CaptureError::NotPermitted);
    }
    super::os::audio::open_microphone(id, on_packet).map(Capture)
}

/// What the computer plays, where the screen stream does not carry it (Windows). macOS answers
/// `Failed`: its system audio comes with the screen stream.
pub fn open_system_audio(on_packet: OnPacket) -> Result<Capture, CaptureError> {
    super::os::audio::open_system_audio(on_packet).map(Capture)
}

/// Shows the system's microphone prompt (macOS) and calls `done` with the answer, on any thread.
/// Only the live app calls it, when someone turns the microphone on. Windows has no prompt for
/// desktop apps: it answers with the current setting.
pub fn request_microphone_access(done: Box<dyn FnOnce(bool) + Send>) {
    super::os::audio::request_microphone_access(done)
}

/// The host clock now, in nanoseconds (the clock of [`PcmPacket::time_ns`] and the stream's pictures).
pub fn host_clock_ns() -> i64 {
    super::os::audio::host_clock_ns()
}

/// Fills interleaved stereo frames on the output device's thread, silence where it has none.
pub type RenderSound = Box<dyn FnMut(&mut [f32]) + Send>;

/// Sound playing on the system's default output device, pulled from a [`RenderSound`] as the
/// device needs it. Playing needs no permission. Dropping it stops it.
pub struct Output(#[allow(dead_code)] super::os::audio::Output);

impl Output {
    /// Starts the default output device at `rate` frames a second, stereo, 32-bit float.
    pub fn open(rate: u32, render: RenderSound) -> Result<Output, MediaError> {
        super::os::audio::Output::open(rate, render).map(Output)
    }
}

/// The system's voice isolation, offline, behind Noise removal (Swift `NoiseRemoval`): Apple's
/// sound isolation audio unit (`AUSoundIsolation`, macOS 13 and later; the high-quality voice
/// model from macOS 15) with its wet/dry mix at 100 %, so it answers only the voice. Windows has
/// none, so [`SoundIsolation::new`] fails there and Noise removal uses RNNoise instead
/// (`cornermark_record::rnnoise`, W4).
///
/// It is fed sound, then asked for as many frames as it can answer, `latency` frames late. The
/// unit is not deterministic from one run to the next (F1), so its answer is checked by what it
/// does to noise and voice, not sample by sample.
pub struct SoundIsolation(super::os::audio::SoundIsolation);

impl SoundIsolation {
    /// Whether this system has the unit.
    pub fn available() -> bool {
        super::os::audio::SoundIsolation::available()
    }

    /// A unit for `channels` channels at `rate`, answering at most `max_frames` frames a call.
    pub fn new(channels: usize, rate: f64, max_frames: usize) -> Result<SoundIsolation, MediaError> {
        super::os::audio::SoundIsolation::new(channels, rate, max_frames).map(SoundIsolation)
    }

    /// How many frames late its answer comes.
    pub fn latency(&self) -> usize {
        self.0.latency()
    }

    /// Queues the next frames of every channel.
    pub fn feed(&mut self, channels: &[&[f32]]) {
        self.0.feed(channels)
    }

    /// The next `frames` frames of its answer, written into the start of each channel of `out`.
    /// False when the unit failed, or wanted more sound than it was fed.
    pub fn render(&mut self, frames: usize, out: &mut [Vec<f32>]) -> bool {
        self.0.render(frames, out)
    }
}
