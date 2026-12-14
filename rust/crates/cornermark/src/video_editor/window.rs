//! The video editor's window (Swift `VideoEditorWindowController`, `HeaderBar`, `TransportBar`,
//! `ExportPanel`): a header with the project's name, its save state and Export; the settings
//! column; the preview the GPU draws; the transport under it; the export panel over the corner.
//!
//! The window owns the project's edits and the playhead. The preview (`cornermark_video::preview`)
//! draws on its own thread and hands frames back through the window's [`AppHandle`]; an export
//! runs on a thread of its own and reports the same way.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use cornermark_core::project::{ProjectEdits, ProjectFile, RecordingProject};
use cornermark_core::video_export::{ExportPlan, ExportQuality, ExportResolution, ExportSettings, VideoCanvas};
use cornermark_design::look::ButtonVariant;
use cornermark_design::{
    Button, ComponentSize, IconButton, Role, Select, SelectItem, SelectState, Separator, Slider, Theme, space, text as type_,
};
use cornermark_l10n::{tr, tr_args};
use cornermark_render::Image;
use cornermark_video::export::{ExportError, ExportReport};
use cornermark_video::preview::Preview;
use cornermark_video::sound::{Mixed, Preparer, SoundPlayer};
use cornermark_video::transport::{Transport, timecode};
use rune::{App, AppHandle, AppSpec, Cx, El, ImageFilter, Key, KeyEvent, Pixels, Tx, col, el, row, text};

use super::sections::Section;
use super::{FrameExport, Services};
use crate::capture::output::Hud;
use crate::language;

pub const SIZE: (f32, f32) = (1200.0, 780.0);
pub const MIN_SIZE: (f32, f32) = (900.0, 600.0);
pub const HEADER: f32 = 52.0;
/// Swift `TransportBar.height`.
pub const TRANSPORT: f32 = 44.0;
/// Room around the picture in the preview area.
const PREVIEW_MARGIN: f32 = 24.0;
/// Preview pixels per point: sharp on a Retina screen, scaled down by Rune elsewhere.
const PREVIEW_DENSITY: f32 = 2.0;
pub const MENU_LAYER: &str = "video.menus";
const EXPORT_WIDTH: f32 = 320.0;

/// Called once as the window closes, after the edits were written.
pub type OnClose = Arc<dyn Fn() + Send + Sync>;

/// Where the export stands (Swift `ExportPhase`).
#[derive(Clone, Debug, PartialEq)]
pub enum ExportPhase {
    Closed,
    Choosing,
    Exporting(f64),
}

/// How the header names the save state (Swift `HeaderBar.Status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Unchanged,
    Edited,
    Saved,
}

pub struct VideoEditorWindow {
    pub folder: PathBuf,
    pub project: RecordingProject,
    /// The project as last written.
    saved: RecordingProject,
    has_saved: bool,
    undo: Vec<ProjectEdits>,
    redo: Vec<ProjectEdits>,
    /// The control whose changes make one undo step (a slider's drag, a trim).
    coalescing: Option<String>,
    pub transport: Transport,
    clock: Instant,
    preview: Option<Preview>,
    pub pixels: Pixels,
    /// The output time of the frame shown, and its size in pixels.
    pub shown: Option<(f64, u32, u32)>,
    /// The preview area in points (x, y, w, h).
    area: [f32; 4],
    pub export: ExportPhase,
    pub export_settings: ExportSettings,
    export_cancel: Option<Arc<AtomicBool>>,
    /// How the last export ended (tests read it).
    pub last_export: Option<Result<ExportReport, ExportError>>,
    pub services: Services,
    handle: Option<AppHandle<VideoEditorWindow>>,
    pub menus: HashMap<String, SelectState>,
    background_picture: Option<Image>,
    pub gradients_expanded: bool,
    on_close: Option<OnClose>,
    pub language_revision: u64,
    language: Option<cornermark_l10n::Subscription>,
    source_bytes: Option<i64>,
    /// The preview's sound (Swift's player half of `PlayerFrames`), and its mix being made.
    pub sound: Option<SoundPlayer>,
    preparer: Option<Preparer>,
    /// The newest mix asked for; an older one that finishes late is not played.
    sound_request: u64,
    /// The cleaned Microphone track for the current settings is being made (Swift
    /// `PreviewMicrophone.isPreparing`); the previous sound plays meanwhile.
    pub voice_preparing: bool,
    /// The sound playing has the microphone as recorded, not cleaned.
    pub plays_recorded_microphone: bool,
    /// False once a render said Noise removal could not run (Swift `AudioPanel.noiseRemovalAvailable`).
    pub noise_removal_available: bool,
    /// The video file has sound of its own (a video opened from a file).
    pub has_own_sound: bool,
    /// The settings column's section (Swift `VideoEditorState.section`).
    pub section: Section,
    /// How the last Export Frame ended: the output time and the picture's size (tests read it).
    pub last_frame_export: Option<Result<(f64, u32, u32), String>>,
    /// The timeline's picked clip, drag and pictures (V2).
    pub timeline: super::timeline::TimelineState,
    /// The picked zoom and a press on the zoom lane.
    pub zooms: super::zooms::ZoomState,
    /// Volume, mute and the full-screen preview (Swift `VideoEditorState`).
    pub playback: Playback,
    /// The Custom ratio's width and height fields.
    pub ratio_edits: [rune::TextEdit; 2],
}

/// How the editor is being watched (Swift `VideoEditorState.volume`, `isMuted`, `isPreviewOnly`).
/// The preview's sound itself is V5's: it plays at [`Playback::level`].
#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    pub volume: f32,
    pub muted: bool,
    /// Whether the recording has any sound; read once on a thread.
    pub has_audio: bool,
    /// The preview fills the window and the editing columns step aside.
    pub preview_only: bool,
    /// The editor took the window full screen for the preview, so leaving gives it back.
    entered_full_screen: bool,
    /// Window changes to make after the handler that asked for them.
    requests: Vec<WindowRequest>,
}

impl Default for Playback {
    fn default() -> Playback {
        Playback { volume: 1.0, muted: false, has_audio: false, preview_only: false, entered_full_screen: false, requests: Vec::new() }
    }
}

