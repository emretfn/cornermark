//! Recording to MP4 (R1; Swift `RecordingController`, `RecordingOutput`, `AppCoordinator.startRecording`).
//!
//! A recording starts from the recording overlay (the capture overlay with the Record intent:
//! pick an area, Return records it) or from `cornermark://record?…&style=video`. Screen Recording
//! is read without asking; without it the permission window opens. The [`Recordings`] controller
//! prepares the frame source (so the area is known), counts down when the settings ask for it, then
//! films through [`cornermark_record::Recorder`] into `Cornermark Recording <date> at <time>.mp4` in
//! the save folder. The control bar's stop button, the record shortcut again, or `record/stop` end it.
//!
//! The control bar, the countdown and the dimming ([`controls`]) are excluded from capture, and a
//! display stream leaves out every window of this process, so none of them is in the video.
//!
//! Only `style=video` records here. A project (R7) and a GIF (R6) report "not available yet".
//!
//! Sound ([`audio`], R3): with the microphone or system audio on in Settings > Audio, the
//! Microphone track and the System audio track are written beside the video as hidden M4A files,
//! then mixed into the finished MP4 and removed. A microphone without access is left out with a
//! notice; nothing here ever asks for it.

pub mod audio;
pub mod controls;
pub mod self_test;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use cornermark_core::geometry::Rect;
use cornermark_l10n::{tr, tr_args};
use cornermark_record::audio::clock_now;
use cornermark_record::synthetic::{DISPLAY_FRAME, Pacing, SyntheticFrameSource};
use cornermark_record::writer::RecordingWriter;
use cornermark_record::{
    AudioRecording, Encoders, FrameSource, PixelDensity, Recorder, RecordingError, RecordingOptions, RecordingTarget as SourceTarget,
    ScreenFrameSource, SystemEncoders, TrackKind, exclusion::ContentExclusion,
};

use crate::dispatch::{Feature, Outcome};
use crate::hud::Hud;
use crate::settings::{RecordingPreferences, SharedStore, lock};
use crate::url_action::{RecordingStyle, RecordingTarget};

/// Where a recording is in its life (Swift `RecordingController.Phase`, without pause and voice
/// cleaning, which R2 and R3 add).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// The source is being prepared, so the area is not known yet.
    Starting,
    CountingDown(i64),
    Recording,
    Stopping,
}

impl Phase {
    /// A file is open and growing.
    pub fn is_running(self) -> bool {
        self == Phase::Recording
    }
}

/// What the controls and the menu bar show (Swift `RecordingStatus`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub seconds: f64,
    /// What the pictures show, in global points (y up), once the source knows.
    pub area: Option<Rect>,
    /// Whether the area is darkened around (an area recording with Dim outside on).
    pub dims: bool,
    /// The recording has a microphone, from the moment it is prepared, so the bar has its room from the start.
    pub hears_microphone: bool,
    /// The microphone's level and silence while it records.
    pub microphone: Option<audio::MicrophoneStatus>,
}

impl Status {
    /// `1:05`, `1:02:03` (Swift `ImageOutput.durationText`), in the language's digits.
    pub fn time_text(&self) -> String {
        duration_text(self.seconds)
    }

    /// The words a screen reader says for the indicator.
    pub fn spoken(&self) -> String {
        let time = self.time_text();
        match self.phase {
            Phase::CountingDown(n) => tr_args("Recording starts in {count}", &[("count", n.into())]),
            Phase::Recording => tr_args("Recording, {time}", &[("time", time.into())]),
            Phase::Starting => tr("Preparing to record"),
            Phase::Stopping => tr("Saving recording"),
            Phase::Idle => tr("Not recording"),
        }
    }
}

