//! Recording with the microphone and system audio, end to end through Rune's headless seam (R3):
//! a record link films the synthetic display while scripted sound plays the microphone and the
//! system audio; the control bar shows the microphone's level; the finished MP4 carries one mixed
//! sound track and nothing is left beside it. No real device is opened and no permission is asked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::hot_keys;
use cornermark::hud::Hud;
use cornermark::recording::audio::{AudioServices, track_file};
use cornermark::recording::{self, Phase, Recordings, Services};
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark_core::audio_level::AudioLevel;
use cornermark_platform::DeviceAccess;
use cornermark_platform::audio::read_audio;
use cornermark_record::{SystemEncoders, TrackKind};

struct Run {
    dir: PathBuf,
    recordings: Recordings,
    huds: Arc<Mutex<Vec<Hud>>>,
    asked_microphone: Arc<AtomicU32>,
    result: Result<(), String>,
    phases: Arc<Mutex<Vec<Phase>>>,
}

fn run(name: &str, access: DeviceAccess, events: &str) -> Run {
    run_cleaning(name, access, events, None, true)
}

fn run_cleaning(
    name: &str,
    access: DeviceAccess,
    events: &str,
    clean: Option<Arc<cornermark_record::mix::CleanVoice>>,
    voice_cleanup: bool,
) -> Run {
    let dir = std::env::temp_dir().join(format!("cornermark-recording-audio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store: SharedStore = shared(SettingsStore::memory());
    lock(&store).update(|v| {
        v.recording.countdown = 0;
        v.recording.fps = 30;
        v.recording.audio.microphone = true;
        v.recording.audio.system_audio = true;
        v.recording.audio.voice_cleanup = voice_cleanup;
    });
    let (mut app, _) = hot_keys::install(cornermark::app(), store.clone());
    let huds = Arc::new(Mutex::new(Vec::new()));
    let heard = huds.clone();
    let folder = dir.join("Desktop");
    let asked_microphone = Arc::new(AtomicU32::new(0));
    let asked = asked_microphone.clone();
    let audio = AudioServices {
        microphone_access: Arc::new(move || access),
        request_microphone: Arc::new(move |done| {
            asked.fetch_add(1, Ordering::SeqCst);
            done(false)
        }),
        ..AudioServices::scripted()
    };
    let audio = AudioServices { clean_voice: clean.unwrap_or(audio.clean_voice.clone()), ..audio };
    let services = Services {
        frame_source: Arc::new(recording::isolated_source),
        encoders: Arc::new(SystemEncoders),
        screen_permission: Arc::new(|| true),
        ask_permission: Arc::new(|| {}),
        now: Arc::new(|| [2026, 12, 12, 9, 30, 0]),
        default_folder: Arc::new(move || folder.clone()),
        countdown_tick: Duration::from_millis(150),
        notice: Arc::new(move |h| heard.lock().unwrap().push(h)),
        audio,
        input: recording::input::InputServices::scripted(),
    };
    let recordings = recording::install(&mut app, store, services, None);
    let phases = Arc::new(Mutex::new(Vec::new()));
    let seen = phases.clone();
    recordings.listen(Arc::new(move |status: recording::Status| {
        let mut all = seen.lock().unwrap();
        if all.last() != Some(&status.phase) {
            all.push(status.phase);
        }
    }));
    let script = dir.join("script.json");
    std::fs::write(&script, events).unwrap();
    let tree = dir.join("tree.json");
    // On the wall clock: the recorder films and the sound plays in real seconds, so the stop
    // click must come a real while after the start, however fast the frames are drawn.
    let args = ["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--size", "600x400", "--realtime"];
    let result = app.args(args.map(String::from)).try_run().map(|_| ());
    Run { dir, recordings, huds, asked_microphone, result, phases }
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

fn link() -> String {
    format!("{}://record?display=1&x=0&y=0&width=320&height=180&style=video", cornermark::identity::current().url_scheme)
}

/// Every file in `dir`, hidden ones included.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_recording_with_microphone_and_system_audio_saves_one_video_with_their_mix() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "type": "move", "key": "recording.time", "wait_s": 10}},
            {{"t": 0.4, "window": "recording-controls", "type": "move", "key": "recording.microphoneMeter", "wait_s": 10}},
            {{"t": 0.6, "key": "recording.stop", "type": "click"}},
            {{"t": 0.8, "type": "move", "x": 10, "y": 10}}]"#,
        link()
    );
    let run = run("mix", DeviceAccess::Allowed, &events);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    let film = "Cornermark Recording 2026-12-12 at 09.30.00.mp4";
    assert_eq!(files(&run.dir.join("Desktop")), vec![film.to_string()], "the tracks were mixed in and removed");
    assert!(!track_file(TrackKind::Microphone, &path).exists() && !track_file(TrackKind::System, &path).exists());
    let sound = read_audio(&path).expect("the video has sound");
    assert!(sound.is_aac && sound.channels.len() == 2 && sound.rate == 48_000.0, "one AAC stereo track");
    let mut last = 0;
    let info = cornermark_platform::media::read_video(&path, &mut |t, _| last = t).unwrap();
    let video = info.duration_ns as f64 / 1e9;
    let tolerance = if cfg!(windows) { 0.05 } else { 0.002 };
    assert!((sound.duration() - video).abs() < tolerance, "as long as the video: {} vs {video}", sound.duration());
    let level = AudioLevel::measure(&sound.channels);
    assert!(level.rms > 0.01, "the voice and the chime are in it: {level:?}");
    let huds = run.huds.lock().unwrap().clone();
    assert_eq!(huds.last().map(|h| h.message.clone()), Some(format!("Saved {film}")), "{huds:?}");
    assert_eq!(run.asked_microphone.load(Ordering::SeqCst), 0, "recording never asks for the microphone");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_microphone_without_access_is_left_out_with_a_notice_and_never_asked_for() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let events = format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "type": "move", "key": "recording.time", "wait_s": 10}},
            {{"t": 2.0, "key": "recording.stop", "type": "click"}},
            {{"t": 2.2, "type": "move", "x": 10, "y": 10}}]"#,
        link()
    );
    // The stop comes well after the start: a slow machine (CI's software renderer) opens the
    // control bar late, and the system's sound needs a moment of recording to reach the file.
    let run = run("denied", DeviceAccess::NotAsked, &events);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("the video is still recorded");
    let huds: Vec<String> = run.huds.lock().unwrap().iter().map(|h| h.message.clone()).collect();
    let notice = if cfg!(windows) {
        "Turn on microphone access in Settings to record your voice"
    } else {
        "Turn on microphone access in System Settings to record your voice"
    };
    assert!(huds.iter().any(|m| m == notice), "{huds:?}");
    assert_eq!(run.asked_microphone.load(Ordering::SeqCst), 0, "no prompt from a recording");
    // System audio needs no microphone access: the video still has the system's sound.
    let sound = read_audio(&path).expect("the system audio is in the video");
    assert!(AudioLevel::measure(&sound.channels).peak > 0.05);
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn the_recording_panel_toggles_reach_the_microphone_and_system_audio() {
    use cornermark::capture::record_panel::RecordingSource;
    use cornermark::recording::audio::{MicrophoneAccess, SystemAudioAccess};
    use cornermark::recording::sources::SourceToggles;
    let store: SharedStore = shared(SettingsStore::memory());
    let access = Arc::new(Mutex::new(DeviceAccess::NotAsked));
    let asked = Arc::new(AtomicU32::new(0));
    let (read, count, grant) = (access.clone(), asked.clone(), access.clone());
    let services = AudioServices {
        microphone_access: Arc::new(move || *read.lock().unwrap()),
        request_microphone: Arc::new(move |done| {
            count.fetch_add(1, Ordering::SeqCst);
            *grant.lock().unwrap() = DeviceAccess::Allowed;
            done(true)
        }),
        ..AudioServices::scripted()
    };
    let toggles = SourceToggles::new(store.clone());
    toggles.set_access(RecordingSource::Microphone, Arc::new(MicrophoneAccess(services)));
    toggles.set_access(RecordingSource::SystemAudio, Arc::new(SystemAudioAccess));

    toggles.toggle(RecordingSource::SystemAudio);
    assert!(lock(&store).value().recording.audio.system_audio, "system audio needs no permission");
    assert_eq!(asked.load(Ordering::SeqCst), 0);

    toggles.toggle(RecordingSource::Microphone);
    assert_eq!(asked.load(Ordering::SeqCst), 1, "turning the microphone on asks once, as the person wants it");
    assert!(lock(&store).value().recording.audio.microphone);
    let state = toggles.state();
    assert!(state.on.contains(&RecordingSource::Microphone) && state.on.contains(&RecordingSource::SystemAudio));

    toggles.toggle(RecordingSource::Microphone);
    assert!(!lock(&store).value().recording.audio.microphone, "a second click turns it off");
    *access.lock().unwrap() = DeviceAccess::Denied;
    toggles.toggle(RecordingSource::Microphone);
    assert!(!lock(&store).value().recording.audio.microphone, "a refused microphone stays off");
    assert_eq!(asked.load(Ordering::SeqCst), 1, "and is not asked again");
}

