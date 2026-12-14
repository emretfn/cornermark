//! Clicks and keystrokes while recording (R5; Swift `HarnessShell/ChecksRecordingInput.swift`,
//! `ChecksRecordingSources.swift`): what each style watches and draws, a headless recording whose
//! scripted clicks and keys show as marks in the MP4, a recording without Input Monitoring, and the
//! recording panel's Clicks and Keystrokes toggles. No real tap or hook is created and nothing asks
//! for Input Monitoring.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::record_panel::{RecordingSource, SourceNote};
use cornermark::hot_keys;
use cornermark::hud::Hud;
use cornermark::recording::input::{InputAccess, InputServices, capture, design_ink, marks};
use cornermark::recording::sources::{PermissionAnswer, SourceAccess, SourceToggles};
use cornermark::recording::{self, Phase, Recordings, Services};
use cornermark::settings::{KeystrokeKeys, RecordingPreferences, SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::RecordingStyle;
use cornermark_core::input::{InputCapture, KeyEvent, KeystrokeKeys as Keys};
use cornermark_record::SystemEncoders;
use cornermark_record::audio::clock_now;
use cornermark_record::input::{InputPacing, InputScript, InputSource, ScriptClick, ScriptedInputSource};

#[test]
fn a_video_watches_what_it_shows_and_a_project_keeps_its_clicks() {
    let d = RecordingPreferences::default();
    assert!(!d.clicks.is_visible && !d.keystrokes.is_visible && d.keystrokes.keys == KeystrokeKeys::Shortcuts);
    assert_eq!(capture(&d, RecordingStyle::Editing), InputCapture { clicks: true, keys: None }, "a project keeps clicks for later");
    assert!(capture(&d, RecordingStyle::Video).is_empty() && capture(&d, RecordingStyle::Gif).is_empty(), "a video or GIF watches nothing");
    assert!(marks(&d, RecordingStyle::Editing).is_none() && marks(&d, RecordingStyle::Video).is_some(), "a project draws no marks");
    let mut on = d.clone();
    on.clicks.is_visible = true;
    on.keystrokes.is_visible = true;
    on.keystrokes.keys = KeystrokeKeys::All;
    let all = InputCapture { clicks: true, keys: Some(Keys::All) };
    assert_eq!((capture(&on, RecordingStyle::Video), capture(&on, RecordingStyle::Gif)), (all, all), "shown marks are watched");
}

#[test]
fn the_ink_is_the_design_accent_and_swatches() {
    let ink = design_ink();
    let lemon = ink.clicks[0];
    assert!(lemon.r > 0.8 && lemon.g > 0.8 && lemon.b < 0.5, "the lemon accent: {lemon:?}");
    assert_eq!(ink.clicks[1].r, 1.0, "white is the selection stroke");
    assert!((ink.clicks[3].r - 0xE5 as f64 / 255.0).abs() < 1e-9, "red is the editor's swatch, not danger");
    assert!(ink.badge_fill[0].a < 1.0 && ink.badge_fill[1].r > 0.9, "a dark HUD badge, a light raised one");
}

#[test]
fn the_ink_the_video_export_draws_with_is_the_apps_design_ink() {
    assert_eq!(cornermark_render::input::InputInk::DESIGN, design_ink(), "a token changed: update InputInk::DESIGN");
}

struct Run {
    dir: PathBuf,
    recordings: Recordings,
    huds: Arc<Mutex<Vec<Hud>>>,
    made: Arc<AtomicU32>,
    result: Result<(), String>,
}

/// A click and a shortcut 20 ms after the input starts, so the first frames show them.
fn quick_script() -> InputScript {
    InputScript {
        clicks: vec![ScriptClick { t: 0.02, x: 0.25, y: 0.25 }],
        keys: vec![KeyEvent { t: 0.02, label: "\u{2318}K".into(), is_command: true }],
        period: 0.0,
    }
}

fn run(name: &str, permitted: bool) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-input-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = 0;
        v.recording.fps = 30;
        v.recording.show_quick_access = false;
        v.recording.clicks.is_visible = true;
        v.recording.keystrokes.is_visible = true;
    });
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let huds = Arc::new(Mutex::new(Vec::new()));
    let heard = huds.clone();
    let folder = dir.join("Desktop");
    let made = Arc::new(AtomicU32::new(0));
    let count = made.clone();
    let input = InputServices {
        has_permission: Arc::new(move || permitted),
        source: Arc::new(move |capture| {
            count.fetch_add(1, Ordering::SeqCst);
            let pacing = InputPacing::Fixed { origin: clock_now(), seconds: 1.0 };
            Some(Box::new(ScriptedInputSource::new(quick_script(), capture, pacing)) as Box<dyn InputSource>)
        }),
        ..InputServices::scripted()
    };
    let services = Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(|| true),
        ask_permission: Arc::new(|| {}),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(150),
        notice: Arc::new(move |h| heard.lock().unwrap().push(h)),
        audio: recording::audio::AudioServices::scripted(),
        input,
    };
    let recordings = recording::install(&mut app, store, services, None);
    let link = format!("{}://record?display=1&x=0&y=0&width=320&height=180&style=video", cornermark::identity::current().url_scheme);
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{link}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "key": "recording.time", "wait_s": 10, "type": "move"}},
            {{"t": 1.0, "key": "recording.stop", "type": "click"}},
            {{"t": 1.2, "type": "move", "x": 10, "y": 10}}]"#
    );
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    // Real time, so the take lasts the half second the script waits.
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400", "--realtime"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, recordings, huds, made, result }
}