impl Playback {
    /// The level the preview plays at: nothing while muted.
    pub fn level(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }
}

/// A change to the window itself, made through the handler's [`Tx`].
#[derive(Clone, Debug, PartialEq)]
pub enum WindowRequest {
    FullScreen(bool),
    Dark(bool),
    Title(String),
}

impl VideoEditorWindow {
    fn new(folder: PathBuf, project: RecordingProject, services: Services) -> VideoEditorWindow {
        let duration = project.output_duration();
        let source_bytes = std::fs::metadata(folder.join(&project.source.video)).ok().map(|m| m.len() as i64);
        let background_picture = cornermark_video::export::background_picture(&project, &folder);
        VideoEditorWindow {
            folder,
            saved: project.clone(),
            project,
            has_saved: false,
            undo: Vec::new(),
            redo: Vec::new(),
            coalescing: None,
            transport: Transport::new(duration),
            clock: Instant::now(),
            preview: None,
            pixels: Pixels::new(),
            shown: None,
            area: [0.0; 4],
            export: ExportPhase::Closed,
            export_settings: ExportSettings::default(),
            export_cancel: None,
            last_export: None,
            services,
            handle: None,
            menus: HashMap::new(),
            background_picture,
            gradients_expanded: false,
            on_close: None,
            language_revision: cornermark_l10n::revision(),
            language: None,
            source_bytes,
            sound: None,
            preparer: None,
            sound_request: 0,
            voice_preparing: false,
            plays_recorded_microphone: true,
            noise_removal_available: true,
            has_own_sound: false,
            section: Section::Cursor,
            last_frame_export: None,
            timeline: Default::default(),
            zooms: Default::default(),
            playback: Playback::default(),
            ratio_edits: Default::default(),
        }
    }

    // MARK: Sound

    /// Starts the preview's sound: the player on the sound output, and the first mix.
    fn start_sound(&mut self) {
        self.sound = Some(SoundPlayer::new(&self.services.sound_output));
        self.apply_volume();
        let handle = self.handle.clone();
        let on_mixed: cornermark_video::sound::OnMixed = Arc::new(move |id, mixed| {
            if let Some(h) = &handle {
                h.update(move |s, _| s.sound_mixed(id, mixed));
            }
        });
        let video = self.folder.join(&self.project.source.video);
        self.preparer = Some(Preparer::new(self.folder.clone(), video, on_mixed));
        self.ask_sound();
    }

    /// Asks for a new mix when the clips or the audio edits changed (Swift `PreviewMicrophone.update`).
    fn ask_sound(&mut self) {
        let Some(preparer) = &mut self.preparer else { return };
        if let Some(id) = preparer.update(&self.project) {
            self.sound_request = id;
            self.voice_preparing = preparer.needs_cleaning(&self.project);
        }
    }

    /// A mix is ready: the newest one takes over at the same place without stopping.
    pub fn sound_mixed(&mut self, id: u64, mixed: Mixed) {
        if id != self.sound_request {
            return;
        }
        self.voice_preparing = false;
        if mixed.report.noise_removal_unavailable {
            self.noise_removal_available = false;
        }
        self.plays_recorded_microphone = !self.project.edits.audio.voice_cleanup.is_on;
        self.has_own_sound = self.has_own_sound
            || (mixed.stereo.is_some() && self.project.source.microphone.is_none() && self.project.source.system_audio.is_none());
        if let Some(player) = &self.sound {
            player.set_sound(mixed.stereo);
        }
    }

    pub(super) fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// The playhead, seconds into the finished video.
    pub fn playhead(&self) -> f64 {
        self.transport.time(self.now())
    }

    pub fn save_state(&self) -> SaveState {
        if self.project != self.saved {
            SaveState::Edited
        } else if self.has_saved {
            SaveState::Saved
        } else {
            SaveState::Unchanged
        }
    }

    /// The canvas the project draws on (Swift `VideoCanvas`).
    pub fn canvas(&self) -> VideoCanvas {
        VideoCanvas::of(&self.project)
    }

    // MARK: Preview

    /// The picture's size in points inside the preview area: the canvas's shape, as large as fits.
    pub fn picture_size(&self) -> (f32, f32) {
        let c = self.canvas();
        // Watching full screen, the picture reaches the window's edges (Swift `preview.inset = 0`).
        let margin = if self.playback.preview_only { 0.0 } else { PREVIEW_MARGIN };
        let (aw, ah) = ((self.area[2] - 2.0 * margin).max(1.0), (self.area[3] - 2.0 * margin).max(1.0));
        let k = (aw / c.width as f32).min(ah / c.height as f32);
        ((c.width as f32 * k).max(1.0), (c.height as f32 * k).max(1.0))
    }

    /// The pixels the preview draws: the picture's points at [`PREVIEW_DENSITY`], never more
    /// than the export's own size.
    fn preview_pixels(&self) -> (u32, u32) {
        let (w, h) = self.picture_size();
        let (fw, fh) = ExportPlan::canvas_pixels(&self.project);
        let k = (PREVIEW_DENSITY).min(fw as f32 / w).min(fh as f32 / h).max(0.1);
        (((w * k).round() as u32).max(2), ((h * k).round() as u32).max(2))
    }

    fn layout_preview(&mut self, r: [f32; 4]) {
        if self.area == r {
            return;
        }
        self.area = r;
        self.start_preview();
        let (w, h) = self.preview_pixels();
        if let Some(p) = &self.preview {
            p.set_size(w, h);
        }
    }

    /// Starts the preview once the window knows its size and has a GPU.
    fn start_preview(&mut self) {
        if self.preview.is_some() || self.area[2] <= 0.0 {
            return;
        }
        let gpu = match (self.services.gpu)() {
            Ok(gpu) => gpu,
            Err(e) => {
                crate::log::error(&format!("video preview unavailable: {e}"));
                return;
            }
        };
        let handle = self.handle.clone();
        let on_frame: cornermark_video::preview::OnFrame = Arc::new(move || {
            if let Some(h) = &handle {
                h.update(|s, _| s.take_frame());
            }
        });
        let video = self.folder.join(&self.project.source.video);
        let preview = Preview::new(gpu, video, self.project.clone(), self.background_picture.clone(), self.preview_pixels(), on_frame);
        preview.pause(self.playhead());
        self.preview = Some(preview);
    }

