//! The video editor window drawn headless over a synthetic project (Swift `HarnessExport check`
//! and `VideoEditorWindowController`'s behaviour): the GPU preview shows the recording on its
//! background, the Background settings change it and can be undone, ⌘S writes `project.json`,
//! Space plays, and Export writes an MP4 through the real encoder. Nothing reaches the system:
//! HUDs and the finished export go to fakes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Hud;
use cornermark::video_editor::window::{self, ExportPhase, SIZE, SaveState};
use cornermark::video_editor::{OpenError, Services, VideoEditorWindow, read_project};
use cornermark_core::clip_timeline::Clip;
use cornermark_core::project::{ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject, VideoFill};
use cornermark_platform::media::{self, BgraFrame, MediaError, Mp4Writer, Pixels, VideoSettings};
use cornermark_video::export::ExportReport;
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

/// A 320 × 180, 30 fps project of `frames` frames: frame `n` is grey level `n * 4` with a
/// white block in its top-left quarter. `None` where the system has no H.264 encoder.
fn project(folder: &Path, frames: u32) -> Option<RecordingProject> {
    std::fs::create_dir_all(folder).unwrap();
    let settings = VideoSettings { width: 320, height: 180, fps: 30, bit_rate: 2_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(&folder.join(ProjectFile::VIDEO), &settings) {
        Ok(w) => w,
        Err(MediaError::Unsupported) => {
            eprintln!("SKIPPED: no system H.264 encoder here");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    for n in 0..frames {
        let mut data = vec![(n * 4) as u8; 320 * 180 * 4];
        for y in 0..90 {
            for x in 0..160 {
                data[(y * 320 + x) * 4..(y * 320 + x) * 4 + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        while !writer.is_ready() {
            std::thread::sleep(Duration::from_millis(1));
        }
        writer.append(&Pixels::Bgra(BgraFrame::packed(320, 180, data)), i64::from(n) * 1_000_000_000 / 30).unwrap();
    }
    writer.finish(i64::from(frames) * 1_000_000_000 / 30).unwrap();
    let duration = f64::from(frames) / 30.0;
    let source = ProjectSource {
        pixel_width: 320,
        pixel_height: 180,
        point_width: 160.0,
        point_height: 90.0,
        fps: 30,
        duration,
        ..ProjectSource::default()
    };
    let edits = ProjectEdits { clips: vec![Clip { start: 0.0, end: duration }], ..ProjectEdits::default() };
    let project = RecordingProject::new(source, ProjectEvents::default(), edits);
    ProjectFile::write(&project, folder).unwrap();
    Some(project)
}

#[derive(Default)]
struct Fakes {
    huds: Mutex<Vec<Hud>>,
    exported: Mutex<Vec<(PathBuf, ExportReport)>>,
}

struct World {
    rt: Runtime<VideoEditorWindow>,
    fakes: Arc<Fakes>,
    folder: PathBuf,
    _dir: tempfile::TempDir,
}

fn world(frames: u32) -> Option<World> {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Demo.cornermarkvideo");
    let project = project(&folder, frames)?;
    let fakes = Arc::new(Fakes::default());
    let (f1, f2) = (fakes.clone(), fakes.clone());
    let exports = dir.path().join("exports");
    let services = Services {
        notify: Arc::new(move |hud| f1.huds.lock().unwrap().push(hud)),
        export_folder: Arc::new(move || exports.clone()),
        exported: Arc::new(move |p, r| f2.exported.lock().unwrap().push((p.to_path_buf(), r.clone()))),
        ..Services::inert()
    };
    let app = window::app(folder.clone(), project, services, None, false);
    let mut rt = app.headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let mut w = World { rt, fakes, folder, _dir: dir };
    w.until("the first preview frame", |s| s.shown.is_some());
    Some(w)
}

impl World {
    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    /// Runs frames (real time passes for the preview and export threads) until `done`.
    fn until(&mut self, what: &str, done: impl Fn(&VideoEditorWindow) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(&self.rt.state) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.rt.frame(1.0 / 60.0);
        }
        self.frame();
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.find(key).rect;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }

    /// The preview's pixel at a fraction of its width and height.
    fn preview_pixel(&self, fx: f32, fy: f32) -> [u8; 4] {
        let (_, w, h) = self.rt.state.shown.unwrap();
        let rgba = self.rt.state.pixels.rgba();
        let (x, y) = (((w as f32 * fx) as u32).min(w - 1), ((h as f32 * fy) as u32).min(h - 1));
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

#[test]
fn opening_a_project_shows_its_recording_in_the_gpu_preview() {
    let Some(w) = world(30) else { return };
    let [_, _, pw, ph] = w.find("video.preview").rect;
    assert!((pw / ph - 16.0 / 9.0).abs() < 0.02, "the preview keeps the recording's shape: {pw}×{ph}");
    let (_, width, height) = w.rt.state.shown.unwrap();
    assert!((width as f32 / height as f32 - 16.0 / 9.0).abs() < 0.02);
    assert!(width <= 320, "never more pixels than the export has");
    // Top-left: the white block; bottom-right: frame 0's black.
    assert!(w.preview_pixel(0.25, 0.25)[0] > 230, "{:?}", w.preview_pixel(0.25, 0.25));
    assert!(w.preview_pixel(0.75, 0.75)[0] < 20, "{:?}", w.preview_pixel(0.75, 0.75));
    assert_eq!(w.find("video.time").label.as_deref().map(|l| l.contains("0:00.00")), Some(true));
}

#[test]
fn a_background_frames_the_preview_and_undo_and_save_follow_the_edits() {
    let Some(mut w) = world(30) else { return };
    w.click("video.background.gradient.3");
    assert_eq!(w.rt.state.project.edits.background.fill, VideoFill::Gradient(3));
    assert_eq!(w.rt.state.save_state(), SaveState::Edited);
    // Padding 64 points around 160 × 90: the canvas is 288 × 218, and the preview takes its shape.
    w.until("the framed preview", |s| s.shown.is_some_and(|(_, w, h)| (w as f32 / h as f32 - 288.0 / 218.0).abs() < 0.02));
    let corner = w.preview_pixel(0.02, 0.02);
    assert!(corner[0..3].iter().any(|&c| c > 40), "the corner shows the gradient: {corner:?}");
    // ⌘Z takes the fill back off.
    w.key(Key::Command('z'), cmd());
    assert_eq!(w.rt.state.project.edits.background.fill, VideoFill::None);
    w.key(Key::Command('z'), Mods { cmd: true, shift: true, ..Mods::default() });
    assert_eq!(w.rt.state.project.edits.background.fill, VideoFill::Gradient(3));
    // ⌘S writes the project file as the Swift app reads it.
    w.key(Key::Command('s'), cmd());
    assert_eq!(w.rt.state.save_state(), SaveState::Saved);
    let saved = ProjectFile::read(&w.folder).unwrap();
    assert_eq!(saved.edits.background.fill, VideoFill::Gradient(3));
}

#[test]
fn space_plays_the_preview_and_it_stops_at_the_end() {
    let Some(mut w) = world(30) else { return };
    w.key(Key::Text(" ".into()), Mods::default());
    assert!(w.rt.state.transport.is_playing());
    w.until("a later frame", |s| s.shown.is_some_and(|(t, _, _)| t > 0.3));
    // Frame k is grey level 4k: the picture follows the playhead.
    let grey = w.preview_pixel(0.75, 0.75)[0];
    assert!(grey >= 30, "a later frame shows: {grey}");
    w.until("the end", |s| !s.transport.is_playing());
    assert!((w.rt.state.playhead() - 1.0).abs() < 1e-9);
}

#[test]
fn export_writes_an_mp4_of_the_projects_frames_and_hands_it_on() {
    let Some(mut w) = world(30) else { return };
    w.click("video.background.gradient.1");
    w.click("video.export");
    assert_eq!(w.rt.state.export, ExportPhase::Choosing);
    let estimate = w.find("video.exportEstimate").label.unwrap_or_default();
    assert!(estimate.starts_with("About "), "{estimate}");
    w.click("video.exportStart");
    w.until("the export", |s| s.last_export.is_some());
    let report = w.rt.state.last_export.clone().unwrap().expect("exported");
    assert_eq!(w.rt.state.export, ExportPhase::Closed);
    assert_eq!(report.path.file_name().unwrap(), "Demo.mp4");
    assert_eq!((report.plan.width, report.plan.height), (576, 436));
    let exported = w.fakes.exported.lock().unwrap();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].0, w.folder);
    // Exporting saved the edits first (Swift `startExport`).
    assert_eq!(ProjectFile::read(&w.folder).unwrap().edits.background.fill, VideoFill::Gradient(1));
    let mut count = 0;
    let info = media::read_video(&report.path, &mut |_, _| count += 1).unwrap();
    assert_eq!((info.width, info.height, count), (576, 436, 30));
    assert!(w.fakes.huds.lock().unwrap().is_empty());
}

#[test]
fn escape_closes_the_export_panel_and_return_starts_it() {
    let Some(mut w) = world(15) else { return };
    w.key(Key::Command('e'), cmd());
    assert_eq!(w.rt.state.export, ExportPhase::Choosing);
    w.key(Key::Escape, Mods::default());
    assert_eq!(w.rt.state.export, ExportPhase::Closed);
    w.click("video.export");
    w.key(Key::Enter, Mods::default());
    w.until("the export", |s| s.last_export.is_some());
    assert!(w.rt.state.last_export.as_ref().unwrap().is_ok());
}

#[test]
fn a_project_without_its_video_or_its_file_is_refused_with_swift_s_words() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Broken.cornermarkvideo");
    std::fs::create_dir_all(&folder).unwrap();
    assert!(matches!(read_project(&folder), Err(OpenError::NoProject(_))));
    ProjectFile::write(&RecordingProject::default(), &folder).unwrap();
    let e = read_project(&folder).unwrap_err();
    assert!(matches!(e, OpenError::NoVideo(_)));
    cornermark_l10n::set_language(cornermark_l10n::Language::En);
    assert_eq!(e.message(), "Could not open the recording: its video is missing. Look for it in the save folder.");
}