fn saved(run: &Run) -> Option<PathBuf> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if run.recordings.status().phase == Phase::Idle
            && let Some(path) = run.recordings.last_saved()
        {
            return Some(path);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// Whether the decoded frame shows lemon on the row `y` between `x0` and `x1` (1 pixel per point).
fn lemon(frame: &cornermark_platform::media::BgraFrame, y: u32, x0: u32, x1: u32) -> bool {
    (x0..=x1).any(|x| {
        let [b, g, r, _] = frame.pixel(x, y);
        r > 180 && g > 180 && b < 120
    })
}

#[test]
fn a_video_with_clicks_and_keystrokes_on_draws_their_marks() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let run = run("marks", true);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    assert_eq!(run.made.load(Ordering::SeqCst), 1, "one input source for the take");
    let mut frames = Vec::new();
    cornermark_platform::media::read_video(&path, &mut |_, f| frames.push(f.clone())).unwrap();
    // The click at (80, 45): its ring grows from 12 to 20 points in the first frames.
    let early = &frames[..frames.len().min(8)];
    let row: Vec<[u8; 4]> = early.iter().map(|f| f.pixel(98, 45)).collect();
    assert!(
        early.iter().any(|f| lemon(f, 45, 88, 102)),
        "a lemon ring around the scripted click: {} frames of {}x{}, {row:?}",
        frames.len(),
        frames[0].width,
        frames[0].height
    );
    let badge = cornermark_render::input::badge_frame(
        "\u{2318}K",
        cornermark_core::geometry::Size::new(320.0, 180.0),
        &recording::input::keystrokes(&{
            let mut p = RecordingPreferences::default();
            p.keystrokes.is_visible = true;
            p
        }),
    );
    // The badge shows for 1.6 s after the key (then fades): a slow machine (CI) may stop the take
    // after that, so it is looked for in every frame, not only the last.
    let at_badge: Vec<[u8; 4]> = frames.iter().map(|f| f.pixel(badge.mid_x() as u32, (badge.min_y() + 3.0) as u32)).collect();
    assert!(at_badge.iter().any(|p| p[..3].iter().all(|v| *v < 70)), "the shortcut's dark badge at the bottom centre: {at_badge:?}");
    assert_eq!(cornermark_platform::input::watches_started(), 0, "no real tap or hook");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn without_input_monitoring_a_video_records_with_a_notice_and_no_input_source() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let run = run("denied", false);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("the video is still recorded");
    assert!(path.exists());
    assert_eq!(run.made.load(Ordering::SeqCst), 0, "no input source is created");
    let huds: Vec<String> = run.huds.lock().unwrap().iter().map(|h| h.message.clone()).collect();
    assert!(huds.iter().any(|m| m == "Turn on Input Monitoring to show clicks and keys"), "{huds:?}");
    assert_eq!(cornermark_platform::input::requests(), 0, "and nothing asks");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_panel_toggles_close_the_overlay_before_input_monitoring_is_asked() {
    let store: SharedStore = shared(SettingsStore::memory());
    let toggles = SourceToggles::new(store.clone());
    let (granted, asked, requests, closed) =
        (Arc::new(Mutex::new(false)), Arc::new(Mutex::new(false)), Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let services = {
        let (g, a, a2, r, g2) = (granted.clone(), asked.clone(), asked.clone(), requests.clone(), granted.clone());
        InputServices {
            has_permission: Arc::new(move || *g.lock().unwrap()),
            asked: Arc::new(move || *a.lock().unwrap()),
            mark_asked: Arc::new(move || *a2.lock().unwrap() = true),
            request_permission: Arc::new(move || {
                r.fetch_add(1, Ordering::SeqCst);
                *g2.lock().unwrap()
            }),
            ..InputServices::scripted()
        }
    };
    let c = closed.clone();
    let access = Arc::new(InputAccess {
        services,
        before_request: Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }),
    });
    assert_eq!(access.answer(), Some(PermissionAnswer::NotAsked));
    toggles.set_access(RecordingSource::Clicks, access.clone());
    toggles.set_access(RecordingSource::Keystrokes, access.clone());

    toggles.toggle(RecordingSource::Clicks);
    assert_eq!((closed.load(Ordering::SeqCst), requests.load(Ordering::SeqCst)), (1, 1), "the overlay closed, then the prompt");
    assert!(*asked.lock().unwrap(), "the question is remembered");
    assert!(!lock(&store).value().recording.clicks.is_visible, "refused: written off");
    let note =
        Some(SourceNote::Blocked("Turn on Cornermark in System Settings > Privacy & Security > Input Monitoring, then reopen it.".into()));
    assert_eq!(toggles.state().note, note);
    assert_eq!(access.answer(), Some(PermissionAnswer::Denied), "asked once and not allowed reads as denied");
    toggles.toggle(RecordingSource::Keystrokes);
    assert_eq!(requests.load(Ordering::SeqCst), 1, "a denied permission is never asked again");
    assert_eq!(toggles.state().note, note);

    *granted.lock().unwrap() = true;
    toggles.toggle(RecordingSource::Keystrokes);
    toggles.toggle(RecordingSource::Clicks);
    let r = lock(&store).value().recording.clone();
    assert!(r.clicks.is_visible && r.keystrokes.is_visible, "allowed: both on");
    assert_eq!(toggles.state().on, [RecordingSource::Clicks, RecordingSource::Keystrokes]);
    assert_eq!(closed.load(Ordering::SeqCst), 1, "an allowed toggle leaves the overlay open");
}