    /// Shows the newest frame the preview drew, and stops at the end once playing reaches it.
    pub fn take_frame(&mut self) {
        if let Some(frame) = self.preview.as_ref().and_then(Preview::latest) {
            self.pixels.set(frame.width, frame.height, frame.rgba);
            self.shown = Some((frame.time, frame.width, frame.height));
        }
        let now = self.now();
        if self.transport.settle(now) {
            let at = self.transport.time(now);
            if let Some(p) = &self.preview {
                p.pause(at);
            }
            if let Some(sound) = &self.sound {
                sound.pause(at);
            }
        }
    }

    pub(super) fn follow(&self) {
        let now = self.now();
        match self.transport.state() {
            cornermark_video::transport::TransportState::Paused { at } => {
                if let Some(sound) = &self.sound {
                    sound.pause(at);
                }
                if let Some(p) = &self.preview {
                    p.pause(at);
                }
            }
            cornermark_video::transport::TransportState::Playing { from, since } => {
                let elapsed = (now - since).max(0.0);
                if let Some(sound) = &self.sound {
                    sound.play(from + elapsed);
                }
                if let Some(p) = &self.preview {
                    p.play(from, Instant::now() - std::time::Duration::from_secs_f64(elapsed));
                }
            }
        }
    }

    // MARK: Transport

    pub fn toggle_playback(&mut self) {
        let now = self.now();
        self.transport.toggle(now);
        self.follow();
    }

    pub fn seek(&mut self, t: f64) {
        let now = self.now();
        self.transport.seek(t, now);
        self.follow();
    }

    /// One frame back or ahead, paused.
    pub fn step(&mut self, frames: i64) {
        let now = self.now();
        let fps = self.project.source.fps.max(1) as f64;
        let at = ((self.transport.time(now) * fps).round() + frames as f64) / fps;
        self.transport.pause(now);
        self.transport.seek(at, now);
        self.follow();
    }

    // MARK: Edits

    /// Changes the edits; a run of one `key` (a slider's drag) is one undo step.
    pub fn edit(&mut self, change: impl FnOnce(&mut ProjectEdits), key: Option<&'static str>) {
        let mut edits = self.project.edits.clone();
        change(&mut edits);
        self.commit(edits, key.map(str::to_owned), None, None);
    }

    /// Takes `edits` as one undo step, or into the open one when `key` is the last step's key
    /// (Swift `commit`). Clips that change keep only clip `keeping` picked, and the playhead goes
    /// to `playhead` (or stays).
    pub(super) fn commit(&mut self, edits: ProjectEdits, key: Option<String>, keeping: Option<usize>, playhead: Option<f64>) {
        if edits == self.project.edits {
            return;
        }
        if key.is_none() || key != self.coalescing {
            self.undo.push(self.project.edits.clone());
            self.redo.clear();
        }
        self.coalescing = key;
        let t = playhead.unwrap_or_else(|| self.playhead());
        self.show(edits, keeping, t);
    }

    /// Closes the open undo step, so the next change starts its own.
    pub(super) fn end_coalescing(&mut self) {
        self.coalescing = None;
    }

    fn show(&mut self, edits: ProjectEdits, keeping: Option<usize>, playhead: f64) {
        let clips_changed = edits.clips != self.project.edits.clips;
        self.project.edits = edits;
        if let Some(p) = &self.preview {
            // A new shape (padding, ratio) changes the preview's size too.
            let (w, h) = self.preview_pixels();
            p.set_size(w, h);
            p.set_project(&self.project, self.background_picture.clone());
        }
        let now = self.now();
        self.transport.set_duration(self.project.output_duration(), playhead, now);
        self.sync_ratio_fields();
        if clips_changed {
            // Indices move when clips come and go, so only an edge edit keeps its clip picked.
            let count = self.project.timeline().clips.len();
            self.timeline.selection = keeping.filter(|&i| i < count);
        }
        self.follow();
        self.ask_sound();
    }

    pub fn undo(&mut self) -> bool {
        self.cancel_trim();
        let Some(edits) = self.undo.pop() else { return false };
        self.redo.push(self.project.edits.clone());
        self.coalescing = None;
        let t = self.playhead();
        self.show(edits, None, t);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.cancel_trim();
        let Some(edits) = self.redo.pop() else { return false };
        self.undo.push(self.project.edits.clone());
        self.coalescing = None;
        let t = self.playhead();
        self.show(edits, None, t);
        true
    }

    // MARK: Watching

    pub fn set_volume(&mut self, level: f32) {
        self.playback.volume = level.clamp(0.0, 1.0);
        self.playback.muted = self.playback.volume == 0.0;
        self.apply_volume();
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.playback.muted = muted;
        if !muted && self.playback.volume == 0.0 {
            self.playback.volume = 1.0;
        }
        self.apply_volume();
    }

    /// The preview's sound plays at the volume, silent while muted (V2's `Playback::level`).
    fn apply_volume(&self) {
        if let Some(sound) = &self.sound {
            sound.set_volume(self.playback.level());
        }
    }

    /// Hides the editing columns so the preview fills the window, dark, and takes the window full
    /// screen (Swift `setPreviewOnly`).
    pub fn set_preview_only(&mut self, on: bool) {
        if on == self.playback.preview_only {
            return;
        }
        self.playback.preview_only = on;
        if on {
            self.close_export();
        }
        if on || self.playback.entered_full_screen {
            self.playback.entered_full_screen = on;
            self.playback.requests.push(WindowRequest::FullScreen(on));
        }
        self.playback.requests.push(WindowRequest::Dark(on));
    }

    /// Makes the window changes the last handler asked for.
    pub fn apply_window_requests(&mut self, tx: &mut Tx) {
        for r in std::mem::take(&mut self.playback.requests) {
            match r {
                WindowRequest::FullScreen(on) => tx.set_full_screen(on),
                WindowRequest::Dark(on) => tx.set_color_scheme(if on { rune::ColorScheme::Dark } else { rune::ColorScheme::System }),
                WindowRequest::Title(title) => tx.set_title(title),
            }
        }
    }

