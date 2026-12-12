//! The video editor (V1; Swift `CornermarkVideoEditor`'s window and `VideoEditing.swift`): a
//! Record Project (`.cornermarkvideo`) opens from History, a Quick Access card, a link or the
//! system (Finder, Explorer), shows a GPU-drawn preview with its background, padding, corner
//! radius, shadow and ratio, plays, and exports a hardware-encoded H.264 MP4 that joins History
//! and shows a card.
//!
//! The engine is `cornermark-video` (compositor, preview, export, import); this module is the
//! window around it:
//! - [`window`]: the Rune window (header, settings column, preview, transport, export panel),
//!   its keys and the project's saving and undo.
//! - [`panel`]: the Background settings (fill, ratio, padding, shadow, corners).
//! - [`motion_blur`]: the Motion blur settings (scope, shutter angle), below Background.
//! - [`VideoEditors`]: opens one window per project folder and reaches the rest of the app.
//!
//! - [`timeline`]: the ruler, the zoom lane and the clip lane with split, trim and delete (V2).
//!
//! Later tickets add to it: V3 zooms and motion blur, V4 the pointer, clicks, camera, keystrokes and Export
//! Frame, V5/V6 Track levels and Voice cleanup (sections beside Background in the settings column).

pub mod audio;
pub mod motion_blur;
pub mod panel;
pub mod sections;
pub mod timeline;
pub mod window;
pub mod zooms;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cornermark_core::project::{ProjectFile, RecordingProject};
use cornermark_l10n::{tr, tr_args};
use cornermark_video::export::ExportReport;
use cornermark_video::{Gpu, GpuError};
use rune::AppHandle;

use crate::Shell;
use crate::capture::output::Hud;
use crate::dispatch::Outcome;
pub use window::VideoEditorWindow;

/// A finished export, for History and Quick Access: the project it came from and the report.
pub type OnExported = Arc<dyn Fn(&Path, &ExportReport) + Send + Sync>;

/// Lists a project made from a video file.
pub type ListedProject = Arc<dyn Fn(&Path, &RecordingProject) + Send + Sync>;

/// A frame exported as a picture (Swift `FrameExportEvent`): the project, and the frame or why
/// it could not be drawn.
pub type OnFrameExported = Arc<dyn Fn(&Path, Result<FrameExport, String>) + Send + Sync>;

/// The finished video's frame at the playhead, sharp, at the original size (Swift `FrameExport`).
#[derive(Clone, Debug)]
pub struct FrameExport {
    pub image: cornermark_render::Image,
    /// Seconds into the finished video.
    pub output_time: f64,
    /// Pixels per recorded point, so the picture keeps the recording's density.
    pub point_scale: f64,
}

/// What the editor reaches outside its window. [`Services::inert`] reaches nothing (tests).
#[derive(Clone)]
pub struct Services {
    /// Shows a confirmation or a warning.
    pub notify: Arc<dyn Fn(Hud) + Send + Sync>,
    /// Where an export is written before History takes it (Swift `exportFolder`: the store's
    /// incoming folder, on its volume).
    pub export_folder: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    /// A finished export (Swift `exportFinished`).
    pub exported: OnExported,
    /// Asks for a picture to put behind the recording (Swift `chooseImage`).
    pub open_image: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    /// The system colour picker (Swift's colour well).
    pub pick_color: Arc<dyn Fn(cornermark_core::document::Rgba) -> Option<cornermark_core::document::Rgba> + Send + Sync>,
    /// The GPU the preview and export draw on, made once.
    pub gpu: Arc<dyn Fn() -> Result<Gpu, GpuError> + Send + Sync>,
    /// The save folder of the Recording settings, where a project made from a video file goes.
    pub save_folder: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    /// Lists a project made from a video file in History (Swift `listProject`).
    pub listed_project: ListedProject,
    /// Where the preview's sound plays: the system's output, or nothing (tests hand a fake sink).
    pub sound_output: cornermark_video::sound::OpenOutput,
    /// An exported frame becomes a capture (Swift `frameExported` → `handleCaptured`).
    pub frame_exported: OnFrameExported,
    /// Asks where Save As writes, offering a name (Swift `chooseSaveLocation`).
    pub choose_save_location: ChooseLocation,
    /// Save As wrote a copy and the editor moved to it: the folder it left, the one it edits now
    /// and the project (Swift `onSaveAs`).
    pub saved_as: SavedAs,
}

