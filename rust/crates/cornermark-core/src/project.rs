//! A Record Project (Swift `RecordingProject.swift`, `AudioEdits.swift`, `VoiceCleanup.swift`, the
//! codable halves of `Zoom.swift`, `VideoBackground.swift`, `MotionBlur.swift`, `CursorTrack.swift`):
//! a recording and everything that can still change about it. The source video is written once
//! and never touched again, so every edit lives in `project.json` beside it.
//!
//! A project is a folder `<name>.cornermarkvideo` ([`ProjectFile`]) holding `screen.mp4`,
//! `project.json`, and when recorded `mic.m4a`, `system.m4a` and `camera.mp4`. The file is read and
//! written by [`crate::project_json`] exactly as the Swift app reads and writes it, so either app
//! opens the other's packages. The format is documented in `fixtures/golden/recording-project`.

use std::path::{Path, PathBuf};

use crate::camera::CameraBubble;
use crate::clip_timeline::{Clip, ClipTimeline};
use crate::document::{Rgba, Uuid, raw_enum};
use crate::input::{ClickEvent, ClickHighlight, KeyEvent, KeystrokeDisplay};

/// Where the pointer was, in points of the recorded area with the origin at its top-left corner.
/// `t` is seconds on the video's own timeline, so `t == 0` is the first frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

raw_enum!(
    /// Swift `CursorStyle`.
    CursorStyle { White = "white", Black = "black", Dot = "dot" }
);

raw_enum!(
    /// Swift `CursorMotion`: the path as recorded, or through a critically damped spring.
    CursorMotion { Natural = "natural", Smooth = "smooth" }
);

/// How the pointer is drawn over the recording (Swift `CursorSettings`). The recording itself never
/// contains a pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorSettings {
    pub is_visible: bool,
    /// 1 is the system pointer's size.
    pub scale: f64,
    pub style: CursorStyle,
    pub motion: CursorMotion,
    pub hides_when_idle: bool,
    pub hides_when_typing: bool,
    pub presses_on_click: bool,
}

impl CursorSettings {
    pub const SCALE_RANGE: (f64, f64) = (0.25, 8.0);
}

impl Default for CursorSettings {
    fn default() -> CursorSettings {
        CursorSettings {
            is_visible: true,
            scale: 1.0,
            style: CursorStyle::White,
            motion: CursorMotion::Natural,
            hides_when_idle: false,
            hides_when_typing: false,
            presses_on_click: false,
        }
    }
}

raw_enum!(
    /// Where a project's video came from (Swift `RecordingProject.Source.Origin`): recorded for
    /// editing, with the pointer, clicks and keys as tracks of their own, or opened from a file.
    Origin { Recording = "recording", File = "file" }
);

/// The recording a project edits (Swift `RecordingProject.Source`). File names are inside the
/// project folder.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSource {
    pub video: String,
    pub pixel_width: i64,
    pub pixel_height: i64,
    /// The size of the recorded area in points, the unit of every pointer sample.
    pub point_width: f64,
    pub point_height: f64,
    pub fps: i64,
    /// Seconds from the first frame to the end of the last one.
    pub duration: f64,
    /// The sound tracks' files, each as long as the video and on its timeline.
    pub microphone: Option<String>,
    pub system_audio: Option<String>,
    pub origin: Origin,
    /// The camera's file, on the same timeline as `video`. `None` when the camera was off.
    pub camera: Option<String>,
}

impl Default for ProjectSource {
    fn default() -> ProjectSource {
        ProjectSource {
            video: ProjectFile::VIDEO.into(),
            pixel_width: 0,
            pixel_height: 0,
            point_width: 0.0,
            point_height: 0.0,
            fps: 60,
            duration: 0.0,
            microphone: None,
            system_audio: None,
            origin: Origin::Recording,
            camera: None,
        }
    }
}

impl ProjectSource {
    /// The sound tracks there are, microphone first.
    pub fn audio_files(&self) -> Vec<&str> {
        [self.microphone.as_deref(), self.system_audio.as_deref()].into_iter().flatten().collect()
    }
}

/// What happened while recording, on the video's timeline, each sorted by `t` (Swift `Events`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectEvents {
    pub pointer: Vec<PointerSample>,
    pub clicks: Vec<ClickEvent>,
    pub keys: Vec<KeyEvent>,
}