    /// Escape: leaves the full-screen preview, else lets the picked zoom go, else the picked clip
    /// (Swift `escape`).
    pub fn escape(&mut self) -> bool {
        if self.playback.preview_only {
            self.set_preview_only(false);
            return true;
        }
        if self.escape_zoom() {
            return true;
        }
        if self.timeline.selection.is_some() {
            self.select_clip(None);
            return true;
        }
        false
    }

    /// Puts the picture at `path` behind the recording: copied into the project folder (Swift
    /// `useBackgroundImage`). False when it could not be read or copied.
    pub fn use_background_image(&mut self, path: &Path) -> bool {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
        let Ok(bytes) = std::fs::read(path) else { return false };
        let Some(decoded) = cornermark_platform::decode_image(&bytes) else {
            (self.services.notify)(Hud::warning(&tr_args("{file} could not be added. Choose another image.", &[("file", name.into())])));
            return false;
        };
        let mut file = name.clone();
        let mut n = 2;
        while self.folder.join(&file).exists() && std::fs::read(self.folder.join(&file)).ok().as_deref() != Some(&bytes[..]) {
            let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = Path::new(&name).extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
            file = format!("{stem} {n}{ext}");
            n += 1;
        }
        if std::fs::write(self.folder.join(&file), &bytes).is_err() {
            return false;
        }
        self.background_picture = Some(Image::new(decoded.width, decoded.height, decoded.rgba));
        self.edit(
            |e| {
                e.background.image = Some(file);
                e.background.fill = cornermark_core::project::VideoFill::Image;
            },
            None,
        );
        true
    }

    // MARK: Saving

    /// Writes changed edits to `project.json` (Swift `save`). False when it could not.
    pub fn save(&mut self) -> bool {
        if self.project == self.saved {
            return true;
        }
        match ProjectFile::write(&self.project, &self.folder) {
            Ok(()) => {
                self.saved = self.project.clone();
                self.has_saved = true;
                crate::links::log(&format!("video project saved project={} result=saved", self.name()));
                true
            }
            Err(e) => {
                crate::log::error(&format!("video project save failed: {e}"));
                (self.services.notify)(Hud::warning(&tr("Could not save the edits. Choose File > Save As to keep them somewhere else.")));
                false
            }
        }
    }

    /// Asks where to write a copy of the project, then writes it there and goes on editing the
    /// copy (Swift `chooseAndSaveAs`).
    pub fn choose_and_save_as(&mut self) {
        let Some(target) = (self.services.choose_save_location)(&ProjectFile::display_name(&self.folder)) else { return };
        if let Err(e) = self.save_as(&target) {
            crate::log::error(&format!("video project save as failed: {e}"));
            (self.services.notify)(Hud::warning(&tr("Could not save the edits. Choose File > Save As to keep them somewhere else.")));
        }
    }

