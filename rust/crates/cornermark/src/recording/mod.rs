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
//! The bar pauses, resumes, restarts (the take is thrown away and filmed again) and deletes (R2).
//! A saved recording reaches Quick Access through the capturer's delivery path ([`on_saved`](Recordings::on_saved)).
//!
//! With the camera on, the recorder draws the camera into every frame (a GIF's too, as in Swift)
//! and a bubble shows it over the area ([`camera`], R4).
//!
//! `style=gif` films a hidden video and makes the GIF from it once it ends ([`gif`], R6).
//!
//! `style=editing` records a project (R7): a `.cornermarkvideo` folder holding `screen.mp4` (no
//! pointer in the picture), the pointer, clicks and keys as tracks in `project.json`, the sound
//! tracks as `mic.m4a` and `system.m4a`, and the camera as `camera.mp4`, each on the video's
//! timeline and byte-compatible with the Swift app ([`cornermark_core::project`]). The panel's help
//! button explains it ([`help`]).
//!
//! Every recording is noted in a journal while it runs ([`journal`]); a recording the app never
//! finished is recovered at the next launch ([`Recordings::recover`]).
//!
//! Sound ([`audio`], R3): with the microphone or system audio on in Settings > Audio (or the
//! recording panel's toggles), the Microphone track and the System audio track are written beside
//! the video as hidden M4A files, then mixed into the finished MP4 and removed. A microphone
//! without access is left out with a notice; a recording never asks for it.

pub mod audio;
pub mod camera;
pub mod controls;
pub mod gif;
pub mod help;
pub mod input;
pub mod journal;
pub mod self_test;
pub mod sources;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Rect;
use cornermark_l10n::{tr, tr_args};
use cornermark_record::audio::clock_now;
use cornermark_record::synthetic::{DISPLAY_FRAME, Pacing, SyntheticFrameSource};
use cornermark_record::writer::RecordingWriter;
use cornermark_record::{
    AudioRecording, Encoders, FrameSource, PixelDensity, Recorder, RecordingError, RecordingOptions, RecordingTarget as SourceTarget,
    ScreenFrameSource, SystemEncoders, TrackKind, exclusion::ContentExclusion,
};

use crate::dispatch::Outcome;
use crate::hud::Hud;
use crate::settings::{RecordingPreferences, SharedStore, lock};
use crate::url_action::{CameraChange, FullScreen, RecordingControl, RecordingStyle, RecordingTarget};
use cornermark_record::camera::{CameraLook, CameraRecording};

/// Where a recording is in its life (Swift `RecordingController.Phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// The source is being prepared, so the area is not known yet.
    Starting,
    CountingDown(i64),
    Recording,
    /// The file is open and held: frames reach it again on resume, with the pause left out.
    Paused,
    Stopping,
    /// A finished MP4's microphone is being cleaned before its sound is mixed in (Swift
    /// `.cleaningVoice`); it lasts until the recording is saved.
    CleaningVoice,
}

impl Phase {
    /// A file is open and growing or held.
    pub fn is_running(self) -> bool {
        matches!(self, Phase::Recording | Phase::Paused)
    }

    /// The phase as the menu panel reads it. Preparing reads as a countdown with nothing left:
    /// the record tile stops it either way (Swift `.starting`).
    pub fn panel(self) -> crate::menu::model::RecordingPhase {
        use crate::menu::model::RecordingPhase as P;
        match self {
            Phase::Idle => P::Idle,
            Phase::Starting => P::CountingDown(0),
            Phase::CountingDown(n) => P::CountingDown(n.clamp(0, i64::from(u32::MAX)) as u32),
            Phase::Recording => P::Recording,
            Phase::Paused => P::Paused,
            Phase::Stopping => P::Stopping,
            Phase::CleaningVoice => P::CleaningVoice,
        }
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
            Phase::Paused => tr_args("Recording paused at {time}", &[("time", time.into())]),
            Phase::Recording => tr_args("Recording, {time}", &[("time", time.into())]),
            Phase::Starting => tr("Preparing to record"),
            Phase::Stopping => tr("Saving recording"),
            Phase::CleaningVoice => tr("Cleaning up voice…"),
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
    /// Where clicks and keys come from (R5).
    pub input: input::InputServices,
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
            input: input::InputServices::for_this_instance(),
        }
    }
}

impl Services {
    /// Where recordings go when the settings name no folder: the Desktop, or `<root>/saved` in
    /// an isolated debug instance (what [`Services::live`] uses).
    pub fn default_folder_for_this_instance() -> Arc<dyn Fn() -> PathBuf + Send + Sync> {
        let isolated = cfg!(debug_assertions).then(|| std::env::var_os(crate::settings::ISOLATED_ROOT)).flatten().map(PathBuf::from);
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        let folder = isolated.map_or_else(|| home.join("Desktop"), |root| root.join("saved"));
        Arc::new(move || folder.clone())
    }
}

/// Hears every change of [`Status`] (phase, area). Called on the thread that made the change.
pub type Listener = Arc<dyn Fn(Status) + Send + Sync>;

/// A recording that reached its file (Swift `FinishedRecording`), with what Quick Access and
/// History need to show it.
#[derive(Clone, Debug)]
pub struct Saved {
    pub path: PathBuf,
    pub style: RecordingStyle,
    /// The video's length in seconds.
    pub duration: f64,
    pub pixel_size: (u32, u32),
    /// What was filmed, in the terms history uses.
    pub kind: CaptureKind,
    /// What the pictures show, in global points.
    pub area: Rect,
}

