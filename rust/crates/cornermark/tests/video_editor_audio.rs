//! The video editor's Audio settings and preview sound, headless (Swift `AudioPanelTests`,
//! `PreviewMicrophone`): each track's Track level, Voice cleanup and its steps, the preview
//! playing the mix through a fake sink (no audio device is opened), and the recorded
//! Microphone track never changing.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::video_editor::window::{self, VideoEditorWindow};
use cornermark::video_editor::{Services, audio};
use cornermark_core::clip_timeline::Clip;
use cornermark_core::project::{AudioTrack, ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject};
use cornermark_platform::audio::{AacWriter, AudioSettings};
use cornermark_platform::media::{BgraFrame, MediaError, Mp4Writer, Pixels, VideoSettings};
use cornermark_video::sound::{OpenOutput, Render};
use rune::{ElementInfo, Env, Runtime};

/// A 2 s, 160 × 90 project with a quiet voice on its Microphone track (and a System audio track
/// when `system`). `None` where the system has no H.264 encoder.
fn project(folder: &Path, system: bool) -> Option<RecordingProject> {
    std::fs::create_dir_all(folder).unwrap();
    let settings = VideoSettings { width: 160, height: 90, fps: 30, bit_rate: 1_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(&folder.join(ProjectFile::VIDEO), &settings) {
        Ok(w) => w,
        Err(MediaError::Unsupported) => {
            eprintln!("SKIPPED: no system H.264 encoder here");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    for n in 0..60u32 {
        while !writer.is_ready() {
            std::thread::sleep(Duration::from_millis(1));
        }
        writer
            .append(&Pixels::Bgra(BgraFrame::packed(160, 90, vec![(n * 4) as u8; 160 * 90 * 4])), i64::from(n) * 1_000_000_000 / 30)
            .unwrap();
    }
    writer.finish(2_000_000_000).unwrap();
    let voice: Vec<f32> = (0..96_000)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            if t % 0.5 < 0.3 { (0.04 * (2.0 * std::f64::consts::PI * 180.0 * t).sin()) as f32 } else { 0.0 }
        })
        .collect();
    let mono = AudioSettings { rate: 48_000, channels: 1, bit_rate: 96_000, real_time: false, fragment_seconds: None };
    let mut mic = AacWriter::create(&folder.join(ProjectFile::MICROPHONE), &mono).unwrap();
    mic.append(&voice).unwrap();
    mic.finish().unwrap();
    if system {
        let stereo = AudioSettings { channels: 2, bit_rate: 160_000, ..mono };
        let mut s = AacWriter::create(&folder.join(ProjectFile::SYSTEM_AUDIO), &stereo).unwrap();
        s.append(&voice.iter().flat_map(|v| [v * 0.5, v * 0.5]).collect::<Vec<_>>()).unwrap();
        s.finish().unwrap();
    }
    let source = ProjectSource {
        pixel_width: 160,
        pixel_height: 90,
        point_width: 160.0,
        point_height: 90.0,
        fps: 30,
        duration: 2.0,
        microphone: Some(ProjectFile::MICROPHONE.into()),
        system_audio: system.then(|| ProjectFile::SYSTEM_AUDIO.into()),
        ..ProjectSource::default()
    };
    let edits = ProjectEdits { clips: vec![Clip { start: 0.0, end: 2.0 }], ..ProjectEdits::default() };
    let project = RecordingProject::new(source, ProjectEvents::default(), edits);
    ProjectFile::write(&project, folder).unwrap();
    Some(project)
}

type Sink = Arc<Mutex<Option<Render>>>;

struct World {
    rt: Runtime<VideoEditorWindow>,
    sink: Sink,
    folder: PathBuf,
    _dir: tempfile::TempDir,
}

fn world(system: bool, cleanup_on: bool) -> Option<World> {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Voice.cornermarkvideo");
    let mut project = project(&folder, system)?;
    project.edits.audio.voice_cleanup.is_on = cleanup_on;
    let sink: Sink = Arc::new(Mutex::new(None));
    let kept = sink.clone();
    let sound_output: OpenOutput = Arc::new(move |render| {
        *kept.lock().unwrap() = Some(render);
        Some(Box::new(()) as Box<dyn Send>)
    });
    let services = Services { sound_output, ..Services::inert() };
    let app = window::app(folder.clone(), project, services, None, false);
    // Tall enough that the whole Audio panel shows without scrolling.
    let mut rt = app.headless_runtime((1200.0, 1400.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let mut w = World { rt, sink, folder, _dir: dir };
    w.until("the first mix", |s| s.sound.as_ref().is_some_and(|p| p.has_sound()));
    // The Audio panel is a section of the settings rail (Swift `EditorSection.audio`).
    w.click("video.rail.audio");
    assert_eq!(w.find("video.panel.title").text.as_deref(), Some("Audio"));
    Some(w)
}

impl World {
    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    fn until(&mut self, what: &str, done: impl Fn(&VideoEditorWindow) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done(&self.rt.state) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.rt.frame(1.0 / 60.0);
        }
        self.frame();
    }

    fn get(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.get(key).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.find(key).rect;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    /// Pulls `frames` stereo frames from the fake sink, as the device would.
    fn pull(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        (self.sink.lock().unwrap().as_mut().expect("the preview opened its sound"))(&mut out);
        out
    }
}

fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

#[test]
fn the_audio_section_shows_the_recordings_tracks_and_voice_cleanup_in_order() {
    let Some(w) = world(true, false) else { return };
    let order = [
        "video.audio.microphone",
        "video.audio.microphone.level",
        "video.audio.voiceCleanup",
        "video.audio.voiceCleanup.lowCut",
        "video.audio.voiceCleanup.lowCut.frequency",
        "video.audio.voiceCleanup.noiseRemoval",
        "video.audio.voiceCleanup.noiseRemoval.strength",
        "video.audio.voiceCleanup.noiseGate",
        "video.audio.voiceCleanup.noiseGate.threshold",
        "video.audio.voiceCleanup.leveling",
        "video.audio.systemAudio",
        "video.audio.systemAudio.level",
    ];
    let ys: Vec<f32> = order.iter().map(|k| w.find(k).rect[1]).collect();
    assert!(ys.windows(2).all(|p| p[0] < p[1]), "top to bottom in Swift's order: {ys:?}");
    assert_eq!(w.find("video.audio.microphone").label.as_deref(), Some("Microphone"));
    assert_eq!(w.find("video.audio.microphone.level").label.as_deref(), Some("Microphone level"));
    assert_eq!(w.find("video.audio.voiceCleanup.lowCut.frequency").label.as_deref(), Some("Low cut frequency"));
    // Voice cleanup is off: its steps show what the project says, greyed out.
    assert!(w.find("video.audio.voiceCleanup.lowCut").disabled);
    assert!(w.find("video.audio.voiceCleanup.leveling").disabled);
    assert_eq!(audio::hertz(80.0), "80 Hz");
    assert_eq!(audio::decibels(-50.0), "\u{200E}-50 dB");
    assert_eq!(audio::percent(0.5), "50%");
}

#[test]
fn track_level_and_its_switch_change_the_mix_the_preview_plays() {
    let Some(mut w) = world(false, false) else { return };
    w.rt.state.seek(0.05);
    w.rt.state.toggle_playback();
    w.frame();
    let loud = rms(&w.pull(4_800));
    assert!(loud > 0.01, "the microphone plays: {loud}");
    // Off: the track leaves the mix.
    w.click("video.audio.microphone");
    assert!(!w.rt.state.project.edits.audio.microphone.is_on);
    assert!(w.find("video.audio.microphone.level").disabled, "a track that is off has its level greyed");
    w.until("the mix without the microphone", |s| s.sound.as_ref().is_some_and(|_| !s.voice_preparing));
    let deadline = Instant::now() + Duration::from_secs(10);
    while rms(&w.pull(4_800)) > 1e-6 {
        assert!(Instant::now() < deadline, "the microphone left the mix");
        w.frame();
    }
    // Undo brings it back.
    assert!(w.rt.state.undo());
    assert!(w.rt.state.project.edits.audio.microphone.is_on);
    w.rt.state.toggle_playback();
    w.frame();
    assert!(w.pull(64).iter().all(|v| *v == 0.0), "paused: silence");
}

#[test]
fn voice_cleanup_cleans_the_preview_sound_in_the_background_and_never_the_recorded_file() {
    let Some(mut w) = world(false, false) else { return };
    let mic = w.folder.join(ProjectFile::MICROPHONE);
    let recorded = std::fs::read(&mic).unwrap();
    w.rt.state.seek(0.05);
    w.rt.state.toggle_playback();
    w.frame();
    let before = rms(&w.pull(4_800));
    w.click("video.audio.voiceCleanup");
    assert!(w.rt.state.project.edits.audio.voice_cleanup.is_on);
    assert!(!w.find("video.audio.voiceCleanup.leveling").disabled, "the steps can be changed now");
    // Noise removal runs where the system has a voice isolation (macOS's sound isolation unit),
    // and is greyed out where not.
    if cornermark_record::voice::noise_removal_available() {
        assert!(!w.find("video.audio.voiceCleanup.noiseRemoval").disabled);
        assert!(w.get("video.audio.voiceCleanup.noiseRemoval.unavailable").is_none());
        // It keeps voices, not this track's pure tones: off, so Leveling has something to bring up.
        w.click("video.audio.voiceCleanup.noiseRemoval");
        assert!(!w.rt.state.project.edits.audio.voice_cleanup.noise_removal_on);
    } else {
        assert!(w.find("video.audio.voiceCleanup.noiseRemoval").disabled);
        if cfg!(target_os = "macos") {
            assert!(w.get("video.audio.voiceCleanup.noiseRemoval.unavailable").is_some());
        }
    }
    w.until("the cleaned sound", |s| !s.voice_preparing);
    assert!(!w.rt.state.plays_recorded_microphone);
    w.rt.state.seek(0.05);
    w.frame();
    let after = rms(&w.pull(4_800));
    assert!(after > before * 4.0, "Leveling brings the quiet voice up: {before} → {after}");
    assert_eq!(std::fs::read(&mic).unwrap(), recorded, "the recorded Microphone track never changes");

    // A step's switch and its setting are one undo step each; the slider's readout follows.
    w.click("video.audio.voiceCleanup.lowCut");
    assert!(!w.rt.state.project.edits.audio.voice_cleanup.low_cut_on);
    assert!(w.find("video.audio.voiceCleanup.lowCut.frequency").disabled);
    assert!(w.rt.state.undo());
    assert!(w.rt.state.project.edits.audio.voice_cleanup.low_cut_on);
}

#[test]
fn a_recording_without_sound_says_how_to_record_it() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Silent.cornermarkvideo");
    let Some(mut project) = project(&folder, false) else { return };
    project.source.microphone = None;
    let app = window::app(folder, project, Services::inert(), None, false);
    let mut rt = app.headless_runtime((1200.0, 1400.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("video.rail.audio")).expect("an Audio rail button").rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let note = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("video.audio.note")).expect("a note");
    assert!(note.text.as_deref().unwrap_or_default().starts_with("This recording has no sound."), "{:?}", note.text);
    assert!(audio::tracks(&rt.state).is_empty());
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("video.audio.voiceCleanup")));
    assert_eq!(audio::track_title(AudioTrack::SystemAudio), "System audio");
}

#[test]
fn the_preview_sound_follows_the_volume_and_mute() {
    let Some(mut w) = world(false, false) else { return };
    w.rt.state.seek(0.05);
    w.rt.state.toggle_playback();
    w.frame();
    let full = rms(&w.pull(4_800));
    assert!(full > 0.01, "the microphone plays: {full}");
    // Half the volume: half the amplitude, at the same stretch of sound.
    w.rt.state.seek(0.05);
    w.rt.state.set_volume(0.5);
    w.frame();
    let half = rms(&w.pull(4_800));
    assert!((half - full * 0.5).abs() < full * 0.02, "{full} → {half}");
    // Muted: silence, and unmuting gives the volume back.
    w.click("video.mute");
    assert!(w.rt.state.playback.muted);
    assert!(w.pull(4_800).iter().all(|v| *v == 0.0), "muted");
    w.click("video.unmute");
    assert!(!w.rt.state.playback.muted);
    w.rt.state.seek(0.05);
    w.frame();
    let back = rms(&w.pull(4_800));
    assert!((back - half).abs() < full * 0.02, "unmuted at the volume it had: {back}");
}