    /// Copies the project, edits included, to the package `target` and edits the copy from now
    /// on. The project it leaves keeps what was last saved there (Swift `saveAs`).
    pub fn save_as(&mut self, target: &Path) -> std::io::Result<()> {
        let mut target = target.to_path_buf();
        if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case(ProjectFile::PACKAGE_EXTENSION)) {
            let mut name = target.file_name().map(|n| n.to_os_string()).unwrap_or_default();
            name.push(format!(".{}", ProjectFile::PACKAGE_EXTENSION));
            target.set_file_name(name);
        }
        let here = std::fs::canonicalize(&self.folder).unwrap_or_else(|_| self.folder.clone());
        let parent = target.parent().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())).unwrap_or_default();
        let there = parent.join(target.file_name().unwrap_or_default());
        if there == here {
            self.save();
            return Ok(());
        }
        if there.starts_with(&here) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "a project cannot be saved inside itself"));
        }
        ProjectFile::copy(&self.project, &self.folder, &there)?;
        let from = std::mem::replace(&mut self.folder, there.clone());
        self.saved = self.project.clone();
        self.has_saved = true;
        self.playback.requests.push(WindowRequest::Title(ProjectFile::display_name(&there)));
        crate::links::log(&format!(
            "video project saved as project={} from={}",
            there.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
            from.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ));
        (self.services.saved_as)(&from, &there, &self.project);
        Ok(())
    }

    fn name(&self) -> String {
        self.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    // MARK: Export

    pub fn open_export(&mut self) {
        if self.export == ExportPhase::Closed {
            self.export = ExportPhase::Choosing;
        }
    }

    pub fn close_export(&mut self) {
        if self.export == ExportPhase::Choosing {
            self.export = ExportPhase::Closed;
        }
    }

    pub fn plan(&self) -> ExportPlan {
        ExportPlan::new(&self.project, self.export_settings, self.source_bytes)
    }

    /// Writes changed edits, then exports the project as it is now on a thread of its own
    /// (Swift `startExport`). Edits made meanwhile go into the next export.
    pub fn start_export(&mut self) {
        if self.export != ExportPhase::Choosing {
            return;
        }
        if !self.save() {
            (self.services.notify)(Hud::warning(&tr(
                "Could not save the edits, so nothing was exported. Check that the recording's folder can be written to.",
            )));
            return;
        }
        let gpu = match (self.services.gpu)() {
            Ok(gpu) => gpu,
            Err(e) => {
                self.export_ended(Err(ExportError::Writer(e.to_string())));
                return;
            }
        };
        let plan = self.plan();
        crate::links::log(&format!(
            "video export started project={} size={}x{} fps={} frames={} bitRate={} estimatedBytes={}",
            self.name(),
            plan.width,
            plan.height,
            plan.fps,
            plan.frame_count,
            plan.bit_rate,
            plan.estimated_bytes
        ));
        let folder = (self.services.export_folder)();
        let _ = std::fs::create_dir_all(&folder);
        let output = unique_file(&folder, &ProjectFile::display_name(&self.folder));
        let cancel = Arc::new(AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        self.export = ExportPhase::Exporting(0.0);
        let (project, settings, project_folder, handle) =
            (self.project.clone(), self.export_settings, self.folder.clone(), self.handle.clone());
        std::thread::Builder::new()
            .name("video.export".into())
            .spawn(move || {
                let progressed = handle.clone();
                let progress = move |f: f64| {
                    if let Some(h) = &progressed {
                        h.update(move |s, _| s.export_progressed(f));
                    }
                };
                let result = cornermark_video::export::export(&gpu, &project, &project_folder, settings, &output, &progress, &cancel);
                if let Some(h) = handle {
                    h.update(move |s, _| s.export_ended(result));
                }
            })
            .expect("an export thread");
    }

    pub fn cancel_export(&mut self) {
        if let Some(c) = &self.export_cancel {
            c.store(true, Ordering::Relaxed);
        }
    }

    fn export_progressed(&mut self, fraction: f64) {
        if let ExportPhase::Exporting(shown) = self.export
            && fraction > shown
        {
            self.export = ExportPhase::Exporting(fraction);
        }
    }

    fn export_ended(&mut self, result: Result<ExportReport, ExportError>) {
        let reached = match self.export {
            ExportPhase::Exporting(f) => f,
            _ => 0.0,
        };
        self.export_cancel = None;
        match &result {
            Ok(report) => {
                self.export = ExportPhase::Closed;
                (self.services.exported)(&self.folder, report);
            }
            Err(ExportError::Cancelled) => {
                self.export = ExportPhase::Choosing;
                crate::links::log(&format!("video export cancelled project={} at={reached:.2}", self.name()));
            }
            Err(e) => {
                self.export = ExportPhase::Choosing;
                crate::log::error(&format!("video export failed project={}: {e}", self.name()));
                (self.services.notify)(Hud::warning(&tr(
                    "Could not export the video. Check that the disk has free space, then export again.",
                )));
            }
        }
        self.last_export = Some(result);
    }

    /// Draws the frame at the playhead the way export would, sharp and at the original size, on
    /// a thread of its own, and hands it to the app as a capture (Swift `exportFrame`).
    pub fn export_frame(&mut self) {
        let t = self.playhead();
        let source = &self.project.source;
        let point_scale = if source.pixel_width > 0 { source.pixel_width as f64 / source.point_width.max(1.0) } else { 1.0 };
        let (project, folder, services, handle) = (self.project.clone(), self.folder.clone(), self.services.clone(), self.handle.clone());
        std::thread::Builder::new()
            .name("video.frame".into())
            .spawn(move || {
                let result = (services.gpu)()
                    .map_err(|e| e.to_string())
                    .and_then(|gpu| cornermark_video::export::frame(&gpu, &project, &folder, t).map_err(|e| e.to_string()))
                    .map(|image| FrameExport { image, output_time: t, point_scale });
                let seen = result.as_ref().map(|f| (f.output_time, f.image.width(), f.image.height())).map_err(Clone::clone);
                (services.frame_exported)(&folder, result);
                if let Some(h) = handle {
                    h.update(move |s, _| s.last_frame_export = Some(seen));
                }
            })
            .expect("a frame export thread");
    }

    // MARK: Keys

    pub fn key(&mut self, e: &KeyEvent) -> bool {
        let m = e.mods;
        if e.is_command('s') && m.shift {
            self.choose_and_save_as();
            return true;
        }
        if e.is_command('s') {
            self.save();
            return true;
        }
        if e.is_command('b') {
            // The picked zoom first, else the clip under the playhead (Swift `splitSelection`).
            if self.split_picked_zoom().is_none() {
                self.split_at_playhead();
            }
            return true;
        }
        // ⌃⌘F on macOS; F11 on Windows, its full-screen key.
        let full_screen = if cornermark_platform::FULL_SCREEN_IS_F11 { e.key == Key::Function(11) } else { e.is_command('f') && m.ctrl };
        if full_screen {
            let on = !self.playback.preview_only;
            self.set_preview_only(on);
            return true;
        }
        if e.is_command('z') {
            if m.shift {
                self.redo();
            } else {
                self.undo();
            }
            return true;
        }
        if e.is_command('e') {
            if m.shift {
                self.export_frame();
            } else {
                self.open_export();
            }
            return true;
        }
        if m.cmd || m.ctrl || m.alt {
            return false;
        }
        match &e.key {
            Key::Escape if self.export == ExportPhase::Choosing => self.close_export(),
            Key::Escape => return self.escape(),
            Key::Enter if self.export == ExportPhase::Choosing => self.start_export(),
            Key::Text(t) if t == " " => self.toggle_playback(),
            Key::Backspace | Key::Delete => {
                // The picked zoom first (Swift `deleteSelection`).
                if !self.delete_picked_zoom() {
                    self.delete_clip();
                }
            }
            // Unfocused, the arrows still step the playhead as the timeline's do.
            Key::Left | Key::Right | Key::Home | Key::End => return self.timeline_key(e),
            _ => return false,
        }
        true
    }
}

/// `<name>.mp4` in `folder`, or `<name> 2.mp4` … when taken (Swift `uniqueFile`).
pub fn unique_file(folder: &Path, name: &str) -> PathBuf {
    let mut path = folder.join(format!("{name}.mp4"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name} {n}.mp4"));
        n += 1;
    }
    path
}

/// "0:01.25" in the language's digits.
pub fn timecode_text(seconds: f64) -> String {
    let loc = cornermark_l10n::current();
    timecode(seconds)
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => loc.format(i64::from(d)),
            None => c.to_string(),
        })
        .collect()
}

/// A file size the way Swift's `ByteCountFormatter` (file style, KB to GB) writes it.
pub fn bytes_text(count: i64) -> String {
    let loc = cornermark_l10n::current();
    let n = count.max(0) as f64;
    let (value, unit) = if n >= 1e9 {
        ((n / 1e9 * 100.0).round() / 100.0, "GB")
    } else if n >= 1e6 {
        ((n / 1e6 * 10.0).round() / 10.0, "MB")
    } else {
        ((n / 1e3).round().max(1.0), "KB")
    };
    format!("{} {unit}", loc.format(value))
}

