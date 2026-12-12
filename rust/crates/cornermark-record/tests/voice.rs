//! Voice cleanup against Swift's renderer (F1 `fixtures/golden/voice`): Low cut, Noise gate and
//! Leveling, alone and as the whole chain, on three synthetic Microphone tracks.

use std::path::PathBuf;

use cornermark_core::project::VoiceCleanup;
use cornermark_record::voice::{self, CleanupStep, Loudness, VoiceCleanupReport};

fn golden() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/voice"))
}

/// The samples of a mono float WAV (format 3) as the fixture generator writes it.
fn read_wav(path: &std::path::Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3, "float samples");
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1, "mono");
    assert_eq!(&bytes[36..40], b"data");
    let n = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    bytes[44..44 + n].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn settings_of(v: &serde_json::Value) -> VoiceCleanup {
    let b = |k: &str| v[k].as_bool().expect(k);
    let f = |k: &str| v[k].as_f64().expect(k);
    VoiceCleanup {
        is_on: b("isOn"),
        low_cut_on: b("lowCutOn"),
        low_cut_frequency: f("lowCutFrequency"),
        noise_removal_on: b("noiseRemovalOn"),
        noise_removal_strength: f("noiseRemovalStrength"),
        noise_gate_on: b("noiseGateOn"),
        noise_gate_threshold: f("noiseGateThreshold"),
        leveling_on: b("levelingOn"),
    }
}

#[test]
fn every_chain_matches_swifts_renderer() {
    let renders: serde_json::Value =
        serde_json::from_slice(&std::fs::read(golden().join("renders.json")).expect("renders.json")).expect("json");
    let rows = renders.as_array().expect("rows");
    assert_eq!(rows.len(), 12);
    for row in rows {
        let name = format!("{} / {}", row["input"].as_str().unwrap(), row["chain"].as_str().unwrap());
        let input = read_wav(&golden().join(row["input"].as_str().unwrap()));
        let expected = read_wav(&golden().join(row["output"].as_str().unwrap()));
        let settings = settings_of(&row["settings"]);
        let cleaned = voice::render(std::slice::from_ref(&input), 48_000.0, &settings, None, &|| false).expect("rendered");
        assert_eq!(cleaned.report, VoiceCleanupReport::default(), "{name}");
        let out = &cleaned.channels[0];
        assert_eq!(out.len(), expected.len(), "{name}: the cleaned track keeps the recorded length");
        let (mut worst, mut sum) = (0.0f32, 0.0f64);
        for (a, b) in out.iter().zip(&expected) {
            let d = (a - b).abs();
            worst = worst.max(d);
            sum += f64::from(d);
        }
        let mean = sum / out.len() as f64;
        // Pure DSP in the same order as Swift: only the last bits of a libm call may differ.
        assert!(worst < 1e-4, "{name}: worst sample difference {worst}");
        assert!(mean < 1e-6, "{name}: mean sample difference {mean}");

        let loudness = Loudness::integrated(std::slice::from_ref(out), 48_000.0);
        let want = row["outputLoudness"].as_f64().unwrap();
        assert!((loudness - want).abs() < 0.002, "{name}: loudness {loudness} vs Swift {want}");
        let input_loudness = Loudness::integrated(&[input], 48_000.0);
        assert!((input_loudness - row["inputLoudness"].as_f64().unwrap()).abs() < 0.002, "{name}: input loudness {input_loudness}");
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((f64::from(peak) - row["peak"].as_f64().unwrap()).abs() < 0.001, "{name}: peak {peak}");
    }
}

#[test]
fn leveling_brings_every_track_to_the_target_loudness_under_the_ceiling() {
    let settings = VoiceCleanup { is_on: true, noise_removal_on: false, ..VoiceCleanup::default() };
    let rate = 48_000.0;
    // A voice at -40, -25 and -6 dBFS, stereo with the voice in one channel only.
    for amplitude in [0.01f32, 0.056, 0.5] {
        let left: Vec<f32> = (0..(rate as usize * 3))
            .map(|i| {
                let t = i as f64 / rate;
                let on = t % 0.5 < 0.3;
                if on { amplitude * (2.0 * std::f64::consts::PI * 220.0 * t).sin() as f32 } else { 0.0 }
            })
            .collect();
        let right = vec![0.0f32; left.len()];
        let cleaned = voice::render(&[left.clone(), right], rate, &settings, None, &|| false).expect("rendered");
        assert_eq!(cleaned.channels.len(), 2);
        assert_eq!(cleaned.channels[0].len(), left.len());
        assert!(cleaned.channels[1].iter().all(|v| *v == 0.0), "a silent channel stays silent");
        let loudness = Loudness::integrated(&cleaned.channels, rate);
        assert!((loudness - voice::Leveling::TARGET).abs() <= 0.3, "amplitude {amplitude}: {loudness} LUFS");
        let peak = cleaned.channels[0].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= voice::Leveling::ceiling() + 1e-6, "peak {peak}");
    }
}