impl Saved {
    /// Pixels per point of the pictures.
    pub fn point_scale(&self) -> f64 {
        if self.area.width() > 0.0 { f64::from(self.pixel_size.0) / self.area.width() } else { 1.0 }
    }

    /// The file's name, as the HUD and the logs say it; a project's without its package extension
    /// (Swift `RecordingProjectFile.displayName`).
    pub fn name(&self) -> String {
        if self.style == RecordingStyle::Editing {
            return cornermark_core::project::ProjectFile::display_name(&self.path);
        }
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The first frame, as Quick Access and History show a recording (Swift `VideoPoster`): read
    /// from the file, or a dark placeholder when it cannot be read, so the recording still shows.
    pub fn poster(&self) -> cornermark_capture::Bitmap {
        if self.style == RecordingStyle::Gif {
            match cornermark_record::gif::first_frame(&self.path) {
                Ok((w, h, rgba)) => return cornermark_capture::Bitmap::new(w, h, rgba),
                Err(e) => eprintln!("cornermark: recording poster unavailable file={}: {e}", self.name()),
            }
        }
        let video = match self.style {
            RecordingStyle::Editing => cornermark_core::project::ProjectFile::video_file(&self.path),
            _ => self.path.clone(),
        };
        match cornermark_platform::media::first_frame(&video) {
            Ok(f) => {
                let mut rgba = Vec::with_capacity(f.width as usize * f.height as usize * 4);
                for y in 0..f.height {
                    for x in 0..f.width {
                        let [b, g, r, a] = f.pixel(x, y);
                        rgba.extend_from_slice(&[r, g, b, a]);
                    }
                }
                cornermark_capture::Bitmap::new(f.width, f.height, rgba)
            }
            Err(e) => {
                eprintln!("cornermark: recording poster unavailable file={}: {e}", self.name());
                let (w, h) = self.pixel_size;
                let long = f64::from(w.max(h).max(1));
                let side = |v: u32| ((f64::from(v) / long * 320.0) as u32).max(2);
                cornermark_capture::Bitmap::filled(side(w), side(h), [31, 31, 31, 255])
            }
        }
    }
}

/// Hears each recording that reached its file. Off the UI thread.
pub type SavedListener = Arc<dyn Fn(&Saved) + Send + Sync>;

/// What one start asked for. A restart begins it again with the same values and the same file
/// (Swift `Request` and `destination`).
#[derive(Clone)]
struct Request {
    target: RecordingTarget,
    style: RecordingStyle,
    preferences: RecordingPreferences,
    /// The file the recorder writes: the video, a GIF's hidden video, or a project's `screen.mp4`.
    path: PathBuf,
    /// The GIF made from `path` once the recording ends.
    gif: Option<PathBuf>,
    /// A project's `.cornermarkvideo` folder, which holds `path` and the tracks.
    project: Option<PathBuf>,
}

impl Request {
    /// Where the recording lands (Swift `destination.location`): the MP4, the GIF or the project folder.
    fn location(&self) -> &Path {
        self.project.as_deref().or(self.gif.as_deref()).unwrap_or(&self.path)
    }

    fn format(&self) -> cornermark_core::capture_store::VideoFormat {
        use cornermark_core::capture_store::VideoFormat;
        match self.style {
            RecordingStyle::Video => VideoFormat::Video,
            RecordingStyle::Editing => VideoFormat::Project,
            RecordingStyle::Gif => VideoFormat::Gif,
        }
    }

    /// Where a sound track is written while recording (Swift `RecordingOutput.audioFile`): a
    /// project keeps it in its folder, a video hidden beside the file until it is mixed in.
    fn track_file(&self, kind: TrackKind) -> PathBuf {
        use cornermark_core::project::ProjectFile;
        match &self.project {
            Some(folder) => folder.join(if kind == TrackKind::Microphone { ProjectFile::MICROPHONE } else { ProjectFile::SYSTEM_AUDIO }),
            None => audio::track_file(kind, &self.path),
        }
    }
}

/// A project package that never overwrites: " 2", " 3" … (Swift `RecordingOutput.uniqueFolder`).
pub fn unique_folder(folder: &Path, now: [i32; 6]) -> PathBuf {
    unique_file(folder, now, cornermark_core::project::ProjectFile::PACKAGE_EXTENSION)
}

/// Makes the pointer source a project records (Swift `env.pointerSource`).
pub type MakePointer = Arc<dyn Fn() -> Box<dyn cornermark_record::pointer::PointerSource> + Send + Sync>;

/// The real pointer, read 120 times a second; the scripted tour in an isolated debug instance, so a
/// scripted run never reads the developer's mouse (Swift `env.pointerSource`).
pub fn pointer_for_this_instance() -> MakePointer {
    use cornermark_record::pointer::{LivePointerSource, PointerSource, ScriptedPointerSource};
    if audio::isolated() {
        Arc::new(|| Box::new(ScriptedPointerSource::tour()) as Box<dyn PointerSource>)
    } else {
        Arc::new(|| Box::new(LivePointerSource::default()) as Box<dyn PointerSource>)
    }
}

/// The style as the logs name it (Swift `RecordingStyle.rawValue`).
fn style_name(style: RecordingStyle) -> &'static str {
    match style {
        RecordingStyle::Video => "video",
        RecordingStyle::Editing => "editing",
        RecordingStyle::Gif => "gif",
    }
}

