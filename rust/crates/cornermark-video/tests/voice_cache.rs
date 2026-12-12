//! The cleaned Microphone tracks kept beside the recording (V6, Swift `VoiceCleanupCache` and
//! `VoiceCleanupRenders`): one file per recorded file and settings, named as the Swift app names
//! it, so either app finds the copy the other made, and a reopened editor plays it at once.

use std::fs::File;
use std::path::Path;
use std::time::{Duration, SystemTime};

use cornermark_core::project::VoiceCleanup;
use cornermark_platform::audio::{AacWriter, AudioSettings};
use cornermark_record::voice;
use cornermark_video::sound::CleanedTracks;
use cornermark_video::voice_cache;

fn at(seconds: u64, nanos: u32) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::new(seconds, nanos)
}

#[test]
fn a_cleaned_copy_takes_the_name_the_swift_app_gives_it() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    std::fs::write(&mic, "hi\n").unwrap();
    let settings = VoiceCleanup { is_on: true, noise_removal_strength: 0.35, ..VoiceCleanup::default() };
    // Digests from the Swift app's `VoiceCleanupCache.file(for:settings:)` key on this Mac.
    File::options().write(true).open(&mic).unwrap().set_modified(at(1_797_069_600, 232_252_867)).unwrap();
    assert_eq!(voice_cache::file(&mic, &settings), dir.path().join("voice-cleanup-mic-017c8a486345e35e.m4a"));
    File::options().write(true).open(&mic).unwrap().set_modified(at(1_767_214_800, 0)).unwrap();
    assert_eq!(voice_cache::file(&mic, &settings), dir.path().join("voice-cleanup-mic-ba53309fd9535e63.m4a"));
}

#[test]
fn values_of_steps_that_are_off_do_not_make_another_cleaned_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    std::fs::write(&mic, "x").unwrap();
    let file = |change: &dyn Fn(&mut VoiceCleanup)| {
        let mut s = VoiceCleanup { is_on: true, ..VoiceCleanup::default() };
        change(&mut s);
        voice_cache::file(&mic, &s)
    };
    assert_eq!(
        file(&|s| {
            s.low_cut_on = false;
            s.low_cut_frequency = 100.0
        }),
        file(&|s| {
            s.low_cut_on = false;
            s.low_cut_frequency = 150.0
        })
    );
    assert_eq!(
        file(&|s| {
            s.noise_removal_on = false;
            s.noise_removal_strength = 0.3
        }),
        file(&|s| s.noise_removal_on = false)
    );
    assert_eq!(file(&|s| s.noise_removal_strength = 0.0), file(&|s| s.noise_removal_on = false), "Noise removal at 0 changes nothing");
    assert_eq!(file(&|s| s.is_on = false), file(&|_| {}), "the master switch does not change the sound");
    assert_ne!(file(&|s| s.low_cut_frequency = 100.0), file(&|s| s.low_cut_frequency = 150.0), "a step that is on still counts");
}

fn write_microphone(path: &Path, seconds: f64) {
    let settings = AudioSettings { rate: 48_000, channels: 1, bit_rate: 96_000, real_time: false, fragment_seconds: None };
    let samples: Vec<f32> = (0..(seconds * 48_000.0) as usize)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            (0.1 * (2.0 * std::f64::consts::PI * 300.0 * t).sin() + 0.05 * (2.0 * std::f64::consts::PI * 50.0 * t).sin()) as f32
        })
        .collect();
    let mut w = AacWriter::create(path, &settings).unwrap();
    w.append(&samples).unwrap();
    w.finish().unwrap();
}

fn copies(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("voice-cleanup-") || n.starts_with(".voice-cleanup-"))
        .collect();
    names.sort();
    names
}