fn number(n: i64) -> String {
    crate::capture::overlay::readout_number(n)
}

fn on_key(s: &mut VideoEditorWindow, e: &KeyEvent, tx: &mut Tx) -> bool {
    let used = s.key(e);
    if used {
        tx.instant();
    }
    s.apply_window_requests(tx);
    used
}

fn init() -> VideoEditorWindow {
    VideoEditorWindow::new(PathBuf::new(), RecordingProject::default(), Services::inert())
}

/// The window closes: changed edits are written (Swift `windowWillClose`), an export under
/// way stops.
fn on_window_close(s: &mut VideoEditorWindow, _: &mut Tx) {
    s.cancel_export();
    if s.project != s.saved && ProjectFile::write(&s.project, &s.folder).is_err() {
        (s.services.notify)(Hud::warning(&tr("Could not save the edits. Check that the project's folder can be written to.")));
    }
    crate::links::log(&format!("video editor closed project={}", s.name()));
    s.preview = None;
    s.sound = None;
    s.preparer = None;
    if let Some(f) = s.on_close.take() {
        f();
    }
}

/// The editor on `project` in `folder` as an app of its own: what [`super::VideoEditors`]
/// opens and what headless tests drive. `export` opens the export panel and starts at once.
pub fn app(
    folder: PathBuf,
    project: RecordingProject,
    services: Services,
    on_close: Option<OnClose>,
    export: bool,
) -> App<VideoEditorWindow> {
    cornermark_design::register_fonts();
    let title = ProjectFile::display_name(&folder);
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        on_key: Some(on_key),
        min_size: Some(MIN_SIZE),
        ..AppSpec::new(Box::leak(title.into_boxed_str()), SIZE, init, view)
    })
    .chrome(rune::Chrome { full_size_content: true, traffic_lights: None, drag_regions: true })
    .on_close(on_window_close);
    let handle = app.handle();
    let (own, follow) = (handle.clone(), handle.clone());
    handle.update(move |s, _| {
        *s = VideoEditorWindow::new(folder, project, services);
        s.sync_ratio_fields();
        s.on_close = on_close;
        s.handle = Some(own);
        s.start_sound();
        s.language = Some(cornermark_l10n::on_change(move |_| {
            let revision = cornermark_l10n::revision();
            follow.update(move |s, _| s.language_revision = revision);
        }));
        s.prepare();
        if export {
            s.open_export();
            s.start_export();
        }
    });
    app
}

impl VideoEditorWindow {
    /// Reads what the editor reads once, on a thread: the clip lane's pictures and whether the
    /// recording has sound (Swift `prepare`).
    fn prepare(&mut self) {
        let (Some(handle), duration) = (self.handle.clone(), self.project.source.duration) else { return };
        let (project, folder) = (self.project.clone(), self.folder.clone());
        let _ = std::thread::Builder::new().name("video.thumbnails".into()).spawn(move || {
            let has_audio = cornermark_video::thumbnails::has_sound(&project, &folder);
            handle.update(move |s, _| s.playback.has_audio = has_audio);
            use cornermark_video::thumbnails::{COUNT, MAX_SIDE, thumbnails};
            let pictures = thumbnails(&folder.join(&project.source.video), duration, COUNT, MAX_SIDE, &AtomicBool::new(false));
            handle.update(move |s, _| s.thumbnails_ready(pictures));
        });
    }
}

// MARK: View