/// Asks where to write, offering a name; `None` when cancelled.
pub type ChooseLocation = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// Save As moved an editor from one folder to another.
pub type SavedAs = Arc<dyn Fn(&Path, &Path, &RecordingProject) + Send + Sync>;

impl Services {
    /// Nothing outside: exports land in the temporary folder and go nowhere.
    pub fn inert() -> Services {
        Services {
            notify: Arc::new(|_| {}),
            export_folder: Arc::new(std::env::temp_dir),
            exported: Arc::new(|_, _| {}),
            open_image: Arc::new(|| None),
            pick_color: Arc::new(|_| None),
            gpu: shared_gpu(),
            save_folder: Arc::new(std::env::temp_dir),
            listed_project: Arc::new(|_, _| {}),
            sound_output: cornermark_video::sound::no_output(),
            frame_exported: Arc::new(|_, _| {}),
            choose_save_location: Arc::new(|_| None),
            saved_as: Arc::new(|_, _, _| {}),
        }
    }
}

/// One GPU for every editor of the process, made on first use.
pub fn shared_gpu() -> Arc<dyn Fn() -> Result<Gpu, GpuError> + Send + Sync> {
    static GPU: OnceLock<Result<Gpu, GpuError>> = OnceLock::new();
    Arc::new(|| GPU.get_or_init(Gpu::new).clone())
}

/// Why a project did not open (Swift `VideoEditorError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    NoProject(String),
    NoVideo(String),
}

impl OpenError {
    /// What went wrong and where to look (Swift `openFailure`).
    pub fn message(&self) -> String {
        match self {
            OpenError::NoVideo(_) => tr("Could not open the recording: its video is missing. Look for it in the save folder."),
            OpenError::NoProject(_) => tr("Could not open the recording: its project file is missing or damaged."),
        }
    }
}

/// Reads `project.json` from `folder` and checks that its video is there (Swift
/// `VideoEditorWindowController.open(folder:)`).
pub fn read_project(folder: &Path) -> Result<RecordingProject, OpenError> {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let project = ProjectFile::read(folder).map_err(|_| OpenError::NoProject(name))?;
    if project.source.video.is_empty() || !folder.join(&project.source.video).is_file() {
        return Err(OpenError::NoVideo(project.source.video.clone()));
    }
    Ok(project)
}

/// The window key of the `n`th video editor opened.
pub fn window_key(n: u64) -> String {
    format!("video-editor-{n}")
}

/// Opens video editors in the running app, one per project folder (Swift `videoEditors`).
#[derive(Clone)]
pub struct VideoEditors {
    app: AppHandle<Shell>,
    services: Services,
    opened: Arc<AtomicU64>,
    open: Arc<Mutex<HashMap<PathBuf, (String, rune::WindowHandle)>>>,
}

impl VideoEditors {
    pub fn new(app: AppHandle<Shell>, services: Services) -> VideoEditors {
        VideoEditors { app, services, opened: Arc::default(), open: Arc::default() }
    }