/// `m:ss`, or `h:mm:ss` from an hour on.
pub fn duration_text(seconds: f64) -> String {
    let s = if seconds.is_finite() { seconds.max(0.0) as i64 } else { 0 };
    let n = crate::capture::overlay::readout_number;
    let two = |v: i64| if v < 10 { format!("{}{}", n(0), n(v)) } else { n(v) };
    if s >= 3600 { format!("{}:{}:{}", n(s / 3600), two(s / 60 % 60), two(s % 60)) } else { format!("{}:{}", n(s / 60), two(s % 60)) }
}

/// `Cornermark Recording 2026-11-03 at 14.05.09` (Swift `RecordingOutput.folderName`).
pub fn base_name(now: [i32; 6]) -> String {
    let [y, mo, d, h, mi, s] = now;
    format!("Cornermark Recording {y:04}-{mo:02}-{d:02} at {h:02}.{mi:02}.{s:02}")
}

/// A finished file that never overwrites: " 2", " 3" … (Swift `RecordingOutput.uniqueFile`).
pub fn unique_file(folder: &Path, now: [i32; 6], extension: &str) -> PathBuf {
    let base = base_name(now);
    let mut path = folder.join(format!("{base}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{base} {n}.{extension}"));
        n += 1;
    }
    path
}

/// The settings as the recorder takes them (Swift `RecordingPreferences.options(for:)`).
pub fn options(p: &RecordingPreferences, style: RecordingStyle) -> RecordingOptions {
    use crate::settings::{PixelDensity as Density, SizeLimit, VideoQuality};
    RecordingOptions {
        fps: p.fps.clamp(1, 240) as u32,
        shows_cursor: style != RecordingStyle::Editing && p.show_cursor,
        bits_per_pixel: match p.quality {
            VideoQuality::High => 0.2,
            VideoQuality::Medium => 0.1,
            VideoQuality::Low => 0.05,
        },
        density: if p.density == Density::Standard { PixelDensity::Standard } else { PixelDensity::Retina },
        limit: match p.limit {
            SizeLimit::None => None,
            SizeLimit::Uhd => Some((3840.0, 2160.0)),
            SizeLimit::Qhd => Some((2560.0, 1440.0)),
            SizeLimit::FullHd => Some((1920.0, 1080.0)),
            SizeLimit::Hd => Some((1280.0, 720.0)),
        },
        exclusion: ContentExclusion { hides_notifications: p.hide_notifications, hides_desktop_icons: p.hide_desktop_icons },
    }
}

fn source_target(target: RecordingTarget) -> SourceTarget {
    match target {
        RecordingTarget::Window(id) => SourceTarget::Window(id),
        RecordingTarget::Display { display, area } => SourceTarget::Display { display, area },
    }
}

/// Makes the frame source for a target, or says why it will not record it.
pub type MakeSource = Arc<dyn Fn(RecordingTarget, &RecordingOptions) -> Result<Box<dyn FrameSource>, String> + Send + Sync>;

/// What a recording reaches outside the app. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    pub frame_source: MakeSource,
    pub encoders: Arc<dyn Encoders>,
    /// Whether Screen Recording is granted, read without asking.
    pub screen_permission: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Explains the missing permission (the permission window).
    pub ask_permission: Arc<dyn Fn() + Send + Sync>,
    /// The local time now, for the file's name.
    pub now: Arc<dyn Fn() -> [i32; 6] + Send + Sync>,
    /// The save folder when Settings names none.
    pub default_folder: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    /// Seconds between countdown numbers (Swift `countdownTick`; scripted runs shorten it).
    pub countdown_tick: Duration,
    /// Shows a short message (the HUD).
    pub notice: Arc<dyn Fn(Hud) + Send + Sync>,
    /// Where the Microphone track and the System audio track come from.
    pub audio: audio::AudioServices,
}

/// The synthetic display an isolated instance films (Swift `isolatedFrameSource`): display 1 only,
/// never a window (the recording test window arrives with R7).
pub fn isolated_source(target: RecordingTarget, options: &RecordingOptions) -> Result<Box<dyn FrameSource>, String> {
    match target {
        RecordingTarget::Window(_) => Err("this instance has no test window, send record/test-window first".into()),
        RecordingTarget::Display { display: Some(id), .. } if id != 1 => Err(format!("display {id} is not the fixture display")),
        RecordingTarget::Display { area, .. } => {
            Ok(Box::new(SyntheticFrameSource::new(DISPLAY_FRAME, 1.0, area, options.clone(), Pacing::Realtime)))
        }
    }
}