fn view(s: &VideoEditorWindow, cx: &mut Cx<VideoEditorWindow>) -> El {
    // Watching is a dark surface, like the capture overlay (Swift `applyLayout`).
    let t = if s.playback.preview_only { Theme::from_cx(cx).dark() } else { Theme::from_cx(cx) };
    let preview = col()
        .key("video.previewColumn")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(preview_area(s, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(transport(s, t));
    if s.playback.preview_only {
        return col()
            .key("video.window")
            .w_full()
            .h_full()
            .fill(t.c(Role::BgWindow))
            .dir(language::direction())
            .child(preview.w_full())
            .child(el().absolute(0.0, 0.0).w_full().h_full().overlay_target(MENU_LAYER));
    }
    let body = row()
        .key("video.body")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(super::sections::column(s, cx, t))
        .child(el().w(1.0).h_full().fill(t.c(Role::Separator)))
        .child(preview);
    let mut window = col()
        .key("video.window")
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(header(s, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(body)
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(super::timeline::view(s, t));
    if s.export != ExportPhase::Closed {
        window = window
            .child(row().absolute(0.0, HEADER + space::S8).w_full().pr(space::S12).child(el().grow(1.0)).child(export_panel(s, cx, t)));
    }
    window.child(el().absolute(0.0, 0.0).w_full().h_full().overlay_target(MENU_LAYER))
}

fn header(s: &VideoEditorWindow, t: Theme) -> El {
    let status = match s.save_state() {
        SaveState::Unchanged => None,
        SaveState::Edited if crate::actions::KeyLabels::windows_wording() => Some((
            tr("Edited"),
            tr_args(
                "Your edits are saved when you close the window. Press {shortcut} to save now.",
                &[("shortcut", crate::actions::windows_shortcut(crate::actions::modifiers::CONTROL, "S").into())],
            ),
        )),
        SaveState::Edited => Some((tr("Edited"), tr("Your edits are saved when you close the window. Press Command-S to save now."))),
        SaveState::Saved => Some((tr("Saved"), tr("Your edits are saved in the project."))),
    };
    let mut title = row()
        .gap(space::S8)
        .items_center()
        .child(text(ProjectFile::display_name(&s.folder)).font(type_::HEADING).color(t.c(Role::TextPrimary)).truncate().key("video.title"));
    if let Some((label, help)) = status {
        title = title.child(text(label).font(type_::CAPTION).color(t.c(Role::TextSecondary)).help(help).key("video.saveState"));
    }
    let export = Button::new(tr("Export"))
        .variant(ButtonVariant::Primary)
        .symbol("square.and.arrow.up")
        .size(ComponentSize::Regular)
        .build(t)
        .key("video.export")
        .help(tr("Export the edited video"))
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.open_export();
            tx.instant();
        });
    row()
        .key("video.header")
        .w_full()
        .h(HEADER)
        .items_center()
        // Room for the window buttons under the transparent title bar.
        .pl(80.0)
        .pr(space::S12)
        .gap(space::S8)
        .window_drag()
        .child(title)
        .child(el().grow(1.0))
        .child(export)
}

fn preview_area(s: &VideoEditorWindow, t: Theme) -> El {
    let (w, h) = s.picture_size();
    let mut area = el()
        .key("video.previewArea")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .fill(t.c(Role::BgCanvas))
        .center()
        .on_layout(|s: &mut VideoEditorWindow, r| s.layout_preview(r));
    if s.shown.is_some() {
        area = area.child(
            el().key("video.preview").size(w, h).pixels(&s.pixels).image_filter(ImageFilter::Linear).label(tr("Preview")).on_press(
                |s: &mut VideoEditorWindow, tx: &mut Tx| {
                    s.toggle_playback();
                    tx.instant();
                },
            ),
        );
    }
    area
}

/// The row under the preview (Swift `TransportBar`): the time on the left; go to start, a round
/// play or pause and go to end centred under the picture; on the right the clip edits at the
/// playhead, the volume and the full-screen preview switch.
fn transport(s: &VideoEditorWindow, t: Theme) -> El {
    let now = s.playhead();
    let duration = s.transport.duration();
    let playing = s.transport.is_playing();
    let press = |f: fn(&mut VideoEditorWindow)| {
        move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            f(s);
            s.apply_window_requests(tx);
            tx.instant();
        }
    };
    let start = IconButton::new("backward.end.fill", tr("Go to Start"))
        .disabled(now <= 0.0)
        .build(t)
        .key("video.start")
        .on_press(press(|s| s.seek(0.0)));
    let play = if playing { IconButton::new("pause.fill", tr("Pause (Space)")) } else { IconButton::new("play.fill", tr("Play (Space)")) }
        .size(ComponentSize::Large)
        .tone(cornermark_design::look::IconTone::Round)
        .disabled(duration <= 0.0)
        .build(t)
        .key(if playing { "video.pause" } else { "video.play" })
        .on_press(press(VideoEditorWindow::toggle_playback));
    let end =
        IconButton::new("forward.end.fill", tr("Go to End")).disabled(now >= duration).build(t).key("video.end").on_press(press(|s| {
            let end = s.transport.duration();
            s.seek(end);
        }));
    let (current, total) = (timecode_text(now), timecode_text(duration));
    let readout = tr_args("{current} / {duration}", &[("current", current.clone().into()), ("duration", total.clone().into())]);
    let spoken = tr_args("{current} of {duration}", &[("current", current.into()), ("duration", total.into())]);
    let (can_split, can_delete) = (s.can_split(), s.can_delete());
    let split = IconButton::new("scissors", split_help()).disabled(!can_split).build(t).key("video.split").on_press(press(|s| {
        s.split_at_playhead();
    }));
    let keeps_one = tr("A video keeps at least one clip");
    let mut delete =
        IconButton::new("trash", tr("Delete Clip (\u{232B})")).disabled(!can_delete).build(t).key("video.deleteClip").on_press(press(
            |s| {
                s.delete_clip();
            },
        ));
    if !can_delete {
        delete = delete.help(keeps_one);
    }
    // A recording without sound has nothing to turn up: the speaker stays, off and saying why,
    // and the slider steps aside instead of showing a level nothing plays at.
    let p = &s.playback;
    let no_sound = tr("This recording has no sound");
    let mut speaker =
        if p.muted { IconButton::new("speaker.slash.fill", tr("Unmute")) } else { IconButton::new("speaker.wave.2.fill", tr("Mute")) }
            .disabled(!p.has_audio)
            .build(t)
            .key(if p.muted { "video.unmute" } else { "video.mute" })
            .on_press(press(|s| {
                let muted = !s.playback.muted;
                s.set_muted(muted);
            }));
    if !p.has_audio {
        speaker = speaker.help(no_sound);
    }
    let full = if p.preview_only {
        IconButton::new("arrow.down.right.and.arrow.up.left", tr("Exit Full Screen Preview (Esc)")).build(t).key("video.exitFullscreen")
    } else {
        IconButton::new("arrow.up.left.and.arrow.down.right", tr("Full Screen Preview")).build(t).key("video.fullscreen")
    }
    .on_press(press(|s| {
        let on = !s.playback.preview_only;
        s.set_preview_only(on);
    }));
    let mut right = row()
        .items_center()
        .gap(space::S4)
        .child(split)
        .child(delete)
        .child(el().w(space::S4))
        .child(Separator::vertical().build(t).h(space::S16))
        .child(el().w(space::S4))
        .child(speaker);
    if p.has_audio {
        let level = p.level();
        let volume = Slider::new(tr("Volume"), f64::from(level), 0.0, 1.0)
            .style(cornermark_design::SliderStyle::Field)
            .value_text(crate::pins::model::percent((level * 100.0).round() as u32))
            .width(80.0)
            .build(t, |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
                s.set_volume(v as f32);
                tx.instant();
            })
            .key("video.volume");
        right = right.child(volume).child(el().w(space::S8));
    }
    right = right.child(full);
    let playback = row().items_center().gap(space::S8).child(start).child(play).child(end);
    el().key("video.transport")
        .w_full()
        .h(TRANSPORT)
        .child(
            row()
                .w_full()
                .h_full()
                .items_center()
                .px(space::S12)
                .child(
                    text(readout)
                        .font(type_::READOUT)
                        .color(t.c(Role::TextPrimary))
                        // A time code keeps its shape in every language.
                        .dir(rune::Direction::Ltr)
                        .label(spoken)
                        .key("video.time"),
                )
                .child(super::audio::cleanup_notice(s, t))
                .child(el().grow(1.0))
                .child(right),
        )
        // Play sits under the picture it plays.
        .child(row().absolute(0.0, 0.0).w_full().h_full().center().child(playback))
}