    /// Opens `folder` in the video editor, or brings forward the editor that has it (Swift
    /// `openVideoEditor`). `export` starts an export at once (the `export-recording` link).
    /// Returns the window key; `None` (and a HUD) when the project could not be read.
    pub fn open(&self, folder: &Path, export: bool) -> Option<String> {
        // The same key whichever way the folder was named, so one project never has two editors.
        let key_path = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let name = key_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((key, open)) = self.open.lock().unwrap_or_else(|e| e.into_inner()).get(&key_path).cloned()
            && !open.is_closed()
        {
            crate::links::log(&format!("video editor reopened project={name}"));
            self.app.update(move |_, _| open.focus());
            return Some(key);
        }
        let project = match read_project(&key_path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("cornermark: video editor refused {name}: {e:?}");
                (self.services.notify)(Hud::warning(&e.message()));
                return None;
            }
        };
        let key = window_key(self.opened.fetch_add(1, Ordering::Relaxed) + 1);
        let s = &project.source;
        crate::links::log(&format!(
            "video editor opened project={name} seconds={:.3} size={}x{} pointerSamples={} window={key}",
            s.duration,
            s.pixel_width,
            s.pixel_height,
            project.events.pointer.len()
        ));
        let (mut services, k, open, path) = (self.services.clone(), key.clone(), self.open.clone(), key_path.clone());
        // Save As moves the editor to another folder: it is found there from now on.
        let (moved, outer, moved_key) = (open.clone(), self.services.saved_as.clone(), key.clone());
        services.saved_as = Arc::new(move |from, to, project| {
            {
                let mut open = moved.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = open.remove(from).or_else(|| {
                    let at = open.iter().find(|(_, (k, _))| *k == moved_key).map(|(p, _)| p.clone())?;
                    open.remove(&at)
                }) {
                    open.insert(to.to_path_buf(), entry);
                }
            }
            outer(from, to, project);
        });
        self.app.update(move |_, _| {
            let closed = open.clone();
            let closing = k.clone();
            let on_close: window::OnClose = Arc::new(move || {
                closed.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, (key, _)| *key != closing);
            });
            let app = window::app(path.clone(), project, services, Some(on_close), export);
            let handle = rune::open_window(rune::WindowSpec::from_app(&k, app));
            handle.focus();
            open.lock().unwrap_or_else(|e| e.into_inner()).insert(path, (k, handle));
        });
        Some(key)
    }

    /// Makes a project from a video file in `save_folder` and opens it (Swift `openVideo`).
    /// `listed` puts the new project in History.
    pub fn open_video(&self, file: &Path) -> Outcome {
        match cornermark_video::import::make_project(file, &(self.services.save_folder)()) {
            Ok((folder, project)) => {
                let s = &project.source;
                crate::links::log(&format!(
                    "video opened from file file={} project={} seconds={:.3} size={}x{} fps={}",
                    file.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                    folder.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                    s.duration,
                    s.pixel_width,
                    s.pixel_height,
                    s.fps
                ));
                (self.services.listed_project)(&folder, &project);
                self.open(&folder, false);
            }
            Err(e) => {
                eprintln!("cornermark: video not opened file={}: {e:?}", file.display());
                (self.services.notify)(Hud::warning(&import_failure(&e)));
            }
        }
        Outcome::Done
    }

    /// How many editors were opened.
    pub fn opened(&self) -> u64 {
        self.opened.load(Ordering::Relaxed)
    }
}

/// Swift `importFailure`.
pub fn import_failure(e: &cornermark_video::import::ImportError) -> String {
    use cornermark_video::import::ImportError;
    match e {
        ImportError::NotAVideo => tr("Could not open the file. Choose an MP4 or MOV video."),
        ImportError::NoPicture => tr("Could not open the video: it has no picture. Choose a video that plays in a player."),
        ImportError::Write(_) => {
            tr("Could not open the video. Check that it plays and that the save folder can be written to, then try again.")
        }
    }
}

/// History's Edit on a Record Project (C8's [`crate::history::Seams::open_project`]), with the
/// other seams left to `others`.
pub struct HistorySeams {
    pub editors: VideoEditors,
    pub others: Arc<dyn crate::history::Seams>,
}

impl crate::history::Seams for HistorySeams {
    fn edit_picture(&self, record: &cornermark_core::capture_store::CaptureRecord, image: &Path) -> Outcome {
        self.others.edit_picture(record, image)
    }
    fn open_project(&self, folder: &Path) -> Outcome {
        self.editors.open(folder, false);
        Outcome::Done
    }
    fn make_gif(&self, record: &cornermark_core::capture_store::CaptureRecord) -> Outcome {
        self.others.make_gif(record)
    }
    fn restore_recording(&self, record: &cornermark_core::capture_store::CaptureRecord) -> Outcome {
        self.others.restore_recording(record)
    }
}