impl ProjectEvents {
    /// The events sorted by time, as Swift's initializer keeps them (equal times stay in order).
    pub fn new(mut pointer: Vec<PointerSample>, mut clicks: Vec<ClickEvent>, mut keys: Vec<KeyEvent>) -> ProjectEvents {
        let by_t = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
        pointer.sort_by(|a, b| by_t(a.t, b.t));
        clicks.sort_by(|a, b| by_t(a.t, b.t));
        keys.sort_by(|a, b| by_t(a.t, b.t));
        ProjectEvents { pointer, clicks, keys }
    }
}

raw_enum!(
    /// Swift `ZoomMode`.
    ZoomMode { FollowCursor = "followCursor", Manual = "manual" }
);

/// A point of the recorded area as fractions of its size, from the top-left corner with y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomPoint {
    pub x: f64,
    pub y: f64,
}

impl ZoomPoint {
    pub const MIDDLE: ZoomPoint = ZoomPoint { x: 0.5, y: 0.5 };
}

/// One zoom on the timeline (Swift `Zoom`): from `start` to `end` seconds of the finished video the
/// camera closes in to `scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct Zoom {
    pub id: Uuid,
    pub start: f64,
    pub end: f64,
    pub scale: f64,
    pub mode: ZoomMode,
    pub center: ZoomPoint,
}

impl Zoom {
    pub const LEVELS: [f64; 5] = [1.0, 1.5, 2.0, 3.0, 4.0];
    pub const SCALE_RANGE: (f64, f64) = (1.0, 4.0);
    pub const DEFAULT_SCALE: f64 = 2.0;
    pub const DEFAULT_DURATION: f64 = 2.0;
    pub const MINIMUM_DURATION: f64 = 0.5;

    /// A new zoom with a fresh id, following the cursor at the default level.
    pub fn new(start: f64, end: f64) -> Zoom {
        Zoom {
            id: crate::capture_store::new_id(),
            start,
            end,
            scale: Zoom::DEFAULT_SCALE,
            mode: ZoomMode::FollowCursor,
            center: ZoomPoint::MIDDLE,
        }
    }

    pub fn duration(&self) -> f64 {
        self.end - self.start
    }
}

fn clamp(v: f64, range: (f64, f64), fallback: f64) -> f64 {
    if v.is_finite() { v.max(range.0).min(range.1) } else { fallback }
}

/// How the camera moves in one video (Swift `ZoomAnimation`). Values are kept in their ranges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomAnimation {
    /// Seconds a full move into or out of a zoom takes.
    pub duration: f64,
    /// The share of the view the pointer moves in without moving a following camera.
    pub dead_zone: f64,
    /// The following camera's natural frequency in radians a second.
    pub drift_rate: f64,
}

impl ZoomAnimation {
    pub const DURATION_RANGE: (f64, f64) = (0.3, 1.5);
    pub const DEAD_ZONE_RANGE: (f64, f64) = (0.0, 0.8);
    pub const DRIFT_RATE_RANGE: (f64, f64) = (3.0, 16.0);

    pub fn new(duration: f64, dead_zone: f64, drift_rate: f64) -> ZoomAnimation {
        ZoomAnimation {
            duration: clamp(duration, Self::DURATION_RANGE, 0.78),
            dead_zone: clamp(dead_zone, Self::DEAD_ZONE_RANGE, 0.5),
            drift_rate: clamp(drift_rate, Self::DRIFT_RATE_RANGE, 7.0),
        }
    }
}

impl Default for ZoomAnimation {
    fn default() -> ZoomAnimation {
        ZoomAnimation::new(0.78, 0.5, 7.0)
    }
}

/// What the recording sits on (Swift `VideoBackground.Fill`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoFill {
    /// The recording fills the video, as it was recorded.
    None,
    /// `BuiltinBackgrounds.all[index]` as a straight gradient.
    Gradient(i64),
    /// `BuiltinBackgrounds.all[index]`'s colours painted as soft overlapping light.
    Wallpaper(i64),
    Solid(Rgba),
    /// The picture named by [`VideoBackground::image`].
    Image,
}

/// The finished video's shape (Swift `VideoAspect`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoAspect {
    Auto,
    Ratio {
        width: i64,
        height: i64,
    },
    /// Typed by the viewer. Only the shape counts.
    Custom {
        width: i64,
        height: i64,
    },
}

