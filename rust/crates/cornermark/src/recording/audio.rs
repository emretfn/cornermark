//! The sound a recording takes (Swift `RecordingController.audio(for:)`, `MicrophoneHearing`,
//! `MicrophoneLevelLog`, `LevelMeterView`): the Microphone track and the System audio track, where
//! their sources come from, the microphone's level and silence for the control bar and the Audio
//! pane, and where the tracks are written beside a video.
//!
//! A scripted (isolated) instance takes its sound from formulas: no real device is opened and no
//! permission is asked for, as in Swift's scripted environment.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_core::audio_level::{AudioLevel, MicrophoneSilence};
use cornermark_platform::DeviceAccess;
use cornermark_record::FrameSource;
use cornermark_record::audio::{
    AudioChunk, AudioPacing, AudioPattern, AudioSource, LiveMicrophone, MicrophoneDevice, ScriptedAudioSource, clock_now,
};
use cornermark_record::track::TrackKind;

/// Makes the microphone source for a device id (`None` = the system default).
pub type MakeMicrophone = Arc<dyn Fn(Option<String>) -> Option<Box<dyn AudioSource>> + Send + Sync>;
/// The system audio that goes with a frame source.
pub type MakeSystemAudio = Arc<dyn Fn(&mut dyn FrameSource) -> Option<Box<dyn AudioSource>> + Send + Sync>;

/// Shows the system's microphone prompt and hands the answer to the callback.
pub type RequestMicrophone = Arc<dyn Fn(Box<dyn FnOnce(bool) + Send>) + Send + Sync>;

/// Where a recording's sound comes from (Swift `AppEnvironment`'s microphone and system audio parts).
#[derive(Clone)]
pub struct AudioServices {
    /// Read without asking.
    pub microphone_access: Arc<dyn Fn() -> DeviceAccess + Send + Sync>,
    pub microphones: Arc<dyn Fn() -> Vec<MicrophoneDevice> + Send + Sync>,
    pub microphone: MakeMicrophone,
    pub system_audio: MakeSystemAudio,
    /// Shows the system's microphone prompt and hands back the answer. Only a person turning the
    /// microphone on, with the explanation on screen, leads here.
    pub request_microphone: RequestMicrophone,
    /// How a finished MP4's Microphone track is cleaned before the mix (Swift `cleanVoice`), so a
    /// test can make it fail.
    pub clean_voice: Arc<cornermark_record::mix::CleanVoice>,
    /// Starts cleaning a Record Project's Microphone track as the recording ends (Swift
    /// `VideoEditorWindowController.prepareVoiceCleanup`), so a test can watch it.
    pub prepare_voice: PrepareVoice,
}

/// Starts cleaning the Microphone track of `project`, just saved into `folder`, in the background.
pub type PrepareVoice = Arc<dyn Fn(&cornermark_core::project::RecordingProject, &Path) + Send + Sync>;

/// A debug build run by the verify skill (`CORNERMARK_ISOLATED_ROOT`).
pub fn isolated() -> bool {
    cfg!(debug_assertions) && std::env::var_os(crate::settings::ISOLATED_ROOT).is_some()
}

impl AudioServices {
    /// The real microphone and the stream's (or loopback's) system audio.
    pub fn live() -> AudioServices {
        AudioServices {
            microphone_access: Arc::new(cornermark_platform::microphone_access),
            microphones: Arc::new(LiveMicrophone::devices),
            microphone: Arc::new(|id| Some(Box::new(LiveMicrophone::new(id)) as Box<dyn AudioSource>)),
            system_audio: Arc::new(|source| source.system_audio()),
            request_microphone: Arc::new(cornermark_platform::audio::request_microphone_access),
            clean_voice: Arc::new(cornermark_record::mix::clean_recording_voice),
            prepare_voice: Arc::new(cornermark_video::sound::prepare_voice_cleanup),
        }
    }

    /// Sound from scripts (Swift `ScriptedAudioSource`): the test microphones, the voice tour and the
    /// chime; access reads as allowed and is never asked for.
    pub fn scripted() -> AudioServices {
        AudioServices {
            microphone_access: Arc::new(|| DeviceAccess::Allowed),
            microphones: Arc::new(ScriptedAudioSource::microphones),
            microphone: Arc::new(|id| {
                Some(Box::new(ScriptedAudioSource::microphone(id.as_deref(), AudioPacing::Realtime)) as Box<dyn AudioSource>)
            }),
            system_audio: Arc::new(|_| {
                Some(Box::new(ScriptedAudioSource::new(AudioPattern::system_tour(), AudioPacing::Realtime)) as Box<dyn AudioSource>)
            }),
            request_microphone: Arc::new(|done| {
                eprintln!("cornermark: microphone access request refused: a scripted instance never asks");
                done(false)
            }),
            clean_voice: Arc::new(cornermark_record::mix::clean_recording_voice),
            prepare_voice: Arc::new(cornermark_video::sound::prepare_voice_cleanup),
        }
    }

    /// Scripted in an isolated debug instance, live otherwise.
    pub fn for_this_instance() -> AudioServices {
        if isolated() { AudioServices::scripted() } else { AudioServices::live() }
    }
}

/// `.Cornermark Recording … .mic.m4a` beside `film`: where a video's sound track is written while
/// recording, hidden until it is mixed into the video (Swift `RecordingOutput.audioFile`).
pub fn track_file(kind: TrackKind, film: &Path) -> PathBuf {
    let name = match kind {
        TrackKind::Microphone => "mic.m4a",
        TrackKind::System => "system.m4a",
    };
    let base = film.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    film.with_file_name(format!(".{base}.{name}"))
}

