//! Runs an [`AppAction`] (Swift `AppCoordinator.perform(_:)`).
//!
//! Every feature an action reaches sits behind [`Features`], one method per feature. A method's
//! default answers [`Outcome::NotAvailableYet`] with the [`Feature`] it belongs to, so a link to a
//! feature that is not ported yet reports that clearly and nothing else happens. The ticket that
//! ports a feature overrides its method in [`ShellFeatures`] (the live app's implementation).

use std::path::Path;

use crate::url_action::{AppAction, CameraChange, CaptureMode, RecordingControl, RecordingStyle, RecordingTarget};

/// A part of the app an action reaches, named for the log and the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Captures and the capture overlay (C1–C5).
    Capture,
    /// Text recognition after an area capture (C6).
    TextRecognition,
    /// The History window (C8).
    History,
    /// The Settings window (S2).
    Settings,
    /// The update check (M2).
    Updates,
    /// What's New (M2).
    WhatsNew,
    /// The Quick Access cards (C2).
    QuickAccess,
    /// Pinning a picture to the screen (C7).
    Pins,
    /// Opening an image in the editor (E1–E4).
    ImageEditor,
    /// Opening, importing or exporting a recording in the video editor (V1–V6).
    VideoEditor,
    /// Recording and its controls (R1–R7).
    Recording,
    /// The recording's camera bubble (R4).
    Camera,
    /// The scripted recording test window (R7).
    RecordingTestWindow,
}

impl Feature {
    /// The name in log lines.
    pub const fn name(self) -> &'static str {
        match self {
            Feature::Capture => "capture",
            Feature::TextRecognition => "text recognition",
            Feature::History => "history",
            Feature::Settings => "settings",
            Feature::Updates => "updates",
            Feature::WhatsNew => "what's new",
            Feature::QuickAccess => "quick access",
            Feature::Pins => "pins",
            Feature::ImageEditor => "image editor",
            Feature::VideoEditor => "video editor",
            Feature::Recording => "recording",
            Feature::Camera => "camera",
            Feature::RecordingTestWindow => "recording test window",
        }
    }
}

/// What running an action came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The feature took the action.
    Done,
    /// The feature is not in the Rust app yet; nothing happened.
    NotAvailableYet(Feature),
}

use Outcome::NotAvailableYet as Later;

/// The app's features as actions reach them. Each default is "not available yet".
pub trait Features {
    /// Whether a recording is under way: the record tile and shortcut then stop it.
    fn is_recording(&self) -> bool {
        false
    }
    /// Where the recording is, for the menu panel's recording rows.
    fn recording_phase(&self) -> crate::menu::model::RecordingPhase {
        crate::menu::model::RecordingPhase::Idle
    }
    fn capture(&mut self, _mode: CaptureMode) -> Outcome {
        Later(Feature::Capture)
    }
    /// An area capture whose text is recognized and copied.
    fn capture_text(&mut self) -> Outcome {
        Later(Feature::TextRecognition)
    }
    fn open_history(&mut self) -> Outcome {
        Later(Feature::History)
    }
    fn open_settings(&mut self) -> Outcome {
        Later(Feature::Settings)
    }
    fn check_for_updates(&mut self) -> Outcome {
        Later(Feature::Updates)
    }
    fn whats_new(&mut self) -> Outcome {
        Later(Feature::WhatsNew)
    }
    fn restore_last_overlay(&mut self) -> Outcome {
        Later(Feature::QuickAccess)
    }
    fn hide_overlays(&mut self) -> Outcome {
        Later(Feature::QuickAccess)
    }
    /// An image opens in the editor; a video opens as a new project (Swift `importFile`).
    fn open_file(&mut self, _file: &Path) -> Outcome {
        Later(Feature::ImageEditor)
    }
    fn open_recording(&mut self, _folder: &Path) -> Outcome {
        Later(Feature::VideoEditor)
    }
    fn export_recording(&mut self, _folder: &Path) -> Outcome {
        Later(Feature::VideoEditor)
    }
    fn start_recording(&mut self, _target: RecordingTarget, _style: RecordingStyle) -> Outcome {
        Later(Feature::Recording)
    }
    fn stop_recording(&mut self) -> Outcome {
        Later(Feature::Recording)
    }
    fn control_recording(&mut self, _control: RecordingControl) -> Outcome {
        Later(Feature::Recording)
    }
    fn change_camera(&mut self, _change: CameraChange) -> Outcome {
        Later(Feature::Camera)
    }
    fn open_recording_test_window(&mut self) -> Outcome {
        Later(Feature::RecordingTestWindow)
    }
    fn film_video_editor(&mut self, _folder: &Path, _scene: &str) -> Outcome {
        Later(Feature::RecordingTestWindow)
    }
    /// The live app's features, so an install can add its own without dropping the others'.
    fn shell_features(&mut self) -> Option<&mut ShellFeatures> {
        None
    }
}

