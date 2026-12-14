//! Swift `AudioLevelTests` (the level and silence parts; the project names belong to the project model).

use cornermark_core::audio_level::{AudioLevel, MicrophoneSilence};

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn measure_takes_every_channel() {
    let level = AudioLevel::measure(&[vec![0.5, -0.5], vec![0.0, 0.0]]);
    assert_eq!(level.peak, 0.5);
    assert!(close(level.rms, (0.5f32 * 0.5 / 2.0).sqrt(), 1e-6));
    assert_eq!(AudioLevel::measure(&[] as &[Vec<f32>]), AudioLevel::SILENCE);
}

#[test]
fn meter_uses_decibels() {
    assert_eq!(AudioLevel { rms: 1.0, peak: 1.0 }.meter_fraction(), 1.0);
    assert!(close(AudioLevel { rms: 0.001, peak: 0.001 }.meter_fraction(), 0.0, 1e-6), "-60 dBFS is the floor");
    assert!(close(AudioLevel { rms: 0.0316, peak: 0.0316 }.meter_fraction(), 0.5, 0.01), "-30 dBFS is half way");
    assert_eq!(AudioLevel::SILENCE.meter_fraction(), 0.0);
    assert_eq!(AudioLevel::decibels(0.0), -96.0);
    assert!(close(AudioLevel::decibels(0.1), -20.0, 1e-4));
}

#[test]
fn silence_needs_three_quiet_seconds() {
    let mut s = MicrophoneSilence::new(10.0);
    assert!(!s.is_silent(12.9));
    assert!(s.is_silent(13.0), "nothing heard since the start");
    s.hear(AudioLevel { rms: 0.001, peak: 0.002 }, 13.1);
    assert!(!s.is_silent(13.2), "room noise at -54 dBFS is sound");
    s.hear(AudioLevel { rms: 0.00001, peak: 0.00005 }, 16.0);
    assert!(!s.is_silent(16.0));
    assert!(s.is_silent(16.1), "under -80 dBFS for 3 s counts as silent");
    s.restart(20.0);
    assert!(!s.is_silent(22.9), "a resume starts the wait over");
}