/// Swift `VideoBackground`: every length in points of the recorded area.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoBackground {
    pub fill: VideoFill,
    pub padding: f64,
    /// 0 is no shadow, 100 the deepest.
    pub shadow: f64,
    pub corner_radius: f64,
    /// A picture the viewer added, a file in the project folder.
    pub image: Option<String>,
    pub aspect: VideoAspect,
}

impl VideoBackground {
    pub const PADDING_RANGE: (f64, f64) = (0.0, 200.0);
    pub const SHADOW_RANGE: (f64, f64) = (0.0, 100.0);
    pub const CORNER_RANGE: (f64, f64) = (0.0, 64.0);
    /// The `BuiltinBackgrounds` palettes offered as wallpapers, in panel order.
    pub const WALLPAPERS: [i64; 6] = [2, 6, 10, 14, 11, 4];
}

impl Default for VideoBackground {
    fn default() -> VideoBackground {
        VideoBackground { fill: VideoFill::None, padding: 64.0, shadow: 50.0, corner_radius: 12.0, image: None, aspect: VideoAspect::Auto }
    }
}

raw_enum!(
    /// Swift `AudioTrack`: one of a recording's sound tracks.
    AudioTrack { Microphone = "microphone", SystemAudio = "systemAudio" }
);

/// How loud one track plays in the finished video (Swift `AudioTrackLevel`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioTrackLevel {
    pub is_on: bool,
    /// A linear gain: 1 plays the track as recorded.
    pub level: f64,
}

impl Default for AudioTrackLevel {
    fn default() -> AudioTrackLevel {
        AudioTrackLevel { is_on: true, level: 1.0 }
    }
}

impl AudioTrackLevel {
    /// Swift `AudioTrackLevel.range`.
    pub const RANGE: (f64, f64) = (0.0, 1.0);

    /// What the mix multiplies the track by.
    pub fn gain(&self) -> f64 {
        if self.is_on { self.level.clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// The microphone's Voice cleanup (Swift `VoiceCleanup`). A value outside its range is kept at
/// the nearest end ([`VoiceCleanup::new`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceCleanup {
    pub is_on: bool,
    pub low_cut_on: bool,
    /// Hz.
    pub low_cut_frequency: f64,
    pub noise_removal_on: bool,
    /// 0 none to 1 all it can.
    pub noise_removal_strength: f64,
    pub noise_gate_on: bool,
    /// dBFS.
    pub noise_gate_threshold: f64,
    pub leveling_on: bool,
}

impl VoiceCleanup {
    pub const LOW_CUT_RANGE: (f64, f64) = (60.0, 200.0);
    pub const NOISE_REMOVAL_RANGE: (f64, f64) = (0.0, 1.0);
    pub const NOISE_GATE_RANGE: (f64, f64) = (-80.0, -20.0);

    /// Every value kept in its range, NaN at the range's lower end (Swift's `clamp`).
    pub fn clamped(self) -> VoiceCleanup {
        let c = |v: f64, r: (f64, f64)| if v.is_nan() { r.0 } else { v.max(r.0).min(r.1) };
        VoiceCleanup {
            low_cut_frequency: c(self.low_cut_frequency, Self::LOW_CUT_RANGE),
            noise_removal_strength: c(self.noise_removal_strength, Self::NOISE_REMOVAL_RANGE),
            noise_gate_threshold: c(self.noise_gate_threshold, Self::NOISE_GATE_RANGE),
            ..self
        }
    }

    /// Noise removal changes the sound: it is on and its strength is above 0.
    pub fn runs_noise_removal(&self) -> bool {
        self.noise_removal_on && self.noise_removal_strength > 0.0
    }
}

impl Default for VoiceCleanup {
    /// Off, with every step at its default.
    fn default() -> VoiceCleanup {
        VoiceCleanup {
            is_on: false,
            low_cut_on: true,
            low_cut_frequency: 80.0,
            noise_removal_on: true,
            noise_removal_strength: 1.0,
            noise_gate_on: true,
            noise_gate_threshold: -50.0,
            leveling_on: true,
        }
    }
}

/// The level of each sound track and the microphone's Voice cleanup (Swift `AudioEdits`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioEdits {
    pub microphone: AudioTrackLevel,
    pub system_audio: AudioTrackLevel,
    pub voice_cleanup: VoiceCleanup,
}

raw_enum!(
    /// Swift `MotionBlur.Scope`.
    MotionBlurScope { Off = "off", Zooms = "zooms", ZoomsAndCursor = "zoomsAndCursor" }
);

/// Swift `MotionBlur`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionBlur {
    pub scope: MotionBlurScope,
    /// Degrees of one frame: 180 is half a frame.
    pub shutter_angle: f64,
}