fn stop_events() -> String {
    format!(
        r#"[{{"t": 0.1, "open_url": "{}"}},
            {{"t": 0.3, "window": "recording-controls"}},
            {{"t": 0.3, "type": "move", "key": "recording.time", "wait_s": 10}},
            {{"t": 0.6, "key": "recording.stop", "type": "click"}},
            {{"t": 0.8, "type": "move", "x": 10, "y": 10}}]"#,
        link()
    )
}

#[test]
fn a_finished_videos_microphone_is_cleaned_before_the_mix_while_the_menu_bar_says_so() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let cleaned = Arc::new(Mutex::new(Vec::new()));
    let heard = cleaned.clone();
    let clean: Arc<cornermark_record::mix::CleanVoice> = Arc::new(move |track: &cornermark_platform::audio::DecodedAudio| {
        heard.lock().unwrap().push((track.channels.len(), track.frames()));
        cornermark_record::mix::clean_recording_voice(track)
    });
    let run = run_cleaning("clean", DeviceAccess::Allowed, &stop_events(), Some(clean), true);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    let calls = cleaned.lock().unwrap().clone();
    assert_eq!(calls.len(), 1, "only the Microphone track is cleaned, once");
    assert_eq!(calls[0].0, 1, "the mono microphone, not the stereo system audio");
    let phases = run.phases.lock().unwrap().clone();
    let at = phases.iter().position(|p| *p == Phase::CleaningVoice).expect("the cleaning phase shows");
    assert!(phases[..at].contains(&Phase::Stopping) && phases[at..].contains(&Phase::Idle), "{phases:?}");
    let status =
        recording::Status { phase: Phase::CleaningVoice, seconds: 0.0, area: None, dims: false, hears_microphone: false, microphone: None };
    assert_eq!(status.spoken(), "Cleaning up voice…");
    assert!(read_audio(&path).is_ok_and(|s| AudioLevel::measure(&s.channels).rms > 0.01));
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn a_microphone_that_cannot_be_cleaned_goes_in_as_recorded_with_a_notice() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let clean: Arc<cornermark_record::mix::CleanVoice> = Arc::new(|_: &cornermark_platform::audio::DecodedAudio| Err("broken".into()));
    let run = run_cleaning("clean-fails", DeviceAccess::Allowed, &stop_events(), Some(clean), true);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("the video is still saved");
    let huds: Vec<String> = run.huds.lock().unwrap().iter().map(|h| h.message.clone()).collect();
    assert!(huds.iter().any(|m| m == "Could not clean up the voice. The video has the microphone as recorded."), "{huds:?}");
    assert!(read_audio(&path).is_ok_and(|s| AudioLevel::measure(&s.channels).rms > 0.01), "the sound is still in it");
    assert_eq!(files(&run.dir.join("Desktop")).len(), 1, "no track or cleaned copy left beside it");
    std::fs::remove_dir_all(&run.dir).unwrap();
}

#[test]
fn with_voice_cleanup_off_the_microphone_is_never_cleaned() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let calls = Arc::new(AtomicU32::new(0));
    let count = calls.clone();
    let clean: Arc<cornermark_record::mix::CleanVoice> = Arc::new(move |track: &cornermark_platform::audio::DecodedAudio| {
        count.fetch_add(1, Ordering::SeqCst);
        cornermark_record::mix::clean_recording_voice(track)
    });
    let run = run_cleaning("clean-off", DeviceAccess::Allowed, &stop_events(), Some(clean), false);
    run.result.as_ref().unwrap();
    let path = saved(&run).expect("a recording was saved");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!run.phases.lock().unwrap().contains(&Phase::CleaningVoice));
    assert!(read_audio(&path).is_ok());
    std::fs::remove_dir_all(&run.dir).unwrap();
}
