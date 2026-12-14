//! Record Project (R7): a `.cornermarkvideo` package with the screen, the pointer, clicks and keys,
//! the Microphone and System audio tracks and the camera apart, as the Swift app writes it; the
//! journal that notes every recording while it runs, and the recovery of one a crash cut off
//! (`fixtures/golden/recording-project/{journal,recovery}.json`); the panel's help window. Films the
//! synthetic display with scripted sound, pointer and camera only; no permission is touched.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::hud::Hud;
use cornermark::recording::journal::{Entry, Journal, recover};
use cornermark::recording::{self, Phase, Recordings, Saved, Services};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::{RecordingStyle, RecordingTarget};
use cornermark_core::capture_store::VideoFormat;
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Rect;
use cornermark_core::project::{ProjectFile, RecordingProject};
use cornermark_core::project_json::to_app_json;
use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_record::SystemEncoders;
use cornermark_record::pointer::{PointerSource, ScriptedPointerSource};
use serde_json::Value;

const NAME: &str = "Cornermark Recording 2026-12-12 at 09.30.00";

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-project-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/recording-project").join(name)
}

fn store() -> SharedStore {
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = 0;
        v.recording.fps = 30;
        v.recording.show_quick_access = false;
    });
    store
}

/// Voice cleanup prepared at a recording's end: the project folder and its Microphone track.
type Prepared = Arc<Mutex<Vec<(PathBuf, Option<String>, bool)>>>;

fn services(dir: &Path, huds: Arc<Mutex<Vec<Hud>>>, prepared: Prepared) -> Services {
    let folder = dir.join("Desktop");
    Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(|| true),
        ask_permission: Arc::new(|| {}),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(100),
        notice: Arc::new(move |h| huds.lock().unwrap().push(h)),
        audio: recording::audio::AudioServices {
            // Noted, not cleaned: the folder's files stay the recording's own in these tests.
            prepare_voice: Arc::new(move |project: &RecordingProject, folder: &Path| {
                prepared.lock().unwrap().push((
                    folder.to_path_buf(),
                    project.source.microphone.clone(),
                    project.edits.audio.voice_cleanup.is_on,
                ))
            }),
            ..recording::audio::AudioServices::scripted()
        },
        input: recording::input::InputServices::scripted(),
    }
}

struct Run {
    dir: PathBuf,
    recordings: Recordings,
    store: SharedStore,
    huds: Arc<Mutex<Vec<Hud>>>,
    saved: Arc<Mutex<Vec<Saved>>>,
    journal: Journal,
    prepared: Prepared,
}

fn controller(name: &str) -> Run {
    let dir = dir(name);
    let huds = Arc::new(Mutex::new(Vec::new()));
    let store = store();
    let prepared = Prepared::default();
    let recordings = Recordings::new(store.clone(), services(&dir, huds.clone(), prepared.clone()));
    recordings.set_pointer(Arc::new(|| Box::new(ScriptedPointerSource::tour()) as Box<dyn PointerSource>));
    let journal = Journal::new(dir.join("unfinished"));
    recordings.set_journal(Some(journal.clone()));
    let saved = Arc::new(Mutex::new(Vec::new()));
    let s = saved.clone();
    recordings.on_saved(Arc::new(move |x| s.lock().unwrap().push(x.clone())));
    Run { dir, recordings, store, huds, saved, journal, prepared }
}

fn wait_for(recordings: &Recordings, phase: Phase) {
    let start = Instant::now();
    while recordings.status().phase != phase {
        assert!(start.elapsed() < Duration::from_secs(10), "never reached {phase:?}: {:?}", recordings.status().phase);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "never {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 320 × 180 points at the synthetic display's bottom-left corner (global, y up).
fn area() -> RecordingTarget {
    RecordingTarget::Display { display: Some(1), area: Some(Rect::new(0.0, 0.0, 320.0, 180.0)) }
}

fn names(folder: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = read.filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned())).collect();
    names.sort();
    names
}