impl Services {
    /// ScreenCaptureKit and the native encoder. In a debug build run with
    /// `CORNERMARK_ISOLATED_ROOT` (the verify skill), the synthetic display instead, saving into
    /// `<root>/saved`, so a scripted instance never films the developer's screen.
    pub fn live(ask_permission: Arc<dyn Fn() + Send + Sync>, notice: Arc<dyn Fn(Hud) + Send + Sync>) -> Services {
        let isolated = cfg!(debug_assertions).then(|| std::env::var_os(crate::settings::ISOLATED_ROOT)).flatten().map(PathBuf::from);
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        let (frame_source, folder, permission): (MakeSource, PathBuf, Arc<dyn Fn() -> bool + Send + Sync>) = match isolated {
            Some(root) => (Arc::new(isolated_source), root.join("saved"), Arc::new(|| true)),
            None => (
                Arc::new(|target, options| {
                    Ok(Box::new(ScreenFrameSource::new(source_target(target), options.clone())) as Box<dyn FrameSource>)
                }),
                home.join("Desktop"),
                Arc::new(cornermark_platform::screen_capture_allowed),
            ),
        };
        Services {
            frame_source,
            encoders: Arc::new(SystemEncoders),
            screen_permission: permission,
            ask_permission,
            now: Arc::new(cornermark_platform::local_now),
            default_folder: Arc::new(move || folder.clone()),
            countdown_tick: Duration::from_secs(1),
            notice,
            audio: audio::AudioServices::for_this_instance(),
        }
    }
}

/// Hears every change of [`Status`] (phase, area). Called on the thread that made the change.
pub type Listener = Arc<dyn Fn(Status) + Send + Sync>;

/// What the log says of a recording's sound.
#[derive(Clone, Debug)]
struct Sound {
    microphone: String,
    kind: &'static str,
    mono: bool,
}

impl Default for Sound {
    fn default() -> Sound {
        Sound { microphone: "none".into(), kind: "none", mono: false }
    }
}

#[derive(Default)]
struct State {
    phase: Option<Phase>,
    area: Option<Rect>,
    dims: bool,
    writer: Option<Arc<RecordingWriter>>,
    recorder: Option<Arc<Mutex<Recorder>>>,
    /// The microphone's level and silence, while a recording has one.
    hearing: Option<audio::MicrophoneHearing>,
    /// For the log: the microphone's name and where the sound comes from.
    sound: Sound,
    /// A stop before the first frame with no countdown still records (Swift `stopRequested`).
    stop_requested: bool,
    /// A stop during the countdown ends it with no file (Swift `cancelRequested`).
    cancel_requested: bool,
    last_saved: Option<PathBuf>,
}

/// Starts and stops the one recording the app may have at a time. Cheap to clone.
#[derive(Clone)]
pub struct Recordings(Arc<Inner>);

impl std::fmt::Debug for Recordings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Recordings({:?})", self.status().phase)
    }
}

struct Inner {
    services: Services,
    settings: SharedStore,
    state: Mutex<State>,
    listeners: Mutex<Vec<Listener>>,
    me: OnceLock<Weak<Inner>>,
}

impl Recordings {
    pub fn new(settings: SharedStore, services: Services) -> Recordings {
        let inner = Arc::new(Inner { services, settings, state: Mutex::default(), listeners: Mutex::default(), me: OnceLock::new() });
        inner.me.set(Arc::downgrade(&inner)).ok();
        Recordings(inner)
    }

    /// Calls `listener` on every change from now on.
    pub fn listen(&self, listener: Listener) {
        self.0.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(listener);
    }