fn export_panel(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme) -> El {
    let exporting = matches!(s.export, ExportPhase::Exporting(_));
    let plan = s.plan();
    let size = bytes_text(plan.estimated_bytes);
    let facts = |extra: &str| {
        let args = [
            ("width", number(plan.width).into()),
            ("height", number(plan.height).into()),
            ("fps", number(plan.fps).into()),
            ("duration", timecode_text(plan.duration()).into()),
            ("size", extra.to_owned().into()),
        ];
        if extra.is_empty() {
            tr_args("{width} × {height}, {fps} fps, {duration}, H.264", &args)
        } else {
            tr_args("{width} × {height}, {fps} fps, {duration}, about {size}", &args)
        }
    };
    let mut body = col().w(EXPORT_WIDTH).padding(space::S16).gap(space::S12).child(
        text(if exporting { tr("Exporting video") } else { tr("Export") })
            .font(type_::HEADING)
            .color(t.c(Role::TextPrimary))
            .key("video.exportTitle"),
    );
    if let ExportPhase::Exporting(fraction) = s.export {
        let bar = el()
            .key("video.exportProgress")
            .w(EXPORT_WIDTH - 2.0 * space::S16)
            .h(6.0)
            .radius(3.0)
            .fill(t.c(Role::BgControl))
            .label(tr("Export progress"))
            .child(
                el().w((EXPORT_WIDTH - 2.0 * space::S16) * fraction.clamp(0.0, 1.0) as f32).h(6.0).radius(3.0).fill(t.c(Role::AccentSolid)),
            );
        body = body
            .child(bar)
            .child(text(facts(&size)).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().key("video.exportDetails"));
        let cancel = Button::new(tr("Cancel")).variant(ButtonVariant::Secondary).build(t).key("video.exportCancel").on_press(
            |s: &mut VideoEditorWindow, tx: &mut Tx| {
                s.cancel_export();
                tx.instant();
            },
        );
        body = body.child(row().child(el().grow(1.0)).child(cancel));
    } else {
        let choices = ExportResolution::choices(&s.project);
        let titles: Vec<SelectItem> = choices
            .iter()
            .map(|&option| {
                let p = ExportPlan::new(&s.project, ExportSettings { resolution: option, quality: s.export_settings.quality }, None);
                let args = [("width", number(p.width).into()), ("height", number(p.height).into())];
                SelectItem::new(if option == ExportResolution::Original {
                    tr_args("{width} × {height} (Original)", &args)
                } else {
                    tr_args("{width} × {height}", &args)
                })
            })
            .collect();
        let selected = choices.iter().position(|&c| c == s.export_settings.resolution).unwrap_or(0);
        let state = s.menus.get("video.export.resolution").cloned().unwrap_or_default();
        let resolution = Select::new("video.export.resolution", tr("Resolution"), titles, selected)
            .width(EXPORT_WIDTH - 2.0 * space::S16 - 80.0)
            .state(&state)
            .place_in(cx)
            .in_layer(MENU_LAYER)
            .build(
                t,
                |s: &mut VideoEditorWindow| s.menus.entry("video.export.resolution".to_owned()).or_default(),
                move |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
                    if let Some(&c) = choices.get(i) {
                        s.export_settings.resolution = c;
                    }
                    tx.instant();
                },
            );
        let qualities: Vec<String> = ExportQuality::ALL.iter().map(|q| quality_title(*q)).collect();
        let quality_refs: Vec<&str> = qualities.iter().map(String::as_str).collect();
        let current = ExportQuality::ALL.iter().position(|&q| q == s.export_settings.quality).unwrap_or(2);
        let quality = cornermark_design::Segments::labels(&quality_refs).selected(current).size(ComponentSize::Small).build(
            t,
            |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
                s.export_settings.quality = ExportQuality::ALL[i.min(2)];
                tx.instant();
            },
        );
        let line = |label: String, control: El| {
            row()
                .items_center()
                .gap(space::S8)
                .child(text(label).font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(72.0))
                .child(control)
        };
        let cancel = Button::new(tr("Cancel")).variant(ButtonVariant::Secondary).build(t).key("video.exportClose").on_press(
            |s: &mut VideoEditorWindow, tx: &mut Tx| {
                s.close_export();
                tx.instant();
            },
        );
        let start =
            Button::new(tr("Export")).variant(ButtonVariant::Primary).shortcut("\u{21A9}").build(t).key("video.exportStart").on_press(
                |s: &mut VideoEditorWindow, tx: &mut Tx| {
                    s.start_export();
                    tx.instant();
                },
            );
        body = body
            .child(line(tr("Resolution"), resolution.key("video.exportResolution")))
            .child(line(tr("Quality"), quality.key("video.exportQuality")))
            .child(line(tr("Size"), {
                let estimate = tr_args("About {size}", &[("size", size.into())]);
                text(estimate.clone()).font(type_::BODY).color(t.c(Role::TextPrimary)).label(estimate).key("video.exportEstimate")
            }))
            .child(Separator::horizontal().build(t).w(EXPORT_WIDTH - 2.0 * space::S16))
            .child(text(facts("")).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().key("video.exportDetails"))
            .child(row().gap(space::S8).child(el().grow(1.0)).child(cancel).child(start));
    }
    cornermark_design::Elevation::FLOATING
        .apply(el().key("video.exportPanel").w(EXPORT_WIDTH).radius(cornermark_design::radius::LG).fill(t.c(Role::BgRaised)).child(body))
}

/// Swift `ExportQuality.localizedTitle`.
pub fn quality_title(q: ExportQuality) -> String {
    match q {
        ExportQuality::Low => tr("Low"),
        ExportQuality::Medium => cornermark_l10n::tr_ctx("Medium", "quality"),
        ExportQuality::High => tr("High"),
    }
}

/// The Split button's tooltip with this platform's keys.
fn split_help() -> String {
    if crate::actions::KeyLabels::windows_wording() {
        tr_args(
            "Split Clip at Playhead ({shortcut})",
            &[("shortcut", crate::actions::windows_shortcut(crate::actions::modifiers::CONTROL, "B").into())],
        )
    } else {
        tr("Split Clip at Playhead (\u{2318}B)")
    }
}