fn capture_kind(target: RecordingTarget) -> CaptureKind {
    match target {
        RecordingTarget::Window(_) => CaptureKind::Window,
        RecordingTarget::Display { area: None, .. } => CaptureKind::Fullscreen,
        RecordingTarget::Display { .. } => CaptureKind::Area,
    }
}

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
    request: Option<Request>,
    writer: Option<Arc<RecordingWriter>>,
    recorder: Option<Arc<Mutex<Recorder>>>,
    /// The microphone's level and silence, while a recording has one.
    hearing: Option<audio::MicrophoneHearing>,
    /// For the log: the microphone's name and where the sound comes from.
    sound: Sound,
    /// For the log: what the take watches.
    input: cornermark_core::input::InputCapture,
    /// Counts takes, so a source that ends after a restart never ends the next take.
    take: u64,
    /// A stop before the first frame with no countdown still records (Swift `stopRequested`).
    stop_requested: bool,
    /// A stop during the countdown ends it with no file (Swift `cancelRequested`).
    cancel_requested: bool,
    last_saved: Option<PathBuf>,
    /// The camera's look while a recording with the camera runs (Swift `cameraLook`).
    camera_look: Option<CameraLook>,
    /// The running take's note in the journal (Swift `journalEntry`).
    journal_entry: Option<journal::Entry>,
}

/// Hears every camera picture while a recording with the camera runs, on the camera's thread.
pub type CameraPictureListener = Arc<dyn Fn(&cornermark_record::source::BgraFrame) + Send + Sync>;

/// Starts, pauses and stops the one recording the app may have at a time. Cheap to clone.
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
    saved: Mutex<Vec<SavedListener>>,
    bar: OnceLock<controls::BarMemory>,
    sources: OnceLock<sources::SourceToggles>,
    me: OnceLock<Weak<Inner>>,
    camera: Mutex<Option<camera::CameraServices>>,
    camera_pictures: Mutex<Option<CameraPictureListener>>,
    pointer: Mutex<Option<MakePointer>>,
    journal: Mutex<Option<journal::Journal>>,
}

impl Recordings {
    pub fn new(settings: SharedStore, services: Services) -> Recordings {
        let inner = Arc::new(Inner {
            services,
            settings,
            state: Mutex::default(),
            listeners: Mutex::default(),
            saved: Mutex::default(),
            bar: OnceLock::new(),
            sources: OnceLock::new(),
            me: OnceLock::new(),
            camera: Mutex::default(),
            camera_pictures: Mutex::default(),
            pointer: Mutex::default(),
            journal: Mutex::default(),
        });
        inner.me.set(Arc::downgrade(&inner)).ok();
        Recordings(inner)
    }

    /// Calls `listener` on every change from now on.
    pub fn listen(&self, listener: Listener) {
        self.0.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(listener);
    }

