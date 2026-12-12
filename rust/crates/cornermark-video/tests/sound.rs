//! The project's sound with Voice cleanup (V5, V6): the mix export writes and the preview plays,
//! the cleaned Microphone track made once and kept beside the recording, the recorded file never changed, and the player fed
//! through a fake sink (no audio device is opened).

mod support;

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use cornermark_core::project::{RecordingProject, VoiceCleanup};
use cornermark_platform::audio::{AacWriter, AudioSettings, read_audio};
use cornermark_record::voice::{self, Loudness};
use cornermark_video::sound::{self, CleanedTracks, OpenOutput, Preparer, RATE, SoundPlayer};

/// A quiet voice-like Microphone track: 0.3 s bursts of 180 Hz every 0.5 s, with 60 Hz hum.
fn write_microphone(path: &Path, seconds: f64) -> Vec<f32> {
    let settings = AudioSettings { rate: 48_000, channels: 1, bit_rate: 96_000, real_time: false, fragment_seconds: None };
    let samples: Vec<f32> = (0..(seconds * 48_000.0) as usize)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            let voice = if t % 0.5 < 0.3 { 0.05 * (2.0 * std::f64::consts::PI * 180.0 * t).sin() } else { 0.0 };
            (voice + 0.02 * (2.0 * std::f64::consts::PI * 60.0 * t).sin()) as f32
        })
        .collect();
    let mut mic = AacWriter::create(path, &settings).unwrap();
    mic.append(&samples).unwrap();
    mic.finish().unwrap();
    samples
}

fn project_with_microphone(folder: &Path) -> Option<RecordingProject> {
    let mut project = support::project(folder, 160, 90, 30, 60, &[])?;
    write_microphone(&folder.join("mic.m4a"), 2.0);
    project.source.microphone = Some("mic.m4a".into());
    Some(project)
}

fn left(stereo: &[f32]) -> Vec<f32> {
    stereo.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

#[test]
fn voice_cleanup_cleans_the_microphone_in_the_mix_and_leaves_the_recorded_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut project) = project_with_microphone(&folder) else { return };
    let video = folder.join(&project.source.video);
    let mic = folder.join("mic.m4a");
    let recorded = std::fs::read(&mic).unwrap();
    let seconds = project.output_duration();

    let plain = sound::mix(&project, &folder, &video, seconds, &|| false).expect("mixed").stereo.expect("sound");
    project.edits.audio.voice_cleanup = VoiceCleanup { is_on: true, ..VoiceCleanup::default() };
    let mixed = sound::mix(&project, &folder, &video, seconds, &|| false).expect("mixed");
    // Noise removal runs where the system has it, and is left out and reported where not.
    assert_eq!(mixed.report.noise_removal_unavailable, !voice::noise_removal_available());

    // Noise removal keeps voices, not the pure tones of this track (V6 tests it on speech): the
    // rest of this checks the other steps.
    project.edits.audio.voice_cleanup.noise_removal_on = false;
    let mixed = sound::mix(&project, &folder, &video, seconds, &|| false).expect("mixed");
    let cleaned = mixed.stereo.expect("sound");
    assert!(!mixed.report.noise_removal_unavailable);

    // The mix's microphone is the cleaned copy kept beside the recording, at the Track level; the
    // copy holds the renderer's output for the recorded track (AAC, so within its error).
    let copy = cornermark_video::voice_cache::file(&mic, &project.edits.audio.voice_cleanup);
    let kept = read_audio(&copy).expect("the cleaned copy lies beside the recording").channels;
    let decoded = read_audio(&mic).unwrap();
    let want = voice::render(&decoded.channels, decoded.rate, &sound::sound_of(&project.edits.audio.voice_cleanup), None, &|| false)
        .unwrap()
        .channels;
    let got = left(&cleaned);
    let n = got.len().min(kept[0].len());
    let worst = (0..n).fold(0.0f32, |m, i| m.max((got[i] - kept[0][i]).abs()));
    assert!(worst < 1e-6, "the mix plays the copy: worst {worst}");
    let level = |s: &[f32]| Loudness::integrated(&[s.to_vec()], RATE);
    assert!((level(&got) - level(&want[0])).abs() < 0.2, "the copy sounds as the renderer made it");
    // Leveling brings the cleaned voice to the target loudness; the plain mix stays quiet.
    let loud = Loudness::integrated(std::slice::from_ref(&got), RATE);
    assert!((loud - voice::Leveling::TARGET).abs() < 1.0, "cleaned {loud} LUFS");
    assert!(Loudness::integrated(&[left(&plain)], RATE) < -25.0);

    // Track level comes after Voice cleanup.
    project.edits.audio.microphone.level = 0.5;
    let half = left(&sound::mix(&project, &folder, &video, seconds, &|| false).unwrap().stereo.unwrap());
    let worst = got.iter().zip(&half).fold(0.0f32, |m, (a, b)| m.max((a * 0.5 - b).abs()));
    assert!(worst < 1e-6, "half level {worst}");

    // The cleaned copy is made once and kept for these settings.
    assert!(CleanedTracks::shared().ready(&mic, &project.edits.audio.voice_cleanup).is_some());
    assert_eq!(std::fs::read(&mic).unwrap(), recorded, "the recorded Microphone track never changes");
}

