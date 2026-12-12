//! Parsed links reach the feature they name (Swift `AppCoordinator.perform`), through the
//! `Features` seam with a fake that records each call.

use std::path::{Path, PathBuf};

use cornermark::dispatch::{Feature, Features, Outcome, ShellFeatures, perform};
use cornermark::url_action::{CameraChange, CaptureMode, RecordingControl, RecordingStyle, RecordingTarget, parse};

/// Takes every action and writes down what it was asked.
#[derive(Default)]
struct Fake {
    recording: bool,
    calls: Vec<String>,
}

impl Fake {
    fn did(&mut self, call: String) -> Outcome {
        self.calls.push(call);
        Outcome::Done
    }
}

impl Features for Fake {
    fn is_recording(&self) -> bool {
        self.recording
    }
    fn capture(&mut self, mode: CaptureMode) -> Outcome {
        self.did(format!("capture {mode:?}"))
    }
    fn capture_text(&mut self) -> Outcome {
        self.did("capture text".into())
    }
    fn open_history(&mut self) -> Outcome {
        self.did("history".into())
    }
    fn open_settings(&mut self) -> Outcome {
        self.did("settings".into())
    }
    fn check_for_updates(&mut self) -> Outcome {
        self.did("check for updates".into())
    }
    fn whats_new(&mut self) -> Outcome {
        self.did("whats new".into())
    }
    fn restore_last_overlay(&mut self) -> Outcome {
        self.did("restore overlay".into())
    }
    fn hide_overlays(&mut self) -> Outcome {
        self.did("hide overlays".into())
    }
    fn open_file(&mut self, file: &Path) -> Outcome {
        self.did(format!("open file {}", file.display()))
    }
    fn open_recording(&mut self, folder: &Path) -> Outcome {
        self.did(format!("open recording {}", folder.display()))
    }
    fn export_recording(&mut self, folder: &Path) -> Outcome {
        self.did(format!("export recording {}", folder.display()))
    }
    fn start_recording(&mut self, target: RecordingTarget, style: RecordingStyle) -> Outcome {
        self.did(format!("start recording {target:?} {style:?}"))
    }
    fn stop_recording(&mut self) -> Outcome {
        self.did("stop recording".into())
    }
    fn control_recording(&mut self, control: RecordingControl) -> Outcome {
        self.did(format!("control recording {control:?}"))
    }
    fn change_camera(&mut self, change: CameraChange) -> Outcome {
        self.did(format!("camera {change:?}"))
    }
    fn open_recording_test_window(&mut self) -> Outcome {
        self.did("test window".into())
    }
    fn film_video_editor(&mut self, folder: &Path, scene: &str) -> Outcome {
        self.did(format!("film {} {scene}", folder.display()))
    }
}

fn run(link: &str, fake: &mut Fake) -> Outcome {
    perform(&parse(link, "cornermark-dev", 5).unwrap(), fake)
}

#[test]
fn each_link_reaches_its_feature() {
    let cases: &[(&str, &str)] = &[
        ("all-in-one", "capture AllInOne"),
        ("capture-area", "capture Area"),
        ("capture-window", "capture Window"),
        ("capture-fullscreen", "capture Fullscreen"),
        ("previous-area", "capture PreviousArea"),
        ("scrolling", "capture Scrolling"),
        ("timer?seconds=3", "capture Timed { seconds: 3 }"),
        ("record-screen", "capture Recording"),
        ("ocr", "capture text"),
        ("history", "history"),
        ("settings", "settings"),
        ("check-for-updates", "check for updates"),
        ("whats-new", "whats new"),
        ("restore-overlay", "restore overlay"),
        ("hide-overlays", "hide overlays"),
        ("record?window=7&style=gif", "start recording Window(7) Gif"),
        ("record/stop", "stop recording"),
        ("record/pause", "control recording Pause"),
        ("record/resume", "control recording Resume"),
        ("record/restart", "control recording Restart"),
        ("record/discard", "control recording Discard"),
        ("record/test-window", "test window"),
    ];
    for (path, want) in cases {
        let mut fake = Fake::default();
        assert_eq!(run(&format!("cornermark-dev://{path}"), &mut fake), Outcome::Done, "{path}");
        assert_eq!(fake.calls, [*want], "{path}");
    }
    let mut fake = Fake::default();
    run("cornermark-dev://record/camera?mirror=1", &mut fake);
    assert!(fake.calls[0].starts_with("camera ") && fake.calls[0].contains("mirrored: Some(true)"), "{:?}", fake.calls);
}

#[test]
fn record_screen_stops_a_recording_under_way() {
    let mut fake = Fake { recording: true, ..Fake::default() };
    run("cornermark-dev://record-screen", &mut fake);
    assert_eq!(fake.calls, ["stop recording"]);
    // Only the recording tile toggles; other captures still start.
    run("cornermark-dev://capture-area", &mut fake);
    assert_eq!(fake.calls, ["stop recording", "capture Area"]);
}

#[test]
fn file_actions_carry_their_paths() {
    let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("cornermark-dispatch-{}", std::process::id()));
    let project: PathBuf = dir.join("P.cornermarkvideo");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("project.json"), b"{}").unwrap();
    let png = dir.join("a.png");
    std::fs::write(&png, b"x").unwrap();
    let (p, i) = (project.to_str().unwrap(), png.to_str().unwrap());
    let mut fake = Fake::default();
    if cfg!(unix) {
        run(&format!("cornermark-dev://open?path={i}"), &mut fake);
        run(&format!("cornermark-dev://edit-recording?path={p}"), &mut fake);
        run(&format!("cornermark-dev://edit-recording?path={p}&export=1"), &mut fake);
        run(&format!("cornermark-dev://record/test-window?editor={p}&scene=E1"), &mut fake);
        assert_eq!(
            fake.calls,
            [format!("open file {i}"), format!("open recording {p}"), format!("export recording {p}"), format!("film {p} E1")]
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Nothing is ported behind the live app's features yet: each action says which feature it waits for.
#[test]
fn the_live_app_reports_features_that_are_not_ported_yet() {
    let cases: &[(&str, Feature)] = &[
        ("capture-area", Feature::Capture),
        ("record-screen", Feature::Capture),
        ("ocr", Feature::TextRecognition),
        ("history", Feature::History),
        ("settings", Feature::Settings),
        ("check-for-updates", Feature::Updates),
        ("whats-new", Feature::WhatsNew),
        ("restore-overlay", Feature::QuickAccess),
        ("hide-overlays", Feature::QuickAccess),
        ("record?display=1", Feature::Recording),
        ("record/stop", Feature::Recording),
        ("record/pause", Feature::Recording),
        ("record/camera", Feature::Camera),
        ("record/test-window", Feature::RecordingTestWindow),
    ];
    for (path, feature) in cases {
        let action = parse(&format!("cornermark-dev://{path}"), "cornermark-dev", 5).unwrap();
        assert_eq!(perform(&action, &mut ShellFeatures::default()), Outcome::NotAvailableYet(*feature), "{path}");
    }
}