    /// Calls `listener` with every recording saved from now on (Swift `onSaved`): Quick Access,
    /// and History once it lists recordings. Without one, a HUD names the file.
    pub fn on_saved(&self, listener: SavedListener) {
        self.0.saved.lock().unwrap_or_else(|e| e.into_inner()).push(listener);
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

    /// Where the user last dragged the control bar (global points, y up), kept for the next
    /// recording while the app runs.
    pub fn remembered_bar_origin(&self) -> Option<(f64, f64)> {
        self.0.bar.get().and_then(controls::BarMemory::origin)
    }

    /// The recording panel's source toggles, whose seams R3–R5 fill
    /// ([`sources::SourceToggles::set_access`]).
    pub fn sources(&self) -> Option<sources::SourceToggles> {
        self.0.sources.get().cloned()
    }

    /// Fills the camera's seam (R4): recordings take the camera from `services`, and the recording
    /// panel's camera toggle reads and asks for its permission through it. Without it, recordings
    /// have no camera.
    pub fn set_camera(&self, services: camera::CameraServices) {
        if let Some(toggles) = self.sources() {
            toggles.set_access(crate::capture::record_panel::RecordingSource::Camera, services.access.clone());
        }
        *self.0.camera.lock().unwrap_or_else(|e| e.into_inner()) = Some(services);
    }

    /// Where a project's pointer track comes from (R7; Swift `env.pointerSource`). Without it a
    /// project records no pointer.
    pub fn set_pointer(&self, make: MakePointer) {
        *self.0.pointer.lock().unwrap_or_else(|e| e.into_inner()) = Some(make);
    }

    /// Notes every recording in `journal` while it runs, so a crash leaves what it filmed for
    /// [`Recordings::recover`] (Swift `env.recordingJournal`). Without it nothing is noted.
    pub fn set_journal(&self, journal: Option<journal::Journal>) {
        *self.0.journal.lock().unwrap_or_else(|e| e.into_inner()) = journal;
    }

    /// Finishes every recording a crash cut off, lists it unless `is_listed` says History already
    /// has it, and says so (Swift `AppCoordinator.recoverRecordings`). Off the UI thread.
    pub fn recover(&self, is_listed: &dyn Fn(&Path) -> bool) {
        let inner = &self.0;
        let Some(journal) = inner.journal.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        for entry in journal.entries() {
            let name = entry.location.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match journal::recover(&entry, &gif::live_convert()) {
                Ok(finished) => {
                    let listed = is_listed(&entry.location);
                    let saved = Saved {
                        path: finished.location.clone(),
                        style: match finished.format {
                            cornermark_core::capture_store::VideoFormat::Video => RecordingStyle::Video,
                            cornermark_core::capture_store::VideoFormat::Project => RecordingStyle::Editing,
                            cornermark_core::capture_store::VideoFormat::Gif => RecordingStyle::Gif,
                        },
                        duration: finished.duration,
                        pixel_size: finished.pixel_size,
                        kind: finished.kind,
                        area: Rect::new(0.0, 0.0, entry.point_width, entry.point_height),
                    };
                    if !listed {
                        inner.deliver(&saved);
                    }
                    eprintln!(
                        "cornermark: recording recovered location={name} format={} seconds={:.3} size={}x{} alreadyListed={listed}",
                        entry.format.raw(),
                        finished.duration,
                        finished.pixel_size.0,
                        finished.pixel_size.1
                    );
                    (inner.services.notice)(Hud {
                        message: tr("Recovered a recording that was cut off"),
                        symbol: "arrow.uturn.backward.circle.fill",
                    });
                }
                Err(e) => eprintln!("cornermark: recording not recovered location={name}: {e}"),
            }
            journal.close(&entry);
        }
    }

    /// Hears every camera picture from now on (the bubble on screen; Swift `cameraFeed`).
    pub fn on_camera_picture(&self, listener: CameraPictureListener) {
        *self.0.camera_pictures.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    }

    /// The camera's look while a recording with the camera runs.
    pub fn camera_look(&self) -> Option<CameraLook> {
        self.0.lock().camera_look.clone()
    }

    /// Changes the camera's look while recording (Swift `changeCamera`). A click on the bubble
    /// toggles full screen through here too.
    pub fn change_camera(&self, change: CameraChange) -> Outcome {
        let inner = &self.0;
        let look = {
            let s = inner.lock();
            match (s.phase, s.camera_look.clone()) {
                (Some(p), Some(look)) if !matches!(p, Phase::Stopping | Phase::CleaningVoice) => look,
                _ => {
                    eprintln!("cornermark: recording refused: no camera is showing");
                    return Outcome::Done;
                }
            }
        };
        look.update(|b| {
            if let Some(shape) = change.shape {
                b.shape = camera::shape_of(shape);
            }
            if let Some(size) = change.size {
                b.size = camera::size_of(size);
            }
            if let Some(corner) = change.corner {
                b.position = corner;
            }
            if let Some(mirrored) = change.mirrored {
                b.is_mirrored = mirrored;
            }
        });
        if let Some(full) = change.full_screen {
            let on = match full {
                FullScreen::On => true,
                FullScreen::Off => false,
                FullScreen::Toggle => !look.is_full_screen(),
            };
            let clock = inner.camera.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|c| c.clock.clone());
            look.set_full_screen(on, clock.map_or(0.0, |c| c()));
        }
        let b = look.current();
        eprintln!(
            "cornermark: camera changed shape={} size={} corner={} mirrored={} fullScreen={}",
            b.shape.raw(),
            b.size.raw(),
            b.position.raw(),
            b.is_mirrored,
            look.is_full_screen()
        );
        inner.changed();
        Outcome::Done
    }

    /// A drag settled the bubble in `corner`: the recording's camera moves there, and so does the
    /// next recording's (Swift `onCorner`).
    pub fn settle_camera(&self, corner: cornermark_core::grid_position::GridPosition) {
        self.change_camera(CameraChange { corner: Some(corner), ..CameraChange::default() });
        lock(&self.0.settings).update(|v| v.recording.camera.position = corner);
    }

    /// The file the last recording saved.
    pub fn last_saved(&self) -> Option<PathBuf> {
        self.0.lock().last_saved.clone()
    }