/// A project made from a video file joins History, its first frame as the picture (Swift
/// `listProject`).
pub fn list_project(
    history: &crate::history::History,
    folder: &Path,
    project: &RecordingProject,
    kind: cornermark_core::document::CaptureKind,
) {
    let poster = poster(&folder.join(&project.source.video));
    let recording = crate::capture::output::DeliveredRecording {
        path: folder.to_path_buf(),
        format: crate::quick_access::model::RecordingFormat::Project,
        duration: std::time::Duration::from_secs_f64(project.output_duration().max(0.0)),
        kind,
    };
    history.add_recording(&poster, &recording, kind, None);
}

/// A video's first frame, or a black pixel.
fn poster(video: &Path) -> cornermark_capture::Bitmap {
    cornermark_platform::media::first_frame(video)
        .map(|f| {
            let rgba: Vec<u8> = f.data.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            cornermark_capture::Bitmap::new(f.width, f.height, rgba)
        })
        .unwrap_or_else(|_| cornermark_capture::Bitmap::new(1, 1, vec![0, 0, 0, 255]))
}

/// The finished export joins History as a video History keeps, and shows a card or a HUD
/// (Swift `exportFinished`). Any thread.
pub fn list_export(
    history: &crate::history::History,
    cards: Option<&crate::quick_access::QuickAccess>,
    show_card: bool,
    project: &Path,
    report: &ExportReport,
) {
    let poster = poster(&report.path);
    let kind = history
        .list(&cornermark_core::capture_store::CaptureFilter { recordings: Some(true), ..Default::default() })
        .iter()
        .find(|r| r.video.as_ref().is_some_and(|v| std::fs::canonicalize(v.path()).ok().as_deref() == Some(project)))
        .map_or(cornermark_core::document::CaptureKind::Area, |r| r.kind);
    let duration = std::time::Duration::from_secs_f64(report.duration.max(0.0));
    let Some(record) = history.add_owned_video(&poster, &report.path, duration, kind) else {
        history.hud(Hud::warning(&tr("Could not keep the exported video. Check that the disk has free space, then export again.")));
        return;
    };
    let file = record.video.as_ref().map(|v| v.path()).unwrap_or_default();
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    crate::links::log(&format!(
        "video exported project={} record={} file={name} size={}x{} frames={} seconds={:.3} projectSeconds={:.3} bytes={} estimatedBytes={} renderSeconds={:.3} gpu={} card={show_card}",
        project.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
        record.id,
        report.plan.width,
        report.plan.height,
        report.frames_written,
        report.duration,
        report.plan.duration(),
        report.bytes,
        report.plan.estimated_bytes,
        report.render_seconds,
        report.gpu
    ));
    match cards.filter(|_| show_card) {
        Some(cards) => {
            let card = cards.add_recording(
                poster,
                1.0,
                crate::capture::output::DeliveredRecording {
                    path: file,
                    format: crate::quick_access::model::RecordingFormat::Video,
                    duration,
                    kind,
                },
            );
            history.link_card(record.id, card);
        }
        None => history.hud(Hud::done(&tr_args("Exported {name}", &[("name", name.into())]))),
    }
}

/// A project card's Edit (C2's [`crate::quick_access::Seams::edit_recording`]).
pub struct CardSeam(pub VideoEditors);

impl crate::quick_access::Seams for CardSeam {
    fn edit_recording(&self, folder: &Path) -> Outcome {
        self.0.open(folder, false);
        Outcome::Done
    }
}