impl MotionBlur {
    pub const SHUTTER_RANGE: (f64, f64) = (30.0, 360.0);
}

impl Default for MotionBlur {
    fn default() -> MotionBlur {
        MotionBlur { scope: MotionBlurScope::ZoomsAndCursor, shutter_angle: 180.0 }
    }
}

/// What the viewer chose, applied when a frame is drawn (Swift `Edits`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectEdits {
    pub cursor: CursorSettings,
    pub clicks: ClickHighlight,
    pub keystrokes: KeystrokeDisplay,
    /// What the finished video keeps of the recording, in order. A project read from a file always
    /// has at least one.
    pub clips: Vec<Clip>,
    /// Ordered and apart, on the finished video's timeline.
    pub zooms: Vec<Zoom>,
    pub zoom_animation: ZoomAnimation,
    pub background: VideoBackground,
    pub camera: CameraBubble,
    pub audio: AudioEdits,
    pub motion_blur: MotionBlur,
}

/// Swift `RecordingProject`.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingProject {
    pub version: i64,
    pub source: ProjectSource,
    pub events: ProjectEvents,
    pub edits: ProjectEdits,
}

impl RecordingProject {
    pub const CURRENT_VERSION: i64 = 1;

    /// Swift `RecordingProject(source:events:edits:)`: the clips are put into shape at once.
    pub fn new(source: ProjectSource, events: ProjectEvents, edits: ProjectEdits) -> RecordingProject {
        let mut project = RecordingProject { version: Self::CURRENT_VERSION, source, events, edits };
        project.edits.clips = project.timeline().clips;
        project
    }

    /// The project of a recording just made (Swift `newRecording`): every edit at its default, and
    /// Voice cleanup on when there is a Microphone track.
    pub fn new_recording(source: ProjectSource, events: ProjectEvents) -> RecordingProject {
        let has_microphone = source.microphone.is_some();
        let mut project = RecordingProject::new(source, events, ProjectEdits::default());
        if has_microphone {
            project.edits.audio.voice_cleanup.is_on = true;
        }
        project
    }

    /// The clips as the finished video plays them.
    pub fn timeline(&self) -> ClipTimeline {
        ClipTimeline::new(&self.edits.clips, self.source.duration, self.source.fps)
    }

    /// The finished video's length: what the clips keep of the recording.
    pub fn output_duration(&self) -> f64 {
        self.timeline().duration()
    }
}

impl Default for RecordingProject {
    fn default() -> RecordingProject {
        RecordingProject::new(ProjectSource::default(), ProjectEvents::default(), ProjectEdits::default())
    }
}