/// Runs `action` on `features`.
pub fn perform(action: &AppAction, features: &mut dyn Features) -> Outcome {
    match action {
        // The same shortcut and tile that start a recording stop it.
        AppAction::Capture(CaptureMode::Recording) if features.is_recording() => features.stop_recording(),
        AppAction::Capture(mode) => features.capture(*mode),
        AppAction::CaptureOcr => features.capture_text(),
        AppAction::OpenHistory => features.open_history(),
        AppAction::OpenSettings => features.open_settings(),
        AppAction::CheckForUpdates => features.check_for_updates(),
        AppAction::WhatsNew => features.whats_new(),
        AppAction::RestoreLastOverlay => features.restore_last_overlay(),
        AppAction::HideOverlays => features.hide_overlays(),
        AppAction::OpenFile(file) => features.open_file(file),
        AppAction::OpenRecording(folder) => features.open_recording(folder),
        AppAction::ExportRecording(folder) => features.export_recording(folder),
        AppAction::StartRecording(target, style) => features.start_recording(*target, *style),
        AppAction::StopRecording => features.stop_recording(),
        AppAction::ControlRecording(control) => features.control_recording(*control),
        AppAction::ChangeCamera(change) => features.change_camera(*change),
        AppAction::OpenRecordingTestWindow => features.open_recording_test_window(),
        AppAction::FilmVideoEditor { folder, scene } => features.film_video_editor(folder, scene),
    }
}

/// The live app's features. Each feature's ticket overrides its method here; the rest report
/// "not available yet". Settings (S2) and What's New (M2) open their windows; in a headless run,
/// which has none, they report not available. Check for Updates (M2) runs in the shell, which
/// `shell` reaches; without it (a bare `ShellFeatures::default()`) it reports not available.
/// Captures go to the capturer `capture::install` puts in `capture` (C1), recordings to the
/// controller `recording::install` puts in `recording` (R1).
#[derive(Default)]
pub struct ShellFeatures {
    pub shell: Option<rune::AppHandle<crate::Shell>>,
    pub capture: Option<crate::capture::Capturer>,
    /// The Quick Access cards `quick_access::install` puts here (C2).
    pub quick_access: Option<crate::quick_access::QuickAccess>,
    pub recording: Option<crate::recording::Recordings>,
    /// Capture history `history::install` puts here: an opened picture joins it (E4).
    pub history: Option<crate::history::History>,
    /// Capture Text, which `text_recognition::install` puts here (C6).
    pub text: Option<crate::text_recognition::TextRecognition>,
    /// The video editor (V1): projects open from links and the system.
    pub video_editors: Option<crate::video_editor::VideoEditors>,
}

impl ShellFeatures {
    pub fn new(shell: rune::AppHandle<crate::Shell>) -> ShellFeatures {
        ShellFeatures { shell: Some(shell), ..ShellFeatures::default() }
    }
}

impl std::fmt::Debug for ShellFeatures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellFeatures")
            .field("shell", &self.shell.is_some())
            .field("capture", &self.capture.is_some())
            .field("quick_access", &self.quick_access.is_some())
            .field("recording", &self.recording.is_some())
            .field("history", &self.history.is_some())
            .field("text", &self.text.is_some())
            .finish()
    }
}

impl Features for ShellFeatures {
    fn shell_features(&mut self) -> Option<&mut ShellFeatures> {
        Some(self)
    }

    fn is_recording(&self) -> bool {
        self.recording.as_ref().is_some_and(crate::recording::Recordings::is_recording)
    }

    fn recording_phase(&self) -> crate::menu::model::RecordingPhase {
        self.recording.as_ref().map_or(crate::menu::model::RecordingPhase::Idle, |r| r.status().phase.panel())
    }