/// Where a video's sound is mixed into a copy of it, hidden beside it (Swift `RecordingOutput.mixingFile`).
pub fn mixing_file(film: &Path) -> PathBuf {
    let base = film.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    film.with_file_name(format!(".{base}.mixing.mp4"))
}

/// What the control bar shows of the microphone (Swift `MicrophoneStatus`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicrophoneStatus {
    pub level: AudioLevel,
    /// No sound for [`MicrophoneSilence::DELAY`] seconds: muted, its volume at zero, or no longer sending.
    pub is_silent: bool,
    pub quiet_for: f64,
}

#[derive(Debug)]
struct Hearing {
    silence: MicrophoneSilence,
    level: AudioLevel,
    paused: bool,
}

/// The microphone's latest level and its silence, written on the sound's thread and read on any
/// other (Swift `MicrophoneHearing`). Cheap to clone; clones share it.
#[derive(Clone, Debug)]
pub struct MicrophoneHearing(Arc<Mutex<Hearing>>);

impl MicrophoneHearing {
    pub fn new(start: f64) -> MicrophoneHearing {
        MicrophoneHearing(Arc::new(Mutex::new(Hearing {
            silence: MicrophoneSilence::new(start),
            level: AudioLevel::SILENCE,
            paused: false,
        })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Hearing> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn hear(&self, level: AudioLevel, end: f64) {
        let mut h = self.lock();
        h.level = level;
        if !h.paused {
            h.silence.hear(level, end);
        }
    }

    pub fn hear_chunk(&self, chunk: &AudioChunk) {
        self.hear(chunk.level(), chunk.end());
    }

    /// While paused nothing is recorded, so silence is not a problem.
    pub fn set_paused(&self, paused: bool) {
        self.lock().paused = paused;
    }

    /// Starts the wait for silence over.
    pub fn restart(&self, time: f64) {
        self.lock().silence.restart(time);
    }

    pub fn status(&self, now: f64) -> MicrophoneStatus {
        let h = self.lock();
        MicrophoneStatus {
            level: if h.paused { AudioLevel::SILENCE } else { h.level },
            is_silent: !h.paused && h.silence.is_silent(now),
            quiet_for: (now - h.silence.last_sound()).max(0.0),
        }
    }

    /// The status now, on the recording clock.
    pub fn now(&self) -> MicrophoneStatus {
        self.status(clock_now())
    }
}

/// One line a second while recording, so a live run shows what the microphone sent: its rate and
/// channels as read, and how loud it was (Swift `MicrophoneLevelLog`).
#[derive(Default)]
pub struct MicrophoneLevelLog {
    window_end: Option<f64>,
    squares: f64,
    samples: usize,
    peak: f32,
    chunks: usize,
}

impl MicrophoneLevelLog {
    pub fn add(&mut self, chunk: &AudioChunk) {
        let level = chunk.level();
        let count = chunk.frames() * chunk.channels.len();
        self.squares += f64::from(level.rms * level.rms) * count as f64;
        self.samples += count;
        self.peak = self.peak.max(level.peak);
        self.chunks += 1;
        let end = self.window_end.unwrap_or(chunk.time);
        if chunk.end() < end {
            return;
        }
        let rms = (self.squares / self.samples.max(1) as f64).sqrt() as f32;
        eprintln!(
            "cornermark: recording microphone level rate={} channels={} chunks={} rmsDb={:.1} peakDb={:.1} clock={:.3}",
            chunk.rate as i64,
            chunk.channels.len(),
            self.chunks,
            AudioLevel::decibels(rms),
            AudioLevel::decibels(self.peak),
            chunk.end()
        );
        *self = MicrophoneLevelLog { window_end: Some(chunk.end() + 1.0), ..MicrophoneLevelLog::default() };
    }
}

/// What a level meter shows (Swift `LevelMeterView`): it rises at once and falls a whole meter in
/// 0.6 s, so a voice reads as a steady movement rather than a flicker.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelMeter {
    /// 0 to 1 of the meter's width.
    pub shown: f32,
    /// The decibels a screen reader says, once a level arrived.
    pub decibels: Option<i32>,
    last: Option<f64>,
}

impl LevelMeter {
    pub fn show(&mut self, level: AudioLevel, now: f64) {
        let target = level.meter_fraction();
        let elapsed = self.last.map_or(1.0, |l| (now - l).clamp(0.0, 1.0));
        self.last = Some(now);
        self.shown = target.max(self.shown - (elapsed / 0.6) as f32);
        self.decibels = Some(AudioLevel::decibels_above(level.rms, -60.0).round() as i32);
    }

    /// Empty at once, as when the microphone stops.
    pub fn reset(&mut self) {
        *self = LevelMeter::default();
    }
}

/// The recording panel's microphone toggle: reads access without asking, and asks only when the
/// toggle is turned on while the system has not asked yet (Swift `RecordingSourceToggles.request`).
pub struct MicrophoneAccess(pub AudioServices);

impl super::sources::SourceAccess for MicrophoneAccess {
    fn answer(&self) -> Option<super::sources::PermissionAnswer> {
        use super::sources::PermissionAnswer as A;
        Some(match (self.0.microphone_access)() {
            DeviceAccess::Allowed => A::Allowed,
            DeviceAccess::Denied => A::Denied,
            DeviceAccess::NotAsked => A::NotAsked,
        })
    }

    fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
        (self.0.request_microphone)(done)
    }
}

/// The recording panel's system audio toggle: it needs nothing beyond Screen Recording.
pub struct SystemAudioAccess;

impl super::sources::SourceAccess for SystemAudioAccess {
    fn answer(&self) -> Option<super::sources::PermissionAnswer> {
        None
    }

    fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true)
    }
}