#[test]
fn silence_stays_silent_and_the_master_switch_is_the_callers() {
    let off = VoiceCleanup::default();
    let silence = vec![0.0f32; 48_000];
    let cleaned =
        voice::render(std::slice::from_ref(&silence), 48_000.0, &VoiceCleanup { noise_removal_on: false, ..off }, None, &|| false)
            .expect("rendered");
    assert_eq!(cleaned.channels[0], silence);
    assert!(Loudness::integrated(&[silence], 48_000.0).is_infinite());
}

#[test]
fn noise_removal_without_a_unit_is_left_out_and_reported() {
    let input = read_wav(&golden().join("inputs/voice-with-room-noise.wav"));
    let with = VoiceCleanup { noise_removal_on: true, noise_removal_strength: 1.0, ..settings_with_chain() };
    let without = VoiceCleanup { noise_removal_on: false, ..with };
    let a = voice::render(std::slice::from_ref(&input), 48_000.0, &with, None, &|| false).expect("rendered");
    let b = voice::render(std::slice::from_ref(&input), 48_000.0, &without, None, &|| false).expect("rendered");
    assert!(a.report.noise_removal_unavailable);
    assert!(!b.report.noise_removal_unavailable);
    assert_eq!(a.channels, b.channels, "the other steps still clean");
    // At strength 0 Noise removal is off: nothing to report.
    let zero = voice::render(&[input], 48_000.0, &VoiceCleanup { noise_removal_strength: 0.0, ..with }, None, &|| false).expect("rendered");
    assert!(!zero.report.noise_removal_unavailable);
}

fn settings_with_chain() -> VoiceCleanup {
    VoiceCleanup {
        is_on: true,
        low_cut_on: true,
        low_cut_frequency: 120.0,
        noise_removal_on: false,
        noise_removal_strength: 1.0,
        noise_gate_on: true,
        noise_gate_threshold: -50.0,
        leveling_on: true,
    }
}

/// A Noise removal unit that answers late and halves the sound, failing after `fails_after` chunks.
struct FakeUnit {
    fails_after: Option<usize>,
    seen: usize,
    failed: bool,
    line: Vec<Vec<f32>>,
}

impl CleanupStep for FakeUnit {
    fn delay(&self) -> usize {
        100
    }
    fn process(&mut self, channels: &mut [Vec<f32>], frames: usize) {
        self.seen += 1;
        if self.fails_after.is_some_and(|n| self.seen > n) {
            self.failed = true;
            return;
        }
        for (c, data) in channels.iter_mut().enumerate() {
            for v in data.iter_mut().take(frames) {
                self.line[c].push(*v);
                *v = self.line[c].remove(0) * 0.5;
            }
        }
    }
    fn failed(&self) -> bool {
        self.failed
    }
}

#[test]
fn a_noise_removal_unit_runs_between_low_cut_and_the_gate_and_its_delay_is_taken_out() {
    let input: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    let settings =
        VoiceCleanup { noise_removal_on: true, low_cut_on: false, noise_gate_on: false, leveling_on: false, ..settings_with_chain() };
    let unit = |_: f64, channels: usize, _: f64| -> Option<Box<dyn CleanupStep>> {
        Some(Box::new(FakeUnit { fails_after: None, seen: 0, failed: false, line: vec![vec![0.0; 100]; channels] }))
    };
    let cleaned = voice::render(std::slice::from_ref(&input), 48_000.0, &settings, Some(&unit), &|| false).expect("rendered");
    assert!(!cleaned.report.noise_removal_unavailable);
    assert_eq!(cleaned.channels[0].len(), input.len());
    for (a, b) in cleaned.channels[0].iter().zip(&input) {
        assert!((a - b * 0.5).abs() < 1e-7, "lined up with the input");
    }
    // A unit that stops part way: the track is cleaned again from the start without it.
    let failing = |_: f64, channels: usize, _: f64| -> Option<Box<dyn CleanupStep>> {
        Some(Box::new(FakeUnit { fails_after: Some(1), seen: 0, failed: false, line: vec![vec![0.0; 100]; channels] }))
    };
    let long: Vec<f32> = input.iter().chain(&input).copied().collect();
    let cleaned = voice::render(std::slice::from_ref(&long), 48_000.0, &settings, Some(&failing), &|| false).expect("rendered");
    assert!(cleaned.report.noise_removal_unavailable);
    assert_eq!(cleaned.channels[0], long, "no stretch carries half a step");
}

#[test]
fn a_render_stops_when_asked() {
    let input = vec![0.1f32; 200_000];
    let settings = settings_with_chain();
    assert!(voice::render(&[input], 48_000.0, &settings, None, &|| true).is_none());
}