/// Where a pointer track is between samples (Swift `PointerTrack`): straight lines between samples.
/// Before the first sample the pointer waits there, and after the last it stays.
pub fn pointer_position(samples: &[PointerSample], t: f64) -> Option<(f64, f64)> {
    let (first, last) = (samples.first()?, samples.last()?);
    if t <= first.t {
        return Some((first.x, first.y));
    }
    if t >= last.t {
        return Some((last.x, last.y));
    }
    let (mut low, mut high) = (0, samples.len() - 1);
    while high - low > 1 {
        let mid = (low + high) / 2;
        if samples[mid].t <= t {
            low = mid;
        } else {
            high = mid;
        }
    }
    let (a, b) = (samples[low], samples[high]);
    let f = if b.t > a.t { (t - a.t) / (b.t - a.t) } else { 1.0 };
    Some((a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    time: f64,
    x: f64,
    y: f64,
}

/// Collects raw pointer readings from a clock that is not the video's, then puts them on the
/// video's timeline (Swift `PointerTrackBuilder`). A run of equal positions keeps its first and
/// last reading only.
#[derive(Clone, Debug, Default)]
pub struct PointerTrackBuilder {
    kept: Vec<Reading>,
    pending_still: Option<Reading>,
}

impl PointerTrackBuilder {
    pub fn add(&mut self, time: f64, x: f64, y: f64) {
        let reading = Reading { time, x, y };
        if let Some(last) = self.kept.last()
            && last.x == x
            && last.y == y
        {
            self.pending_still = Some(reading);
            return;
        }
        if let Some(pending) = self.pending_still.take() {
            self.kept.push(pending);
        }
        self.kept.push(reading);
    }

    /// Times become seconds after `first_frame_time`. Readings before the first frame collapse to
    /// the one nearest it, and readings after `last_time` to the one nearest it.
    pub fn samples(&self, first_frame_time: f64, last_time: f64) -> Vec<PointerSample> {
        let mut all = self.kept.clone();
        if let Some(p) = self.pending_still {
            all.push(p);
        }
        if all.is_empty() {
            return Vec::new();
        }
        let start = all.iter().rposition(|r| r.time <= first_frame_time).unwrap_or(0);
        let end = all.iter().position(|r| r.time >= last_time).unwrap_or(all.len() - 1);
        if start > end {
            return Vec::new();
        }
        all[start..=end].iter().map(|r| PointerSample { t: r.time - first_frame_time, x: r.x, y: r.y }).collect()
    }
}

/// The names inside a project folder (Swift `RecordingProjectFile`). A project is a folder that
/// holds `project.json` and the source video it names; a new one is a package `<name>.cornermarkvideo`.
pub struct ProjectFile;

impl ProjectFile {
    pub const VIDEO: &'static str = "screen.mp4";
    pub const MICROPHONE: &'static str = "mic.m4a";
    pub const SYSTEM_AUDIO: &'static str = "system.m4a";
    pub const PROJECT: &'static str = "project.json";
    pub const CAMERA: &'static str = "camera.mp4";
    pub const PACKAGE_EXTENSION: &'static str = "cornermarkvideo";

    /// The name a person reads: the folder's name without the package extension.
    pub fn display_name(folder: &Path) -> String {
        let is_package = folder.extension().is_some_and(|e| e.to_string_lossy().to_lowercase() == Self::PACKAGE_EXTENSION);
        let name = if is_package { folder.file_stem() } else { folder.file_name() };
        name.map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The source video of the project in `folder`, as its project file names it.
    pub fn video_file(folder: &Path) -> PathBuf {
        folder.join(Self::read(folder).map_or_else(|_| Self::VIDEO.to_owned(), |p| p.source.video))
    }

    /// Writes `project.json` atomically, byte for byte as the Swift app writes it.
    pub fn write(project: &RecordingProject, folder: &Path) -> std::io::Result<()> {
        let text = crate::project_json::to_app_json(project);
        let path = folder.join(Self::PROJECT);
        let temporary = folder.join(format!(".{}.{}.tmp", Self::PROJECT, std::process::id()));
        std::fs::write(&temporary, text.as_bytes())?;
        std::fs::rename(&temporary, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
    }

    /// Reads `project.json` with Swift's tolerant rules.
    pub fn read(folder: &Path) -> Result<RecordingProject, crate::project_json::ProjectError> {
        let bytes = std::fs::read(folder.join(Self::PROJECT)).map_err(|e| crate::project_json::ProjectError(e.to_string()))?;
        crate::project_json::from_json_bytes(&bytes)
    }

    /// Copies the project in `folder` to the package `target` with `project` as its project file,
    /// leaving `folder` as it is (Swift `copy(_:from:to:)`). The copy is staged beside `target`
    /// and moved into place, so a half-made copy never shows under `target`'s name.
    pub fn copy(project: &RecordingProject, folder: &Path, target: &Path) -> std::io::Result<()> {
        let parent = target.parent().unwrap_or(Path::new("."));
        let staging = parent.join(format!(".{}.{}", crate::capture_store::new_id(), Self::PACKAGE_EXTENSION));
        let made = copy_folder(folder, &staging).and_then(|()| Self::write(project, &staging)).and_then(|()| {
            if target.exists() {
                std::fs::remove_dir_all(target)?;
            }
            std::fs::rename(&staging, target)
        });
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        made
    }
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