    fn start_recording(&mut self, target: RecordingTarget, style: RecordingStyle) -> Outcome {
        match &self.recording {
            Some(r) => r.start(target, style),
            None => Outcome::NotAvailableYet(Feature::Recording),
        }
    }

    fn stop_recording(&mut self) -> Outcome {
        match &self.recording {
            Some(r) => r.stop(),
            None => Outcome::NotAvailableYet(Feature::Recording),
        }
    }

    fn control_recording(&mut self, control: RecordingControl) -> Outcome {
        match &self.recording {
            Some(r) => r.control(control),
            None => Outcome::NotAvailableYet(Feature::Recording),
        }
    }

    fn change_camera(&mut self, change: CameraChange) -> Outcome {
        match &self.recording {
            Some(r) => r.change_camera(change),
            None => Outcome::NotAvailableYet(Feature::Camera),
        }
    }

    fn capture(&mut self, mode: CaptureMode) -> Outcome {
        match &self.capture {
            Some(capturer) => capturer.begin(mode),
            None => Outcome::NotAvailableYet(Feature::Capture),
        }
    }

    fn capture_text(&mut self) -> Outcome {
        match (&self.text, &self.capture) {
            (Some(text), Some(capturer)) => text.capture(capturer),
            _ => Outcome::NotAvailableYet(Feature::TextRecognition),
        }
    }

    fn restore_last_overlay(&mut self) -> Outcome {
        let Some(cards) = &self.quick_access else { return Outcome::NotAvailableYet(Feature::QuickAccess) };
        cards.restore_last_overlay();
        Outcome::Done
    }

    fn hide_overlays(&mut self) -> Outcome {
        let Some(cards) = &self.quick_access else { return Outcome::NotAvailableYet(Feature::QuickAccess) };
        cards.toggle_hidden();
        Outcome::Done
    }

    fn open_settings(&mut self) -> Outcome {
        if crate::settings::live::open() { Outcome::Done } else { Outcome::NotAvailableYet(Feature::Settings) }
    }

    /// Runs on the shell's next turn (Swift `Task { await updates.perform() }`).
    fn check_for_updates(&mut self) -> Outcome {
        let Some(shell) = &self.shell else { return Outcome::NotAvailableYet(Feature::Updates) };
        shell.update(|s, tx| s.perform_update(tx));
        Outcome::Done
    }

    /// Swift `importFile`: a project folder or a video belongs to the video editor; a picture
    /// joins History and opens in the image editor; anything else is logged.
    fn open_file(&mut self, file: &Path) -> Outcome {
        let raw = file.to_string_lossy();
        if let Ok(folder) = crate::url_action::validated_project_folder(&raw) {
            return self.open_recording(&folder);
        }
        if let Ok(video) = crate::url_action::validated_video(&raw) {
            let Some(editors) = &self.video_editors else { return Outcome::NotAvailableYet(Feature::VideoEditor) };
            return editors.open_video(&video);
        }
        let Ok(image) = crate::url_action::validated_image(&raw) else {
            eprintln!("cornermark: not an image file: {}", file.display());
            return Outcome::Done;
        };
        match &self.history {
            Some(history) => crate::editor::open::open_file(history, &image),
            None => Outcome::NotAvailableYet(Feature::ImageEditor),
        }
    }

    fn open_recording(&mut self, folder: &Path) -> Outcome {
        match &self.video_editors {
            Some(editors) => {
                editors.open(folder, false);
                Outcome::Done
            }
            None => Outcome::NotAvailableYet(Feature::VideoEditor),
        }
    }

    fn export_recording(&mut self, folder: &Path) -> Outcome {
        match &self.video_editors {
            Some(editors) => {
                editors.open(folder, true);
                Outcome::Done
            }
            None => Outcome::NotAvailableYet(Feature::VideoEditor),
        }
    }

    fn open_history(&mut self) -> Outcome {
        if crate::history::live::open() { Outcome::Done } else { Outcome::NotAvailableYet(Feature::History) }
    }

    fn whats_new(&mut self) -> Outcome {
        if crate::whats_new::live::open() { Outcome::Done } else { Outcome::NotAvailableYet(Feature::WhatsNew) }
    }
}