#[test]
fn a_project_recording_keeps_every_track_apart_in_its_package() {
    let run = controller("tracks");
    recording_camera(&run.recordings);
    lock(&run.store).update(|v| {
        v.recording.audio.microphone = true;
        v.recording.audio.system_audio = true;
        v.recording.camera.is_visible = true;
        v.recording.show_cursor = false;
    });
    let r = &run.recordings;
    r.start(area(), RecordingStyle::Editing);
    wait_for(r, Phase::Recording);
    // Noted in the journal while it runs, as the Swift app notes it.
    let entries = run.journal.entries();
    assert_eq!(entries.len(), 1);
    let folder = run.dir.join("Desktop").join(format!("{NAME}.cornermarkvideo"));
    assert_eq!(entries[0].location, folder);
    assert_eq!((entries[0].format, entries[0].kind), (VideoFormat::Project, CaptureKind::Area));
    assert_eq!((entries[0].point_width, entries[0].point_height), (320.0, 180.0));
    std::thread::sleep(Duration::from_millis(1200));
    r.stop();
    wait_for(r, Phase::Idle);
    wait_until("saved", || !run.saved.lock().unwrap().is_empty());

    assert_eq!(names(&folder), ["camera.mp4", "mic.m4a", "project.json", "screen.mp4", "system.m4a"]);
    assert_eq!(names(&run.dir.join("Desktop")), [format!("{NAME}.cornermarkvideo")], "no hidden track files beside it");
    assert!(run.journal.entries().is_empty(), "the journal entry is closed");

    let project = ProjectFile::read(&folder).unwrap();
    let s = &project.source;
    assert_eq!(s.video, "screen.mp4");
    assert_eq!(
        (s.microphone.as_deref(), s.system_audio.as_deref(), s.camera.as_deref()),
        (Some("mic.m4a"), Some("system.m4a"), Some("camera.mp4"))
    );
    assert_eq!((s.pixel_width, s.pixel_height, s.fps), (320, 180, 30));
    assert_eq!((s.point_width, s.point_height), (320.0, 180.0));
    let info = media::video_info(&folder.join("screen.mp4")).unwrap();
    assert!((s.duration - info.duration_ns as f64 / 1e9).abs() < 0.02, "{} vs {}", s.duration, info.duration_ns);
    assert!(!project.events.pointer.is_empty(), "the pointer is a track");
    assert!(project.edits.audio.voice_cleanup.is_on, "a Microphone track turns Voice cleanup on");
    // Its cleaning starts as the recording ends, so the editor opening it often finds it ready.
    assert_eq!(*run.prepared.lock().unwrap(), vec![(folder.clone(), Some("mic.m4a".to_owned()), true)]);
    assert!(!project.edits.cursor.is_visible, "the panel's cursor setting is the project's first look");
    assert_eq!(project.edits.clips.len(), 1);
    // The file is exactly what Swift's encoder writes for the same project.
    assert_eq!(std::fs::read_to_string(folder.join("project.json")).unwrap(), to_app_json(&project));
    // The tracks decode, each on the video's timeline.
    let cam = media::video_info(&folder.join("camera.mp4")).unwrap();
    assert_eq!((cam.width, cam.height), (640, 360));
    assert!((cam.duration_ns - info.duration_ns).abs() < 50_000_000);
    for track in ["mic.m4a", "system.m4a"] {
        let a = cornermark_platform::audio::read_audio(&folder.join(track)).unwrap();
        let seconds = a.channels[0].len() as f64 / a.rate;
        assert!((seconds - s.duration).abs() < 0.1, "{track}: {seconds} vs {}", s.duration);
    }
    let video_audio = cornermark_platform::audio::read_audio(&folder.join("screen.mp4"));
    assert!(video_audio.is_err() || video_audio.unwrap().channels[0].is_empty(), "the video carries no sound of its own");

    let saved = run.saved.lock().unwrap()[0].clone();
    assert_eq!((saved.path.clone(), saved.style), (folder.clone(), RecordingStyle::Editing));
    assert_eq!(saved.name(), NAME, "named without the package extension");
    assert_eq!(saved.poster().width(), 320, "the poster is the video's first frame");
    assert_eq!(r.last_saved(), Some(folder));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

fn recording_camera(r: &Recordings) {
    r.set_camera(recording::camera::CameraServices::synthetic());
}

#[test]
fn a_deleted_project_leaves_no_folder_and_a_restart_keeps_one() {
    let run = controller("discard");
    let r = &run.recordings;
    r.start(area(), RecordingStyle::Editing);
    wait_for(r, Phase::Recording);
    std::thread::sleep(Duration::from_millis(300));
    r.restart();
    wait_for(r, Phase::Recording);
    assert_eq!(run.journal.entries().len(), 1, "the restarted take has its own entry");
    std::thread::sleep(Duration::from_millis(300));
    r.discard();
    wait_for(r, Phase::Idle);
    assert!(names(&run.dir.join("Desktop")).is_empty(), "no folder is left");
    assert!(run.journal.entries().is_empty());
    assert!(run.saved.lock().unwrap().is_empty());
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn two_projects_in_the_same_second_get_their_own_packages() {
    let run = controller("unique");
    let r = &run.recordings;
    for _ in 0..2 {
        r.start(area(), RecordingStyle::Editing);
        wait_for(r, Phase::Recording);
        std::thread::sleep(Duration::from_millis(300));
        r.stop();
        wait_for(r, Phase::Idle);
    }
    wait_until("both saved", || run.saved.lock().unwrap().len() == 2);
    assert_eq!(names(&run.dir.join("Desktop")), [format!("{NAME} 2.cornermarkvideo"), format!("{NAME}.cornermarkvideo")]);
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_video_and_a_gif_are_journaled_too_and_closed_when_saved() {
    let run = controller("video");
    let r = &run.recordings;
    for style in [RecordingStyle::Video, RecordingStyle::Gif] {
        r.start(area(), style);
        wait_for(r, Phase::Recording);
        let entries = run.journal.entries();
        assert_eq!(entries.len(), 1);
        let ext = if style == RecordingStyle::Gif { "gif" } else { "mp4" };
        assert_eq!(entries[0].location.extension().unwrap(), ext, "the entry names what the user gets");
        std::thread::sleep(Duration::from_millis(400));
        r.stop();
        wait_for(r, Phase::Idle);
        wait_until("the entry closed", || run.journal.entries().is_empty());
    }
    std::fs::remove_dir_all(&run.dir).unwrap();
}

// MARK: The journal's format

#[test]
fn the_journal_reads_and_writes_entries_as_the_swift_app_does() {
    let fixture: Value = serde_json::from_slice(&std::fs::read(golden("journal.json")).unwrap()).unwrap();
    // What Swift's `JSONEncoder` wrote reads here.
    for w in fixture["written"].as_array().unwrap() {
        let text = serde_json::to_vec(&w["entry"]).unwrap();
        let e = Entry::from_json(&text).expect("Swift's entry reads");
        assert_eq!(e.id.to_string(), w["entry"]["id"].as_str().unwrap());
        assert_eq!(e.format.raw(), w["entry"]["format"].as_str().unwrap());
        assert_eq!(
            (e.point_width, e.point_height),
            (w["entry"]["pointWidth"].as_f64().unwrap(), w["entry"]["pointHeight"].as_f64().unwrap())
        );
        // Foundation writes file names decomposed (NFD); compare the ASCII ones exactly, and Rust
        // writes the same location back.
        let path = w["path"].as_str().unwrap();
        if path.is_ascii() {
            assert_eq!(e.location, PathBuf::from(path));
            let ours: Value = serde_json::from_str(&e.to_json()).unwrap();
            for k in ["id", "format", "kind", "location"] {
                assert_eq!(ours[k], w["entry"][k], "{k}");
            }
        }
    }
    // The first file is exactly what Rust writes for that entry.
    let first = &fixture["files"][0];
    let e = Entry::from_json(first["text"].as_str().unwrap().as_bytes()).unwrap();
    assert_eq!(e.to_json(), first["text"].as_str().unwrap());
    // From the same folder, Rust keeps the entries Swift keeps.
    let dir = dir("journal-read");
    for f in fixture["files"].as_array().unwrap() {
        std::fs::write(dir.join(f["name"].as_str().unwrap()), f["text"].as_str().unwrap()).unwrap();
    }
    let mut read = Journal::new(&dir).entries();
    read.sort_by_key(|e| e.id.to_string());
    let expected = fixture["read"].as_array().unwrap();
    assert_eq!(read.len(), expected.len());
    for (e, x) in read.iter().zip(expected) {
        assert_eq!(e.id.to_string(), x["id"].as_str().unwrap());
        assert_eq!(e.location, PathBuf::from(x["path"].as_str().unwrap()));
        assert_eq!(e.format.raw(), x["format"].as_str().unwrap());
        assert_eq!(e.kind.raw(), x["kind"].as_str().unwrap());
        assert_eq!(e.point_width, x["pointWidth"].as_f64().unwrap());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// MARK: Recovery

/// Writes `frames` frames of `width` × `height` at `fps`, like the recorder: H.264, one-second
/// fragments. `finish` false leaves it cut off, as a crash would.
fn film(path: &Path, width: u32, height: u32, fps: u32, frames: u32, finish: bool) {
    let settings = VideoSettings { width, height, fps, bit_rate: 2_000_000, real_time: false, fragment_seconds: Some(1.0) };
    let mut writer = Mp4Writer::create(path, &settings).unwrap();
    let frame_ns = 1_000_000_000 / i64::from(fps);
    for i in 0..frames {
        let shade = (i * 7 % 255) as u8;
        let data = vec![shade; width as usize * height as usize * 4];
        let pixels = Pixels::Bgra(BgraFrame::packed(width, height, data));
        let start = Instant::now();
        while !writer.is_ready() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        writer.append(&pixels, i64::from(i) * frame_ns).unwrap();
    }
    if finish {
        writer.finish(i64::from(frames) * frame_ns).unwrap();
    } else {
        // The app died with the writer open: what reached the disk is all there is.
        std::thread::sleep(Duration::from_millis(500));
        std::mem::forget(writer);
    }
}

fn entry(location: &Path, format: VideoFormat, point: (f64, f64)) -> Entry {
    Entry {
        id: cornermark_core::capture_store::new_id(),
        location: location.to_path_buf(),
        format,
        kind: CaptureKind::Area,
        point_width: point.0,
        point_height: point.1,
    }
}

#[test]
fn a_project_cut_off_gets_the_project_file_swift_would_write() {
    let fixture: Value = serde_json::from_slice(&std::fs::read(golden("recovery.json")).unwrap()).unwrap();
    let dir = dir("recover-project");
    for c in fixture.as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let folder = dir.join(format!("{name}.cornermarkvideo"));
        std::fs::create_dir_all(&folder).unwrap();
        let u = |k: &str| c[k].as_u64().unwrap() as u32;
        film(&folder.join("screen.mp4"), u("width"), u("height"), u("fps"), u("frames"), true);
        let e = entry(&folder, VideoFormat::Project, (c["pointWidth"].as_f64().unwrap(), c["pointHeight"].as_f64().unwrap()));
        let finished = recover(&e, &recording::gif::live_convert()).unwrap();
        assert_eq!(finished.pixel_size, (u("width"), u("height")));
        assert!((finished.duration - c["duration"].as_f64().unwrap()).abs() < 1e-3, "{name}: {}", finished.duration);
        let expected = std::fs::read_to_string(golden(c["file"].as_str().unwrap())).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("project.json")).unwrap(), expected, "{name}");
        // Run again on the file it finished: the same file.
        assert_eq!(recover(&e, &recording::gif::live_convert()).unwrap().pixel_size, finished.pixel_size);
        assert!(!names(&folder).iter().any(|n| n.starts_with(".recovering")));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_recording_cut_off_by_a_crash_keeps_its_whole_seconds() {
    if !cfg!(target_os = "macos") {
        // Windows: a writer this test leaves open keeps its file locked, which a crash never does;
        // cornermark-platform's `a_fragmented_recording_cut_off_keeps_its_whole_fragments` cuts one there.
        eprintln!("SKIPPED: macOS only (a writer left open locks its file on Windows)");
        return;
    }
    let run = controller("crash");
    let folder = run.dir.join("Desktop").join(format!("{NAME}.cornermarkvideo"));
    std::fs::create_dir_all(&folder).unwrap();
    film(&folder.join("screen.mp4"), 64, 48, 30, 75, false);
    let e = run.journal.open(&folder, VideoFormat::Project, CaptureKind::Window, Rect::new(0.0, 0.0, 32.0, 24.0)).unwrap();
    assert_eq!(run.journal.entries(), vec![e]);
    run.recordings.recover(&|_| false);
    assert!(run.journal.entries().is_empty(), "the entry is closed");
    let project = ProjectFile::read(&folder).expect("the project file is back");
    assert!(project.source.duration >= 1.0 && project.source.duration <= 2.5, "its whole seconds: {}", project.source.duration);
    assert!(project.events.pointer.is_empty(), "the pointer was only in memory");
    assert!(!project.edits.audio.voice_cleanup.is_on, "a recovered project keeps every edit at its default");
    let saved = run.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1, "listed in history");
    assert_eq!((saved[0].path.clone(), saved[0].style, saved[0].kind), (folder, RecordingStyle::Editing, CaptureKind::Window));
    assert!(run.huds.lock().unwrap().iter().any(|h| h.message == "Recovered a recording that was cut off"));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_recovered_video_gets_its_hidden_sound_back_and_a_listed_one_is_not_listed_again() {
    let run = controller("recover-video");
    let desktop = run.dir.join("Desktop");
    std::fs::create_dir_all(&desktop).unwrap();
    let video = desktop.join(format!("{NAME}.mp4"));
    film(&video, 64, 48, 30, 30, true);
    let mic = recording::audio::track_file(cornermark_record::TrackKind::Microphone, &video);
    let settings =
        cornermark_platform::audio::AudioSettings { rate: 48_000, channels: 1, bit_rate: 96_000, real_time: false, fragment_seconds: None };
    let mut writer = cornermark_platform::audio::AacWriter::create(&mic, &settings).unwrap();
    let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
    writer.append(&tone).unwrap();
    writer.finish().unwrap();
    run.journal.open(&video, VideoFormat::Video, CaptureKind::Area, Rect::new(0.0, 0.0, 64.0, 48.0)).unwrap();
    let listed = video.clone();
    run.recordings.recover(&move |p| p == listed);
    assert!(cornermark_platform::audio::read_audio(&video).is_ok(), "the sound is in the video");
    assert!(!mic.exists(), "and the hidden file is gone");
    assert!(run.saved.lock().unwrap().is_empty(), "History already had it");
    assert!(run.huds.lock().unwrap().iter().any(|h| h.message == "Recovered a recording that was cut off"));
    assert!(run.journal.entries().is_empty());
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_gif_cut_off_is_made_from_its_film_and_a_missing_file_is_dropped() {
    let run = controller("recover-gif");
    let desktop = run.dir.join("Desktop");
    std::fs::create_dir_all(&desktop).unwrap();
    let gif = desktop.join(format!("{NAME}.gif"));
    film(&recording::gif::film_of(&gif), 64, 48, 30, 30, true);
    run.journal.open(&gif, VideoFormat::Gif, CaptureKind::Area, Rect::new(0.0, 0.0, 64.0, 48.0)).unwrap();
    run.journal.open(&desktop.join("gone.mp4"), VideoFormat::Video, CaptureKind::Area, Rect::new(0.0, 0.0, 64.0, 48.0)).unwrap();
    run.recordings.recover(&|_| false);
    assert!(gif.exists() && !recording::gif::film_of(&gif).exists(), "the GIF replaced its film");
    let saved = run.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1, "only the GIF is listed");
    assert_eq!(saved[0].style, RecordingStyle::Gif);
    assert!(run.journal.entries().is_empty(), "both entries are closed");
    assert_eq!(
        recover(&entry(&desktop.join("gone.mp4"), VideoFormat::Video, (1.0, 1.0)), &recording::gif::live_convert()),
        Err(recording::journal::Failure::Missing)
    );
    std::fs::remove_dir_all(&run.dir).unwrap();
}

// MARK: Help

#[test]
fn the_panel_s_help_button_opens_the_project_explanation_and_close_closes_it() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    use cornermark::capture::{self, Services as CaptureServices};
    use cornermark_capture::{DisplaySnapshot, FakeScreenSource, synthetic as capture_synthetic};
    let dir = dir("help");
    let store = store();
    let (mut app, _) = cornermark::hot_keys::install(cornermark::app(), store.clone());
    let shell_store = store.clone();
    app.handle().update(move |s, _| s.settings = shell_store);
    let one: Vec<DisplaySnapshot> = capture_synthetic::golden_displays().into_iter().filter(|d| d.geometry.id == 1).collect();
    struct NoOutputs(PathBuf);
    impl capture::output::Outputs for NoOutputs {
        fn copy_png(&self, _: &[u8]) -> bool {
            true
        }
        fn play_sound(&self) {}
        fn now(&self) -> [i32; 6] {
            [2026, 12, 12, 9, 30, 0]
        }
        fn default_save_folder(&self) -> PathBuf {
            self.0.clone()
        }
    }
    let capture_services = CaptureServices {
        source: Arc::new(FakeScreenSource::new(one)),
        outputs: Arc::new(NoOutputs(dir.join("Desktop"))),
        screen_permission: Arc::new(|| true),
        pointer: Arc::new(|| Some(cornermark_core::geometry::Point::new(50.0, 350.0))),
        ask_permission: Arc::new(|| {}),
        desktop: Arc::new(Arc::new(capture::desktop::FakeDesktop::default())),
    };
    let capturer = capture::install(&mut app, store.clone(), capture_services);
    let huds = Arc::new(Mutex::new(Vec::new()));
    recording::install(&mut app, store.clone(), services(&dir, huds, Prepared::default()), Some(capturer));
    let link = format!("{}://record-screen", cornermark::identity::current().url_scheme);
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.5, "window": "capture-1", "type": "drag", "x": 40, "y": 40, "dx": 520, "dy": 340, "dur": 0.2}},
            {{"t": 0.9, "window": "capture-1", "key": "cornermark.record.help", "type": "click"}},
            {{"t": 1.3, "window": "{help}", "key": "cornermark.record.help.close", "wait_s": 5, "type": "click"}},
            {{"t": 1.6, "type": "move", "x": 10, "y": 10}}]"#,
        help = recording::help::NAME
    );
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let before = recording::help::counts();
    let args = ["--script", script.to_str().unwrap(), "--size", "600x400", "--realtime"];
    app.args(args.map(String::from)).try_run().unwrap();
    let after = recording::help::counts();
    assert_eq!(after.0 - before.0, 1, "the help opened once");
    assert_eq!(after.1 - before.1, 1, "and its Close button closed it");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_help_says_what_the_swift_window_says() {
    assert_eq!(recording::help::title(), "What is a project recording?");
    assert!(recording::help::body().starts_with("Record Project keeps your recording editable."));
}

#[test]
fn a_project_package_from_the_swift_app_reads_here() {
    // Every Swift fixture project opens (the editor's own fixtures, as the Swift app writes them).
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/video/projects");
    for e in std::fs::read_dir(projects).unwrap() {
        let path = e.unwrap().path();
        let p: RecordingProject = cornermark_core::project_json::from_json_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(p.source.duration > 0.0, "{}", path.display());
    }
}