    pub fn status(&self) -> Status {
        let s = self.0.lock();
        let phase = s.phase.unwrap_or(Phase::Idle);
        Status {
            phase,
            seconds: s.writer.as_ref().map_or(0.0, |w| w.seconds()),
            area: s.area,
            dims: s.dims,
            hears_microphone: s.hearing.is_some(),
            microphone: s.hearing.as_ref().filter(|_| phase.is_running()).map(audio::MicrophoneHearing::now),
        }
    }

    /// The menu bar's record item stops a recording while this is true (Swift `isRecording`).
    pub fn is_recording(&self) -> bool {
        self.status().phase != Phase::Idle
    }

    /// The file the last recording saved.
    pub fn last_saved(&self) -> Option<PathBuf> {
        self.0.lock().last_saved.clone()
    }

    /// Starts recording `target` (Swift `AppCoordinator.startRecording` + `RecordingController.start`).
    pub fn start(&self, target: RecordingTarget, style: RecordingStyle) -> Outcome {
        let inner = &self.0;
        if style != RecordingStyle::Video {
            eprintln!("cornermark: recording refused: style {style:?} arrives with a later ticket");
            return Outcome::NotAvailableYet(Feature::Recording);
        }
        if inner.lock().phase.is_some() {
            eprintln!("cornermark: recording refused: one is already running");
            return Outcome::Done;
        }
        if !(inner.services.screen_permission)() {
            (inner.services.ask_permission)();
            return Outcome::Done;
        }
        let preferences = lock(&inner.settings).value().recording.clone();
        let settings_folder = lock(&inner.settings).value().resolved_save_folder(&(inner.services.default_folder)());
        let options = options(&preferences, style);
        let mut source = match (inner.services.frame_source)(target, &options) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("cornermark: recording refused: {e}");
                (inner.services.notice)(Hud::warning(&tr("Recording not allowed")));
                return Outcome::Done;
            }
        };
        if let Err(e) = std::fs::create_dir_all(&settings_folder) {
            eprintln!("cornermark: recording refused: cannot create the folder: {e}");
            (inner.services.notice)(Hud::warning(&tr("Could not save the recording")));
            return Outcome::Done;
        }
        let path = unique_file(&settings_folder, (inner.services.now)(), "mp4");
        let (microphone, system, hearing, sound) = inner.sound(&preferences.audio, &mut *source, &path);
        let mut recorder = Recorder::new(source, inner.services.encoders.clone(), &path, options.bits_per_pixel);
        if let Some(m) = microphone {
            recorder = recorder.with_microphone(m);
        }
        if let Some(s) = system {
            recorder = recorder.with_system_audio(s);
        }
        {
            let mut s = inner.lock();
            *s = State {
                phase: Some(Phase::Starting),
                dims: preferences.dim_outside && matches!(target, RecordingTarget::Display { area: Some(_), .. }),
                recorder: Some(Arc::new(Mutex::new(recorder))),
                hearing,
                sound,
                last_saved: s.last_saved.take(),
                ..State::default()
            };
        }
        inner.changed();
        let me = inner.me();
        let countdown = preferences.countdown;
        std::thread::spawn(move || me.launch(countdown, options.fps));
        Outcome::Done
    }

    /// Ends the recording (Swift `stop`): a running one is saved, a countdown is cancelled, and a
    /// stop while the source is being prepared still records once it is ready.
    pub fn stop(&self) -> Outcome {
        let inner = &self.0;
        let phase = inner.lock().phase;
        match phase {
            Some(Phase::Recording) => {
                let me = inner.me();
                std::thread::spawn(move || me.finish());
            }
            Some(Phase::Starting) => inner.lock().stop_requested = true,
            Some(Phase::CountingDown(_)) => inner.lock().cancel_requested = true,
            _ => eprintln!("cornermark: recording refused: nothing is recording"),
        }
        Outcome::Done
    }
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn me(&self) -> Arc<Inner> {
        self.me.get().and_then(Weak::upgrade).expect("the controller outlives its work")
    }

    fn status(&self) -> Status {
        Recordings(self.me()).status()
    }

    fn changed(&self) {
        let status = self.status();
        let listeners = self.listeners.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for l in listeners {
            l(status);
        }
    }

    fn set_phase(&self, phase: Phase) {
        self.lock().phase = Some(phase);
        self.changed();
    }

    fn recorder(&self) -> Option<Arc<Mutex<Recorder>>> {
        self.lock().recorder.clone()
    }

    /// Prepares the source, counts down when asked, then films (Swift `launch`). Its own thread.
    fn launch(self: Arc<Inner>, countdown: i64, fps: u32) {
        let Some(recorder) = self.recorder() else { return };
        let name = recorder.lock().unwrap_or_else(|e| e.into_inner()).output().file_name().map(|n| n.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        let prepared = recorder.lock().unwrap_or_else(|e| e.into_inner()).prepare();
        let format = match prepared {
            Ok(f) => f,
            Err(e) => return self.failed_to_start(e),
        };
        let area = recorder.lock().unwrap_or_else(|e| e.into_inner()).point_area();
        {
            let mut s = self.lock();
            s.area = Some(area);
            if s.stop_requested && countdown > 0 {
                s.cancel_requested = true;
            }
        }
        self.changed();
        for n in (1..=countdown).rev() {
            if self.lock().cancel_requested {
                break;
            }
            self.set_phase(Phase::CountingDown(n));
            std::thread::sleep(self.services.countdown_tick);
        }
        if self.lock().cancel_requested {
            eprintln!("cornermark: recording cancelled before it started project={name}");
            return self.reset();
        }
        let weak = Arc::downgrade(&self);
        let started = recorder.lock().unwrap_or_else(|e| e.into_inner()).start(Arc::new(move |e| {
            if let Some(me) = weak.upgrade() {
                me.source_ended(e);
            }
        }));
        if let Err(e) = started {
            return self.failed_to_start(e);
        }
        // A microphone can take a moment to open, so the wait for its silence starts once it is open.
        if let Some(h) = self.lock().hearing.as_ref() {
            h.restart(clock_now());
        }
        self.log_audio(&recorder.lock().unwrap_or_else(|e| e.into_inner()));
        let writer = recorder.lock().unwrap_or_else(|e| e.into_inner()).writer();
        let stop = {
            let mut s = self.lock();
            s.writer = writer;
            s.phase = Some(Phase::Recording);
            s.stop_requested
        };
        eprintln!(
            "cornermark: recording started project={name} style=video size={}x{} fps={fps} area={},{},{},{}",
            format.width,
            format.height,
            area.min_x(),
            area.min_y(),
            area.width(),
            area.height()
        );
        self.changed();
        if stop {
            self.finish();
        }
    }

    fn failed_to_start(&self, e: RecordingError) {
        eprintln!("cornermark: recording failed to start: {e}");
        self.reset();
        let message =
            if e == RecordingError::PermissionDenied { tr("Screen recording is not allowed") } else { tr("Could not start recording") };
        (self.services.notice)(Hud::warning(&message));
    }

    fn source_ended(&self, e: RecordingError) {
        if self.lock().phase != Some(Phase::Recording) {
            return;
        }
        eprintln!("cornermark: recording source ended: {e}");
        let me = self.me();
        std::thread::spawn(move || me.finish());
    }

    /// Stops the source and finishes the file (Swift `finish`). Off the UI thread.
    fn finish(&self) {
        {
            let mut s = self.lock();
            if s.phase != Some(Phase::Recording) {
                return;
            }
            s.phase = Some(Phase::Stopping);
        }
        self.changed();
        let Some(recorder) = self.recorder() else { return self.reset() };
        let result = recorder.lock().unwrap_or_else(|e| e.into_inner()).stop();
        match result {
            Ok(report) => {
                self.log_audio_finished(&report, &recorder.lock().unwrap_or_else(|e| e.into_inner()));
                if !report.audio.is_empty() {
                    self.mix_sound(&report);
                }
                let v = &report.video;
                let name = v.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                eprintln!(
                    "cornermark: recording finished file={name} style=video frames={} dropped={} dropPercent={:.3} seconds={:.3} bytes={} bitRate={} size={}x{}",
                    v.frames_written,
                    v.frames_dropped,
                    v.drop_rate() * 100.0,
                    v.duration,
                    v.file_bytes,
                    v.bit_rate,
                    v.format.width,
                    v.format.height
                );
                self.lock().last_saved = Some(v.path.clone());
                self.reset();
                // History (C8) and the Quick Access card (C2) take over from this HUD when they land.
                (self.services.notice)(Hud::done(&tr_args("Saved {name}", &[("name", name.into())])));
            }
            Err(e) => {
                eprintln!("cornermark: recording failed to finish: {e}");
                self.reset();
                (self.services.notice)(Hud::warning(&tr("Could not save the recording")));
            }
        }
    }

    /// The sound sources a recording asked for and may have (Swift `audio(for:destination:source:)`).
    /// A microphone without access is left out with a notice, and never asked for.
    #[allow(clippy::type_complexity)]
    fn sound(
        &self,
        prefs: &crate::settings::AudioPreferences,
        source: &mut dyn FrameSource,
        film: &Path,
    ) -> (Option<AudioRecording>, Option<AudioRecording>, Option<audio::MicrophoneHearing>, Sound) {
        let services = &self.services.audio;
        let (mut microphone, mut system, mut hearing, mut sound) = (None, None, None, Sound::default());
        if prefs.microphone {
            let access = (services.microphone_access)();
            if access != cornermark_platform::DeviceAccess::Allowed {
                eprintln!("cornermark: recording microphone unavailable: access={access:?}, recording without it");
                (self.services.notice)(Hud::warning(&tr("Turn on microphone access in System Settings to record your voice")));
            } else if let Some(mic) = (services.microphone)(prefs.microphone_id.clone()) {
                let heard = audio::MicrophoneHearing::new(clock_now());
                let (h, levels) = (heard.clone(), Mutex::new(audio::MicrophoneLevelLog::default()));
                sound.kind = mic.kind();
                sound.microphone = (services.microphones)()
                    .into_iter()
                    .find(|d| Some(&d.id) == prefs.microphone_id.as_ref())
                    .map_or_else(|| "default".to_string(), |d| d.name);
                microphone = Some(AudioRecording::new(mic, &audio::track_file(TrackKind::Microphone, film)).mono(prefs.mono).on_chunk(
                    Arc::new(move |chunk| {
                        h.hear_chunk(chunk);
                        levels.lock().unwrap_or_else(|e| e.into_inner()).add(chunk);
                    }),
                ));
                hearing = Some(heard);
            }
        }
        if prefs.system_audio
            && let Some(s) = (services.system_audio)(source)
        {
            if sound.kind == "none" {
                sound.kind = s.kind();
            }
            system = Some(AudioRecording::new(s, &audio::track_file(TrackKind::System, film)));
        }
        sound.mono = prefs.mono;
        (microphone, system, hearing, sound)
    }

    fn log_audio(&self, recorder: &Recorder) {
        let failures = recorder.audio_failures();
        let sound = self.lock().sound.clone();
        let list = failures.iter().map(|(k, v)| format!("{}:{v}", k.name())).collect::<Vec<_>>().join(",");
        eprintln!(
            "cornermark: recording audio microphone={} device={} mono={} system={} source={} failure={}",
            recorder.records(TrackKind::Microphone) && !failures.contains_key(&TrackKind::Microphone),
            sound.microphone,
            sound.mono,
            recorder.records(TrackKind::System) && !failures.contains_key(&TrackKind::System),
            sound.kind,
            if list.is_empty() { "none".into() } else { list }
        );
        if failures.contains_key(&TrackKind::Microphone) {
            self.lock().hearing = None;
            (self.services.notice)(Hud::warning(&tr("Could not record the microphone")));
        }
    }

    /// Also logs a recording that asked for sound and got none.
    fn log_audio_finished(&self, report: &cornermark_record::RecordingReport, recorder: &Recorder) {
        let failures = recorder.audio_failures();
        if report.audio.is_empty()
            && failures.is_empty()
            && !recorder.records(TrackKind::Microphone)
            && !recorder.records(TrackKind::System)
        {
            return;
        }
        let tracks = if report.audio.is_empty() {
            let list = failures.iter().map(|(k, v)| format!("{}:{v}", k.name())).collect::<Vec<_>>().join(",");
            format!("tracks=none failure={}", if list.is_empty() { "none".into() } else { list })
        } else {
            report
                .audio
                .iter()
                .map(|t| {
                    let name = t.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    format!(
                        "{}={name} seconds={:.3} channels={} rate={} filled={:.3}",
                        t.kind.name(),
                        t.duration(),
                        t.channels,
                        t.rate as i64,
                        t.filled
                    )
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let video = report.video.duration + 1.0 / f64::from(report.video.format.fps);
        eprintln!("cornermark: recording audio finished {tracks} videoSeconds={video:.3}");
    }

    /// A finished video carries its sound in the file: the tracks are mixed into it and their
    /// hidden files removed. When the mix fails the video stays without sound and a notice says so
    /// (Swift `mixSound`). Voice cleanup before the mix arrives with the Voice cleanup ticket.
    fn mix_sound(&self, report: &cornermark_record::RecordingReport) {
        let film = &report.video.path;
        let mixed = audio::mixing_file(film);
        let files: Vec<PathBuf> = report.audio.iter().map(|t| t.path.clone()).collect();
        let seconds = report.video.duration + 1.0 / f64::from(report.video.format.fps);
        let done = cornermark_record::mix::mux(film, &files, seconds, &mixed)
            .and_then(|()| std::fs::rename(&mixed, film).map_err(|e| RecordingError::Writer(e.to_string())));
        match done {
            Ok(()) => {
                let name = film.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                eprintln!("cornermark: recording sound mixed file={name} tracks={} voiceCleanup=off", files.len());
            }
            Err(e) => {
                let _ = std::fs::remove_file(&mixed);
                eprintln!("cornermark: recording sound not mixed: {e}");
                (self.services.notice)(Hud::warning(&tr("Could not add the sound. The video is saved without it.")));
            }
        }
        for f in &files {
            let _ = std::fs::remove_file(f);
        }
    }

    fn reset(&self) {
        {
            let mut s = self.lock();
            let saved = s.last_saved.take();
            *s = State { last_saved: saved, ..State::default() };
        }
        self.changed();
    }
}

/// Adds recording to `app`: the record links and the recording overlay's Return reach it, and the
/// controls follow it. `capturer` is the capture overlay that picks what to record.
pub fn install(
    app: &mut rune::App<crate::Shell>,
    settings: SharedStore,
    services: Services,
    capturer: Option<crate::capture::Capturer>,
) -> Recordings {
    let recordings = Recordings::new(settings, services);
    controls::install(app, &recordings);
    if let Some(capturer) = &capturer {
        let r = recordings.clone();
        capturer.on_record(Arc::new(move |target, style| {
            r.start(target, style);
        }));
    }
    let shell = app.handle();
    let features = recordings.clone();
    // Adds to the features other installs put in place (capture, Quick Access) without replacing them.
    app.handle().update(move |s, _| match s.features.shell_features() {
        Some(f) => {
            f.recording = Some(features);
            if f.capture.is_none() {
                f.capture = capturer;
            }
        }
        None => {
            s.features = Box::new(crate::dispatch::ShellFeatures {
                capture: capturer,
                recording: Some(features),
                ..crate::dispatch::ShellFeatures::new(shell)
            })
        }
    });
    recordings
}