/// An exported frame becomes a capture (Swift `frameExported`): copied, saved and listed as the
/// capture settings say, with the kind of the recording it came from (Area when History does not
/// list it); a failure shows a HUD. Any thread.
pub fn frame_to_capture(capturer: crate::capture::Capturer, history: Arc<OnceLock<crate::history::History>>) -> OnFrameExported {
    Arc::new(move |folder: &Path, result: Result<FrameExport, String>| {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match result {
            Ok(frame) => {
                let kind = history
                    .get()
                    .and_then(|h| {
                        h.list(&cornermark_core::capture_store::CaptureFilter { recordings: Some(true), ..Default::default() })
                            .iter()
                            .find(|r| r.video.as_ref().is_some_and(|v| std::fs::canonicalize(v.path()).ok().as_deref() == Some(folder)))
                            .map(|r| r.kind)
                    })
                    .unwrap_or(cornermark_core::document::CaptureKind::Area);
                crate::links::log(&format!(
                    "video frame exported project={name} t={:.3} size={}x{} kind={}",
                    frame.output_time,
                    frame.image.width(),
                    frame.image.height(),
                    kind.raw()
                ));
                let image = cornermark_capture::Bitmap::new(frame.image.width(), frame.image.height(), frame.image.rgba().to_vec());
                capturer.deliver_picture(crate::capture::session::CaptureOutput { image, kind, point_scale: frame.point_scale });
            }
            Err(message) => {
                eprintln!("cornermark: video frame export failed project={name}: {message}");
                capturer.huds().show(Hud::warning(&tr(
                    "Could not export the frame. Check that the recording's video is still in its project, then try again.",
                )));
            }
        }
    })
}

/// The live app's services: HUDs, History's incoming folder, History and a card for a finished
/// export, the system's open panel and colour picker. History and the cards are made after the
/// editors, so they arrive through `history` and `cards` once they exist.
pub fn live_services(
    huds: crate::hud::Huds,
    settings: crate::settings::SharedStore,
    default_folder: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    history: Arc<OnceLock<crate::history::History>>,
    cards: Arc<OnceLock<crate::quick_access::QuickAccess>>,
) -> Services {
    let (incoming, exported, listed, copied) = (history.clone(), history.clone(), history.clone(), history);
    let card_settings = settings.clone();
    Services {
        notify: Arc::new(move |hud| huds.show(hud)),
        export_folder: Arc::new(move || incoming.get().map_or_else(std::env::temp_dir, |h| h.store().incoming_directory())),
        exported: Arc::new(move |project, report| {
            let Some(history) = exported.get() else { return };
            let show_card = crate::settings::lock(&card_settings).value().recording.show_quick_access;
            list_export(history, cards.get(), show_card, project, report);
        }),
        open_image: Arc::new(cornermark_platform::open_image_file),
        pick_color: Arc::new(|c: cornermark_core::document::Rgba| {
            cornermark_platform::pick_color([c.r, c.g, c.b, c.a]).map(|[r, g, b, a]| cornermark_core::document::Rgba::new(r, g, b, a))
        }),
        gpu: shared_gpu(),
        save_folder: Arc::new(move || crate::settings::lock(&settings).value().resolved_save_folder(&default_folder())),
        listed_project: Arc::new(move |folder, project| {
            if let Some(h) = listed.get() {
                list_project(h, folder, project, cornermark_core::document::CaptureKind::Imported);
            }
        }),
        sound_output: cornermark_video::sound::system_output(),
        // Set by the app once the capturer exists (`frame_to_capture`).
        frame_exported: Arc::new(|_, _| {}),
        choose_save_location: Arc::new(cornermark_platform::save_video_project_file),
        // The copy joins History as the kind of recording it was copied from (Swift `onSaveAs`).
        saved_as: Arc::new(move |from, to, project| {
            let Some(h) = copied.get() else { return };
            let from = std::fs::canonicalize(from).unwrap_or_else(|_| from.to_path_buf());
            let kind = h
                .list(&cornermark_core::capture_store::CaptureFilter { recordings: Some(true), ..Default::default() })
                .iter()
                .find(|r| r.video.as_ref().is_some_and(|v| std::fs::canonicalize(v.path()).ok().as_deref() == Some(from.as_path())))
                .map_or(cornermark_core::document::CaptureKind::Imported, |r| r.kind);
            list_project(h, to, project, kind);
        }),
    }
}