#[test]
fn the_export_mixes_the_cleaned_microphone_and_says_what_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut project) = project_with_microphone(&folder) else { return };
    let mic = folder.join("mic.m4a");
    let recorded = std::fs::read(&mic).unwrap();
    // Noise removal keeps voices, not this track's pure tones; the report still names it.
    project.edits.audio.voice_cleanup = VoiceCleanup { is_on: true, noise_removal_strength: 0.0, ..VoiceCleanup::default() };
    let gpu = cornermark_video::Gpu::new().expect("a GPU");
    let output = dir.path().join("cleaned.mp4");
    let report = cornermark_video::export::export(
        &gpu,
        &project,
        &folder,
        cornermark_core::video_export::ExportSettings::default(),
        &output,
        &|_| {},
        &AtomicBool::new(false),
    )
    .expect("exported");
    assert!(report.has_audio);
    assert!(!report.voice_cleanup.noise_removal_unavailable, "Noise removal at 0 is off, so nothing is left out");
    let sound = read_audio(&output).expect("a sound track");
    // AAC at 160 kbit/s keeps the loudness within a fraction of a dB.
    let loud = Loudness::integrated(&sound.channels[..1], sound.rate);
    assert!((loud - voice::Leveling::TARGET).abs() < 1.0, "exported {loud} LUFS");
    assert_eq!(std::fs::read(&mic).unwrap(), recorded, "the recorded Microphone track never changes");
}

/// A fake sink: keeps the render callback so the test pulls from it as a device would.
fn fake_sink() -> (OpenOutput, Arc<Mutex<Option<sound::Render>>>) {
    let slot: Arc<Mutex<Option<sound::Render>>> = Arc::new(Mutex::new(None));
    let kept = slot.clone();
    let open: OpenOutput = Arc::new(move |render| {
        *kept.lock().unwrap() = Some(render);
        Some(Box::new(()) as Box<dyn Send>)
    });
    (open, slot)
}

fn pull(slot: &Arc<Mutex<Option<sound::Render>>>, frames: usize) -> Vec<f32> {
    let mut out = vec![1.0f32; frames * 2];
    (slot.lock().unwrap().as_mut().expect("an open output"))(&mut out);
    out
}

#[test]
fn the_player_plays_from_the_playhead_and_is_silent_when_paused() {
    let (open, slot) = fake_sink();
    let player = SoundPlayer::new(&open);
    let stereo: Vec<f32> = (0..96_000).flat_map(|i| [i as f32, -(i as f32)]).collect();
    player.set_sound(Some(stereo));
    assert!(pull(&slot, 4).iter().all(|v| *v == 0.0), "paused: silence");

    player.play(1.0);
    let out = pull(&slot, 3);
    assert_eq!(out, vec![48_000.0, -48_000.0, 48_001.0, -48_001.0, 48_002.0, -48_002.0]);
    assert_eq!(pull(&slot, 1), vec![48_003.0, -48_003.0], "it goes on where it was");
    // A new mix takes over at the same place.
    player.set_sound(Some((0..96_000).flat_map(|i| [i as f32 + 0.5, 0.0]).collect()));
    assert_eq!(pull(&slot, 1), vec![48_004.5, 0.0]);
    // Past the end: silence.
    player.play(95_999.0 / RATE);
    let tail = pull(&slot, 4);
    assert_eq!(tail[0], 95_999.5);
    assert!(tail[2..].iter().all(|v| *v == 0.0));

    // The preview's volume scales what plays; muted is level 0.
    player.play(1.0);
    player.set_volume(0.5);
    assert_eq!(pull(&slot, 1), vec![24_000.25, 0.0]);
    player.set_volume(0.0);
    assert!(pull(&slot, 2).iter().all(|v| *v == 0.0));
    player.set_volume(1.0);

    player.pause(0.5);
    assert!(!player.is_playing());
    assert!(pull(&slot, 4).iter().all(|v| *v == 0.0));
}

#[test]
fn the_preparer_mixes_in_the_background_and_only_when_the_sound_changed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut project) = project_with_microphone(&folder) else { return };
    let video = folder.join(&project.source.video);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let mut preparer = Preparer::new(folder.clone(), video, Arc::new(move |id, mixed| tx.lock().unwrap().send((id, mixed)).unwrap()));
    let first = preparer.update(&project).expect("a first mix");
    let (id, mixed) = rx.recv_timeout(Duration::from_secs(30)).expect("mixed");
    assert_eq!(id, first);
    assert!(mixed.stereo.is_some());
    // A look edit does not touch the sound.
    project.edits.background.padding = 40.0;
    assert_eq!(preparer.update(&project), None);
    // Voice cleanup does, and its cleaned copy is not there yet.
    project.edits.audio.voice_cleanup.is_on = true;
    project.edits.audio.voice_cleanup.low_cut_frequency = 133.0;
    assert!(preparer.needs_cleaning(&project));
    let second = preparer.update(&project).expect("a new mix");
    let (id, _) = rx.recv_timeout(Duration::from_secs(30)).expect("mixed");
    assert_eq!(id, second);
    assert!(!preparer.needs_cleaning(&project), "made once, ready from now on");
    // A step's setting that is off does not change the sound.
    project.edits.audio.voice_cleanup.noise_gate_on = false;
    let third = preparer.update(&project).expect("the gate changed");
    let _ = rx.recv_timeout(Duration::from_secs(30)).expect("mixed");
    project.edits.audio.voice_cleanup.noise_gate_threshold = -30.0;
    assert_eq!(preparer.update(&project), None, "the threshold of a gate that is off changes nothing");
    assert!(third > second);
}