    /// Starts recording `target` (Swift `AppCoordinator.startRecording` + `RecordingController.start`).
    pub fn start(&self, target: RecordingTarget, style: RecordingStyle) -> Outcome {
        let inner = &self.0;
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
        let source = match (inner.services.frame_source)(target, &options(&preferences, style)) {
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
        let now = (inner.services.now)();
        let (path, gif, project) = match style {
            RecordingStyle::Gif => {
                let gif = unique_file(&settings_folder, now, "gif");
                (gif::film_of(&gif), Some(gif), None)
            }
            RecordingStyle::Video => (unique_file(&settings_folder, now, "mp4"), None, None),
            RecordingStyle::Editing => {
                let folder = unique_folder(&settings_folder, now);
                if let Err(e) = std::fs::create_dir(&folder) {
                    eprintln!("cornermark: recording refused: cannot create the project folder: {e}");
                    (inner.services.notice)(Hud::warning(&tr("Could not save the recording")));
                    return Outcome::Done;
                }
                (folder.join(cornermark_core::project::ProjectFile::VIDEO), None, Some(folder))
            }
        };
        inner.launch_take(Request { target, style, preferences, path, gif, project }, source);
        Outcome::Done
    }

    /// Holds the file: frames stop reaching it until [`Recordings::resume`], and the time between
    /// is left out of the video (Swift `pause`).
    pub fn pause(&self) -> Outcome {
        let inner = &self.0;
        let writer = {
            let mut s = inner.lock();
            match (&s.phase, s.writer.clone()) {
                (Some(Phase::Recording), Some(w)) => {
                    w.pause();
                    if let Some(h) = &s.hearing {
                        h.set_paused(true);
                    }
                    s.phase = Some(Phase::Paused);
                    w
                }
                _ => {
                    eprintln!("cornermark: recording refused: nothing to pause");
                    return Outcome::Done;
                }
            }
        };
        eprintln!("cornermark: recording paused seconds={:.3}", writer.seconds());
        inner.changed();
        Outcome::Done
    }

    /// Frames reach the file again, following the last one before the pause (Swift `resume`).
    pub fn resume(&self) -> Outcome {
        let inner = &self.0;
        let writer = {
            let mut s = inner.lock();
            match (&s.phase, s.writer.clone()) {
                (Some(Phase::Paused), Some(w)) => {
                    w.resume();
                    if let Some(h) = &s.hearing {
                        h.set_paused(false);
                        h.restart(clock_now());
                    }
                    s.phase = Some(Phase::Recording);
                    w
                }
                _ => {
                    eprintln!("cornermark: recording refused: nothing to resume");
                    return Outcome::Done;
                }
            }
        };
        eprintln!("cornermark: recording resumed seconds={:.3}", writer.seconds());
        inner.changed();
        Outcome::Done
    }

    /// Throws away what was filmed and begins again with the same target, settings and file,
    /// countdown included (Swift `restart`).
    pub fn restart(&self) -> Outcome {
        self.0.throw_away(true)
    }

    /// Throws away what was filmed and ends the recording: no file is left and nothing is listed
    /// (Swift `discard`).
    pub fn discard(&self) -> Outcome {
        self.0.throw_away(false)
    }

    /// What the bar's buttons, the menu's rows and `record/pause|resume|restart|discard` do.
    pub fn control(&self, control: RecordingControl) -> Outcome {
        match control {
            RecordingControl::Pause => self.pause(),
            RecordingControl::Resume => self.resume(),
            RecordingControl::Restart => self.restart(),
            RecordingControl::Discard => self.discard(),
        }
    }

    /// Ends the recording (Swift `stop`): a running or paused one is saved, a countdown is
    /// cancelled, and a stop while the source is being prepared still records once it is ready.
    pub fn stop(&self) -> Outcome {
        let inner = &self.0;
        let phase = inner.lock().phase;
        match phase {
            Some(Phase::Recording | Phase::Paused) => {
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

    /// Opens a take of `request` on `source` and films it on its own thread.
    fn launch_take(&self, request: Request, mut source: Box<dyn FrameSource>) {
        let options = options(&request.preferences, request.style);
        // A GIF has no sound, so it takes none (Swift `audio(for:)`).
        let audio = match request.style {
            RecordingStyle::Gif => {
                crate::settings::AudioPreferences { microphone: false, system_audio: false, ..request.preferences.audio.clone() }
            }
            _ => request.preferences.audio.clone(),
        };
        let (microphone, system, hearing, sound) = self.sound(&audio, &mut *source, &request);
        let mut recorder = Recorder::new(source, self.services.encoders.clone(), &request.path, options.bits_per_pixel);
        // A finished video or GIF has its pointer in the picture, so nothing watches it.
        if request.style == RecordingStyle::Editing
            && let Some(make) = self.pointer.lock().unwrap_or_else(|e| e.into_inner()).clone()
        {
            recorder = recorder.with_pointer(make());
        }
        if let Some(m) = microphone {
            recorder = recorder.with_microphone(m);
        }
        if let Some(s) = system {
            recorder = recorder.with_system_audio(s);
        }
        let (recorder, camera_look) = match self.camera_recording(&request.preferences) {
            Some(camera) => {
                let look = camera.look.clone();
                // A project writes the camera to its own file beside the video.
                let camera = match &request.project {
                    Some(folder) => camera.output(&folder.join(cornermark_core::project::ProjectFile::CAMERA)),
                    None => camera,
                };
                (recorder.with_camera(camera), Some(look))
            }
            None => (recorder, None),
        };
        let recorder = self.input(&request, recorder);
        let countdown = request.preferences.countdown;
        let take = {
            let mut s = self.lock();
            let take = s.take + 1;
            *s = State {
                phase: Some(Phase::Starting),
                dims: request.preferences.dim_outside && matches!(request.target, RecordingTarget::Display { area: Some(_), .. }),
                recorder: Some(Arc::new(Mutex::new(recorder))),
                hearing,
                sound,
                input: input::capture(&request.preferences, request.style),
                request: Some(request),
                take,
                last_saved: s.last_saved.take(),
                camera_look,
                ..State::default()
            };
            take
        };
        self.changed();
        let me = self.me();
        std::thread::spawn(move || me.launch(take, countdown, options.fps));
    }

    /// The camera for a recording with `preferences` (Swift `cameraRecording`): none when the camera
    /// is off, not allowed or missing. A camera that is not allowed says how to allow it.
    fn camera_recording(&self, preferences: &RecordingPreferences) -> Option<CameraRecording> {
        if !preferences.camera.is_visible {
            return None;
        }
        let services = self.camera.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let access = services.access.answer().unwrap_or(sources::PermissionAnswer::Allowed);
        if access != sources::PermissionAnswer::Allowed {
            eprintln!("cornermark: recording camera unavailable: camera access is {access:?}, recording without the camera");
            (self.services.notice)(Hud::warning(&tr("Allow camera access in Settings > Camera to show the camera")));
            return None;
        }
        let source = (services.source)()?;
        let look = CameraLook::new(camera::bubble_of(preferences));
        let pictures = self.camera_pictures.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let recording = CameraRecording::new(source, look);
        Some(match pictures {
            Some(listener) => recording.preview(listener),
            None => recording,
        })
    }

    /// Restart and delete: the take's file goes; a restart then films again from the countdown.
    fn throw_away(&self, again: bool) -> Outcome {
        let (recorder, request, seconds) = {
            let mut s = self.lock();
            if !s.phase.is_some_and(Phase::is_running) {
                let what = if again { "restart" } else { "discard" };
                eprintln!("cornermark: recording refused: nothing to {what}");
                return Outcome::Done;
            }
            s.phase = Some(Phase::Stopping);
            (s.recorder.clone(), s.request.clone(), s.writer.as_ref().map_or(0.0, |w| w.seconds()))
        };
        self.changed();
        let me = self.me();
        std::thread::spawn(move || {
            if let Some(r) = recorder {
                r.lock().unwrap_or_else(|e| e.into_inner()).cancel();
            }
            me.close_journal();
            match request.filter(|_| again) {
                Some(request) => {
                    eprintln!("cornermark: recording restarted discarded={seconds:.3}");
                    match (me.services.frame_source)(request.target, &options(&request.preferences, request.style)) {
                        Ok(source) => me.launch_take(request, source),
                        Err(e) => {
                            eprintln!("cornermark: recording refused: {e}");
                            me.reset();
                            (me.services.notice)(Hud::warning(&tr("Recording not allowed")));
                        }
                    }
                }
                None => {
                    eprintln!("cornermark: recording discarded seconds={seconds:.3}");
                    me.reset();
                }
            }
        });
        Outcome::Done
    }

    /// Prepares the source, counts down when asked, then films (Swift `launch`). Its own thread.
    fn launch(self: Arc<Inner>, take: u64, countdown: i64, fps: u32) {
        let Some(recorder) = self.recorder() else { return };
        let style = self.lock().request.as_ref().map_or("video", |r| style_name(r.style));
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
                me.source_ended(take, e);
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
        self.open_journal(area);
        self.log_input(&recorder.lock().unwrap_or_else(|e| e.into_inner()));
        let (writer, camera_failed) = {
            let r = recorder.lock().unwrap_or_else(|e| e.into_inner());
            let wanted = self.lock().request.as_ref().is_some_and(|q| q.preferences.camera.is_visible);
            eprintln!(
                "cornermark: recording camera wanted={wanted} source={} inPicture={} failure={} requests={} sessions={}",
                r.camera_kind(),
                r.camera_in_picture(),
                r.camera_failure().map_or("none".to_string(), ToString::to_string),
                cornermark_platform::camera::requests(),
                cornermark_platform::camera::CameraStream::sessions_opened()
            );
            (r.writer(), r.camera_failure().is_some())
        };
        if camera_failed {
            self.lock().camera_look = None;
            (self.services.notice)(Hud::warning(&tr(
                "The camera could not start, so this recording has no camera. Quit other apps using the camera and record again.",
            )));
        }
        let stop = {
            let mut s = self.lock();
            s.writer = writer;
            s.phase = Some(Phase::Recording);
            s.stop_requested
        };
        eprintln!(
            "cornermark: recording started project={name} style={style} size={}x{} fps={fps} area={},{},{},{}",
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

    fn source_ended(&self, take: u64, e: RecordingError) {
        {
            let s = self.lock();
            if s.take != take || !s.phase.is_some_and(Phase::is_running) {
                return;
            }
        }
        eprintln!("cornermark: recording source ended: {e}");
        let me = self.me();
        std::thread::spawn(move || me.finish());
    }

    /// Stops the source and finishes the file (Swift `finish`). Off the UI thread.
    fn finish(&self) {
        let request = {
            let mut s = self.lock();
            if !s.phase.is_some_and(Phase::is_running) {
                return;
            }
            s.phase = Some(Phase::Stopping);
            s.request.clone()
        };
        self.changed();
        let Some(recorder) = self.recorder() else { return self.reset() };
        let result = recorder.lock().unwrap_or_else(|e| e.into_inner()).stop();
        match (result, request) {
            (Ok(report), Some(request)) => {
                self.log_audio_finished(&report, &recorder.lock().unwrap_or_else(|e| e.into_inner()));
                // Only a finished video carries its sound in the file; a project keeps its tracks apart.
                if request.style == RecordingStyle::Video && !report.audio.is_empty() {
                    self.mix_sound(&report, request.preferences.audio.voice_cleanup);
                }
                let v = &report.video;
                let mut saved = Saved {
                    path: v.path.clone(),
                    style: request.style,
                    duration: v.duration,
                    pixel_size: (v.format.width, v.format.height),
                    kind: capture_kind(request.target),
                    area: report.area,
                };
                if let Some(folder) = &request.project {
                    // The panel's cursor, clicks and keystrokes settings are the project's first look
                    // (Swift `finish`).
                    let mut project = report.project();
                    project.edits.cursor.is_visible = request.preferences.show_cursor;
                    project.edits.clicks = input::highlight(&request.preferences);
                    project.edits.keystrokes = input::keystrokes(&request.preferences);
                    if let Err(e) = cornermark_core::project::ProjectFile::write(&project, folder) {
                        eprintln!("cornermark: recording failed to finish: {e}");
                        self.reset();
                        (self.services.notice)(Hud::warning(&tr("Could not save the recording")));
                        return;
                    }
                    // Under way before the editor opens, which joins it, so a short recording
                    // usually opens with its voice cleaned.
                    (self.services.audio.prepare_voice)(&project, folder);
                    saved.path = folder.clone();
                    saved.duration = project.source.duration;
                }
                // A GIF's journal entry stays open until the GIF is written, so a crash while it is
                // made is recovered at the next launch.
                let entry = self.lock().journal_entry.take();
                let journal = self.journal.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if request.gif.is_none()
                    && let (Some(e), Some(j)) = (&entry, &journal)
                {
                    j.close(e);
                }
                eprintln!(
                    "cornermark: recording finished file={} style={} frames={} dropped={} dropPercent={:.3} seconds={:.3} pauses={} bytes={} bitRate={} size={}x{} pointerSamples={}",
                    saved.name(),
                    style_name(request.style),
                    v.frames_written,
                    v.frames_dropped,
                    v.drop_rate() * 100.0,
                    v.duration,
                    v.pauses.len(),
                    v.file_bytes,
                    v.bit_rate,
                    v.format.width,
                    v.format.height,
                    report.pointer.len()
                );
                if let Some(c) = &report.camera {
                    let b = &c.bubble;
                    eprintln!(
                        "cornermark: recording camera finished pictures={} filled={} file={} fullScreenSpans={} shape={} size={} corner={} mirrored={}",
                        c.pictures,
                        c.filled,
                        c.file.as_deref().and_then(Path::file_name).map_or_else(|| "none".into(), |n| n.to_string_lossy().into_owned()),
                        b.full_screen.len(),
                        b.shape.raw(),
                        b.size.raw(),
                        b.position.raw(),
                        b.is_mirrored
                    );
                }
                if request.gif.is_none() {
                    self.lock().last_saved = Some(saved.path.clone());
                }
                self.reset();
                // The recorder is free again while the GIF is made, so a new recording can start.
                if let Some(out) = &request.gif {
                    let finished = gif::finish_gif(&gif::live_convert(), out);
                    if let (Some(e), Some(j)) = (&entry, &journal) {
                        j.close(e);
                    }
                    match finished {
                        gif::Finished::Gif(made) => {
                            saved.path = made.path;
                            saved.duration = made.duration;
                            saved.pixel_size = (made.width, made.height);
                        }
                        gif::Finished::KeptVideo { path, duration, pixel_size } => {
                            (self.services.notice)(Hud::warning(&tr("Could not convert the recording to GIF. It is saved as a video.")));
                            saved = Saved { path, style: RecordingStyle::Video, duration, pixel_size, ..saved };
                        }
                        gif::Finished::Lost => {
                            (self.services.notice)(Hud::warning(&tr("Could not save the recording")));
                            return;
                        }
                    }
                    self.lock().last_saved = Some(saved.path.clone());
                }
                self.deliver(&saved);
            }
            (Err(e), _) => {
                eprintln!("cornermark: recording failed to finish: {e}");
                self.reset();
                (self.services.notice)(Hud::warning(&tr("Could not save the recording")));
            }
            (Ok(_), None) => self.reset(),
        }
    }

    /// Hands a saved recording to Quick Access and History, or names it in a HUD when nothing listens.
    fn deliver(&self, saved: &Saved) {
        let listeners = self.saved.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if listeners.is_empty() {
            (self.services.notice)(Hud::done(&tr_args("Saved {name}", &[("name", saved.name().into())])));
        }
        for l in listeners {
            l(saved);
        }
    }

    /// Notes the take in the journal once it films (Swift `launch`).
    fn open_journal(&self, area: Rect) {
        let Some(journal) = self.journal.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let Some((location, format, kind)) =
            self.lock().request.as_ref().map(|r| (r.location().to_path_buf(), r.format(), capture_kind(r.target)))
        else {
            return;
        };
        let entry = journal.open(&location, format, kind, area);
        self.lock().journal_entry = entry;
    }

    fn close_journal(&self) {
        let entry = self.lock().journal_entry.take();
        if let (Some(e), Some(j)) = (entry, self.journal.lock().unwrap_or_else(|e| e.into_inner()).clone()) {
            j.close(&e);
        }
    }

    /// Clicks and keys (Swift `launch`): watched only with Input Monitoring, which is read and never
    /// asked for; without it the recording goes on with a notice. A video draws the marks.
    fn input(&self, request: &Request, mut recorder: Recorder) -> Recorder {
        let services = &self.services.input;
        let capture = input::capture(&request.preferences, request.style);
        let allowed = (services.has_permission)();
        if request.preferences.shows_input() && !allowed {
            eprintln!("cornermark: recording input unavailable: Input Monitoring is not allowed, recording without clicks and keystrokes");
            (self.services.notice)(Hud::warning(&tr("Turn on Input Monitoring to show clicks and keys")));
        }
        if !capture.is_empty()
            && allowed
            && let Some(source) = (services.source)(capture)
        {
            recorder = recorder.with_input(source);
        }
        if let Some(marks) = input::marks(&request.preferences, request.style) {
            recorder = recorder.with_marks(marks);
        }
        recorder
    }

    fn log_input(&self, recorder: &Recorder) {
        let capture = self.lock().input;
        eprintln!(
            "cornermark: recording input source={} clicks={} keys={} marksInPicture={} failure={} taps={}",
            recorder.input_kind(),
            capture.clicks,
            capture.keys.map_or("off", |k| k.raw()),
            recorder.marks_in_picture(),
            recorder.input_failure().map_or_else(|| "none".to_string(), |f| f.to_string()),
            cornermark_platform::input::watches_started()
        );
    }

    /// The sound sources a recording asked for and may have (Swift `audio(for:destination:source:)`).
    /// A microphone without access is left out with a notice, and never asked for.
    #[allow(clippy::type_complexity)]
    fn sound(
        &self,
        prefs: &crate::settings::AudioPreferences,
        source: &mut dyn FrameSource,
        request: &Request,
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
                microphone = Some(AudioRecording::new(mic, &request.track_file(TrackKind::Microphone)).mono(prefs.mono).on_chunk(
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
            system = Some(AudioRecording::new(s, &request.track_file(TrackKind::System)));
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
    /// hidden files removed (Swift `mixSound`). With `cleaning_voice` the microphone is cleaned
    /// first, while the menu bar says so; when that fails it goes in as recorded and a notice says
    /// so. When the mix fails the video stays without sound and a notice says so.
    fn mix_sound(&self, report: &cornermark_record::RecordingReport, cleaning_voice: bool) {
        let film = &report.video.path;
        let mixed = audio::mixing_file(film);
        let files: Vec<PathBuf> = report.audio.iter().map(|t| t.path.clone()).collect();
        let microphone = report.audio.iter().find(|t| t.kind == TrackKind::Microphone).map(|t| t.path.clone()).filter(|_| cleaning_voice);
        // The phase stays cleaning until the recording ends, so the bar never comes back meanwhile.
        if microphone.is_some() {
            self.set_phase(Phase::CleaningVoice);
        }
        let seconds = report.video.duration + 1.0 / f64::from(report.video.format.fps);
        let clean = self.services.audio.clean_voice.clone();
        let done = cornermark_record::mix::mux_cleaning(film, &files, microphone.as_deref(), seconds, &mixed, &*clean)
            .and_then(|c| std::fs::rename(&mixed, film).map(|()| c).map_err(|e| RecordingError::Writer(e.to_string())));
        match done {
            Ok(cleanup) => {
                let name = film.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                eprintln!("cornermark: recording sound mixed file={name} tracks={} voiceCleanup={cleanup}", files.len());
                if let cornermark_record::mix::Cleanup::Failed { reason } = &cleanup {
                    eprintln!("cornermark: recording voice not cleaned, the microphone went into the video as recorded: {reason}");
                    (self.services.notice)(Hud::warning(&tr("Could not clean up the voice. The video has the microphone as recorded.")));
                }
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
        self.close_journal();
        let project = {
            let mut s = self.lock();
            let project = s.request.as_ref().and_then(|r| r.project.clone());
            let (saved, take) = (s.last_saved.take(), s.take);
            *s = State { last_saved: saved, take, ..State::default() };
            project
        };
        // A project that never filmed leaves no empty folder behind (Swift `reset`).
        if let Some(folder) = project
            && std::fs::read_dir(&folder).is_ok_and(|mut d| d.next().is_none())
        {
            let _ = std::fs::remove_dir(&folder);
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
    let toggles = sources::SourceToggles::new(settings.clone());
    // The microphone and system audio toggles read and ask through the recording's sound sources.
    toggles
        .set_access(crate::capture::record_panel::RecordingSource::Microphone, Arc::new(audio::MicrophoneAccess(services.audio.clone())));
    toggles.set_access(crate::capture::record_panel::RecordingSource::SystemAudio, Arc::new(audio::SystemAudioAccess));
    // Clicks and keystrokes read Input Monitoring; turned on while macOS has not asked, the overlay
    // closes before the prompt (Swift `onInputRequest`).
    let close: Arc<dyn Fn() + Send + Sync> = match &capturer {
        Some(c) => {
            let c = c.clone();
            Arc::new(move || c.cancel())
        }
        None => Arc::new(|| {}),
    };
    for source in [crate::capture::record_panel::RecordingSource::Clicks, crate::capture::record_panel::RecordingSource::Keystrokes] {
        toggles.set_access(source, Arc::new(input::InputAccess { services: services.input.clone(), before_request: close.clone() }));
    }
    let recordings = Recordings::new(settings, services);
    recordings.0.sources.set(toggles.clone()).ok();
    recordings.0.bar.set(controls::install(app, &recordings)).ok();
    camera::install(app, &recordings);
    // The menu bar shows the time while a recording runs, and an open menu panel its rows.
    let shell = app.handle();
    let last = Arc::new(Mutex::new(Phase::Idle));
    recordings.listen(Arc::new(move |status| {
        let phase_changed = std::mem::replace(&mut *last.lock().unwrap_or_else(|e| e.into_inner()), status.phase) != status.phase;
        shell.update(move |s, _| {
            crate::tray::show_recording(status);
            if phase_changed {
                crate::panel::refresh(s.panel_inputs());
            }
        });
    }));
    if let Some(capturer) = &capturer {
        let r = recordings.clone();
        capturer.on_record(Arc::new(move |target, style| {
            r.start(target, style);
        }));
        // The panel's toggles read and write the Recording settings; an answer draws it again.
        let (state, toggle) = (toggles.clone(), toggles.clone());
        capturer.set_recording_sources(Arc::new(move || state.state()), Arc::new(move |source| toggle.toggle(source)));
        let refresh = capturer.clone();
        toggles.on_change(Arc::new(move || refresh.refresh_overlay()));
        // The panel's help button: "What is a project recording?", above the overlay, which gets
        // the keyboard back when it closes (Swift `showHelp`).
        let back = capturer.clone();
        let help = help::RecordingHelp::new(app.handle(), Arc::new(move || back.return_keys()));
        let ui = app.handle();
        capturer.set_recording_help(Arc::new(move || {
            let help = help.clone();
            ui.update(move |_, _| help.show());
        }));
        // A saved recording goes the way a capture goes after delivery: its Quick Access card,
        // or a HUD naming it when the settings want no card (Swift `recordingFinished`).
        let (delivery, notice) = (capturer.clone(), recordings.0.services.notice.clone());
        recordings.on_saved(Arc::new(move |saved| {
            if let Some(hud) = delivery.deliver_recording(saved) {
                notice(hud);
            }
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