#[test]
fn a_cleaned_copy_is_kept_beside_the_recording_and_found_by_the_next_editor() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    write_microphone(&mic, 1.0);
    let recorded = std::fs::read(&mic).unwrap();
    let settings = VoiceCleanup { is_on: true, noise_removal_on: false, leveling_on: false, ..VoiceCleanup::default() };

    let first = CleanedTracks::with_noise_removal(None);
    assert!(!first.is_ready(&mic, &settings), "nothing is made yet");
    let (cleaned, report) = first.cleaned(&mic, &settings, &|| false).expect("cleaned");
    assert!(!report.noise_removal_unavailable);
    let name = voice_cache::file(&mic, &settings);
    assert!(name.exists(), "the copy lies beside the recording under its settings' name");
    assert_eq!(copies(dir.path()), vec![name.file_name().unwrap().to_str().unwrap().to_owned()]);
    assert_eq!(std::fs::read(&mic).unwrap(), recorded, "the recorded file is never changed");
    assert!(cleaned.frames().abs_diff(48_000) < 2_048, "about as long as the recorded track: {}", cleaned.frames());

    // Another process, or this one after the memory forgot it, plays the copy without cleaning.
    let next = CleanedTracks::with_noise_removal(None);
    assert!(next.is_ready(&mic, &settings));
    let (again, _) = next.cleaned(&mic, &settings, &|| true).expect("read from the copy, not cleaned again");
    assert_eq!(again.frames(), cleaned.frames());

    // Cleaning for other settings leaves one copy: the newest.
    let other = VoiceCleanup { low_cut_frequency: 150.0, ..settings };
    next.cleaned(&mic, &other, &|| false).expect("cleaned");
    assert_eq!(copies(dir.path()), vec![voice_cache::file(&mic, &other).file_name().unwrap().to_str().unwrap().to_owned()]);
}

#[test]
fn where_noise_removal_cannot_run_the_copy_made_without_it_plays_for_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    write_microphone(&mic, 1.0);
    let settings = VoiceCleanup { is_on: true, leveling_on: false, ..VoiceCleanup::default() };
    let without = VoiceCleanup { noise_removal_on: false, ..settings };

    let tracks = CleanedTracks::with_noise_removal(None);
    let (_, report) = tracks.cleaned(&mic, &settings, &|| false).expect("cleaned");
    assert!(report.noise_removal_unavailable);
    assert!(voice_cache::file(&mic, &without).exists(), "sound that skipped Noise removal takes the name of the settings without it");
    assert!(!voice_cache::file(&mic, &settings).exists());

    let next = CleanedTracks::with_noise_removal(None);
    assert!(next.is_ready(&mic, &settings), "the copy made without Noise removal is what these settings play here");
    let (_, again) = next.cleaned(&mic, &settings, &|| true).expect("ready");
    assert!(again.noise_removal_unavailable, "and it still says Noise removal could not run");
    if voice::noise_removal_available() {
        let here = CleanedTracks::with_noise_removal(voice::system_noise_removal());
        assert!(!here.is_ready(&mic, &settings), "where the unit runs, the settings are cleaned again with it");
    }
}

#[test]
fn a_recording_just_made_is_cleaned_in_the_background_and_the_editor_joins_it() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    write_microphone(&mic, 2.0);
    let settings = VoiceCleanup { is_on: true, noise_removal_on: false, ..VoiceCleanup::default() };
    let tracks = CleanedTracks::with_noise_removal(None);
    tracks.prepare(&mic, &settings);
    // The editor asks while it runs: it waits for that render rather than making its own.
    let (cleaned, _) = tracks.cleaned(&mic, &settings, &|| false).expect("cleaned");
    assert!(cleaned.frames() > 0);
    assert_eq!(copies(dir.path()).len(), 1, "one render, one copy, no half-written one left");
    assert!(tracks.is_ready(&mic, &settings));
}

#[test]
fn a_recording_that_changed_is_cleaned_again() {
    let dir = tempfile::tempdir().unwrap();
    let mic = dir.path().join("mic.m4a");
    write_microphone(&mic, 1.0);
    let settings = VoiceCleanup { is_on: true, noise_removal_on: false, leveling_on: false, ..VoiceCleanup::default() };
    let tracks = CleanedTracks::with_noise_removal(None);
    let (first, _) = tracks.cleaned(&mic, &settings, &|| false).expect("cleaned");
    write_microphone(&mic, 2.0);
    File::options().write(true).open(&mic).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
    assert!(!tracks.is_ready(&mic, &settings), "the copy of the old recording is not the new one's");
    let (second, _) = tracks.cleaned(&mic, &settings, &|| false).expect("cleaned");
    assert!(second.frames() > first.frames() + 40_000, "made from the new recording");
}
