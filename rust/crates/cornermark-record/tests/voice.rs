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

/// A voice isolation that answers `latency` frames late with `keep` times the sound fed in (0: it
/// takes everything out), refusing a render once it has made `fails_after` of them.
struct FakeIsolation {
    latency: usize,
    keep: f32,
    queue: Vec<std::collections::VecDeque<f32>>,
    renders: usize,
    fails_after: Option<usize>,
    largest: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl voice::VoiceIsolation for FakeIsolation {
    fn latency(&self) -> usize {
        self.latency
    }
    fn feed(&mut self, channels: &[&[f32]]) {
        for (q, c) in self.queue.iter_mut().zip(channels) {
            q.extend(c.iter());
        }
    }
    fn render(&mut self, frames: usize, out: &mut [Vec<f32>]) -> bool {
        self.renders += 1;
        self.largest.fetch_max(frames, std::sync::atomic::Ordering::Relaxed);
        if self.fails_after.is_some_and(|n| self.renders > n) {
            return false;
        }
        for (q, o) in self.queue.iter_mut().zip(out.iter_mut()) {
            for v in o.iter_mut().take(frames) {
                *v = q.pop_front().unwrap_or(0.0) * self.keep;
            }
        }
        true
    }
}

fn fake_isolation(
    latency: usize,
    keep: f32,
    fails_after: Option<usize>,
    largest: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> impl Fn(f64, usize, f64) -> Option<Box<dyn CleanupStep>> + Send + Sync {
    move |strength, channels, _rate| {
        let isolation = FakeIsolation {
            latency,
            keep,
            queue: vec![std::iter::repeat_n(0.0, latency).collect(); channels],
            renders: 0,
            fails_after,
            largest: largest.clone(),
        };
        Some(Box::new(voice::NoiseRemoval::new(Box::new(isolation), strength, channels)) as Box<dyn CleanupStep>)
    }
}

#[test]
fn noise_removal_mixes_its_strength_of_the_isolated_sound_with_the_sound_as_it_came_in_on_its_moment() {
    let input: Vec<f32> = (0..60_000).map(|i| (i as f32 * 0.013).sin() * 0.4).collect();
    let settings = VoiceCleanup {
        noise_removal_on: true,
        noise_removal_strength: 0.75,
        low_cut_on: false,
        noise_gate_on: false,
        leveling_on: false,
        ..settings_with_chain()
    };
    let largest = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // The isolation takes all of it out: what is left is the quarter strength leaves as it came.
    let unit = fake_isolation(480, 0.0, None, largest.clone());
    let cleaned = voice::render(&[input.clone(), input.clone()], 48_000.0, &settings, Some(&unit), &|| false).expect("rendered");
    assert!(!cleaned.report.noise_removal_unavailable);
    for channel in &cleaned.channels {
        assert_eq!(channel.len(), input.len(), "as long as the recorded track");
        for (a, b) in channel.iter().zip(&input) {
            assert!((a - b * 0.25).abs() < 1e-6, "the dry quarter is lined up with the unit's answer: {a} vs {}", b * 0.25);
        }
    }
    assert_eq!(largest.load(std::sync::atomic::Ordering::Relaxed), voice::NoiseRemoval::SLICE, "the unit is handed a slice at a time");
}

#[test]
fn a_voice_isolation_that_stops_answering_leaves_the_track_cleaned_without_it() {
    let input: Vec<f32> = (0..60_000).map(|i| (i as f32 * 0.013).sin() * 0.4).collect();
    let settings =
        VoiceCleanup { noise_removal_on: true, low_cut_on: false, noise_gate_on: false, leveling_on: false, ..settings_with_chain() };
    let unit = fake_isolation(64, 0.0, Some(3), Default::default());
    let cleaned = voice::render(std::slice::from_ref(&input), 48_000.0, &settings, Some(&unit), &|| false).expect("rendered");
    assert!(cleaned.report.noise_removal_unavailable);
    assert_eq!(cleaned.channels[0], input, "no stretch carries half a step");
}

/// Apple's sound isolation is not deterministic from one run to the next (F1), so there is no
/// golden file for Noise removal: these check what it does instead, as Swift's own tests do.
#[cfg(target_os = "macos")]
mod system_noise_removal {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// Real speech at 48 kHz from the Mac's speech synthesizer (Swift `TestSound.speech`):
    /// Samantha at 180 words a minute, or the Mac's own voice. `None` when it cannot speak.
    fn speech(text: &str) -> Option<Vec<f32>> {
        let folder = tempfile::tempdir().ok()?;
        let file = folder.path().join("speech.wav");
        let say = |voice: &[&str]| {
            std::process::Command::new("/usr/bin/say")
                .args(voice)
                .args(["-r", "180", "-o"])
                .arg(&file)
                .args(["--file-format=WAVE", "--data-format=LEF32@48000", text])
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
                && file.exists()
        };
        if !(say(&["-v", "Samantha"]) || say(&[])) {
            return None;
        }
        cornermark_platform::audio::read_audio(&file).ok().map(|d| d.channels[0].clone())
    }

    /// Steady broadband noise of about `amplitude` peak, the same on every run (Swift `TestSound.noise`).
    fn noise(amplitude: f64, frames: usize) -> Vec<f32> {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        (0..frames)
            .map(|_| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (amplitude * ((state >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0)) as f32
            })
            .collect()
    }

    fn rms(s: &[f32], from: f64, to: f64) -> f64 {
        let part = &s[(from * RATE) as usize..(to * RATE) as usize];
        (part.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / part.len() as f64).sqrt()
    }

    fn db(ratio: f64) -> f64 {
        20.0 * ratio.max(1e-12).log10()
    }

    fn only_noise_removal(strength: f64) -> VoiceCleanup {
        VoiceCleanup {
            is_on: true,
            low_cut_on: false,
            noise_removal_on: true,
            noise_removal_strength: strength,
            noise_gate_on: false,
            leveling_on: false,
            ..VoiceCleanup::default()
        }
    }

    fn unit() -> Option<&'static voice::NoiseRemovalUnit> {
        let unit = voice::system_noise_removal();
        if unit.is_none() {
            eprintln!("skipped: this Mac has no sound isolation unit, so there is nothing to measure");
        }
        unit
    }

    #[test]
    fn noise_removal_lowers_steady_noise_and_keeps_the_voice() {
        let Some(unit) = unit() else { return };
        let Some(voice) = speech("Hello, testing the microphone. This is my voice.") else {
            eprintln!("skipped: the speech synthesizer could not speak on this Mac");
            return;
        };
        // Fan noise throughout, the voice from 1 s, nobody speaking in the last two seconds.
        let seconds = 1.0 + voice.len() as f64 / RATE + 2.0;
        let frames = (seconds * RATE) as usize;
        let start = RATE as usize;
        let fan = noise(0.05, frames);
        let mut speech_only = vec![0.0f32; frames];
        speech_only[start..start + voice.len()].iter_mut().zip(&voice).for_each(|(o, v)| *o = 0.5 * v);
        let input: Vec<f32> = fan.iter().zip(&speech_only).map(|(n, v)| n + v).collect();

        let cleaned = voice::render(std::slice::from_ref(&input), RATE, &only_noise_removal(1.0), Some(unit), &|| false).expect("rendered");
        assert!(!cleaned.report.noise_removal_unavailable, "the unit is here, so Noise removal runs");
        let out = &cleaned.channels[0];
        assert_eq!(out.len(), input.len(), "the cleaned track is as long as the recorded one");

        let quiet = (seconds - 1.5, seconds - 0.5);
        let noise_change = db(rms(out, quiet.0, quiet.1) / rms(&input, quiet.0, quiet.1));
        assert!(noise_change < -12.0, "steady noise where nobody speaks drops by at least 12 dB: {noise_change:.1} dB");

        let spoken = (1.0, 1.0 + voice.len() as f64 / RATE);
        let voice_change = db(rms(out, spoken.0, spoken.1) / rms(&speech_only, spoken.0, spoken.1));
        assert!(voice_change.abs() < 6.0, "the voice keeps its level within 6 dB: {voice_change:.1} dB");
        // The voice is kept where it is, word for word: the 10 ms loudness of what is left
        // follows the clean voice's far more closely than the noisy input's did. (The unit
        // rebuilds the voice, so its samples, unlike its envelope, are not the input's.)
        let input_follows = envelope_match(&input, &speech_only, spoken);
        let output_follows = envelope_match(out, &speech_only, spoken);
        assert!(output_follows > 0.95, "the cleaned voice follows the spoken words: {output_follows:.3}");
        assert!(output_follows > input_follows, "closer than the noisy input: {output_follows:.3} vs {input_follows:.3}");
        // On its moment: the voice 20 ms earlier or later follows the words less well.
        for lag in [-960i64, 960] {
            let shifted: Vec<f32> = (0..out.len() as i64).map(|i| out.get((i + lag).max(0) as usize).copied().unwrap_or(0.0)).collect();
            let off = envelope_match(&shifted, &speech_only, spoken);
            assert!(off < output_follows, "the unit's latency is taken out: {lag} frames off follows {off:.3} >= {output_follows:.3}");
        }
    }

    /// How closely the 10 ms loudness of `a` follows `b` between `span`'s ends, in decibels with
    /// a -60 dB floor: the correlation of the two envelopes, 1 for the same shape.
    fn envelope_match(a: &[f32], b: &[f32], span: (f64, f64)) -> f64 {
        let window = (RATE / 100.0) as usize;
        let env = |s: &[f32]| -> Vec<f64> {
            s[(span.0 * RATE) as usize..(span.1 * RATE) as usize]
                .chunks_exact(window)
                .map(|w| db((w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / window as f64).sqrt()).max(-60.0))
                .collect()
        };
        let (x, y) = (env(a), env(b));
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let (mx, my) = (mean(&x), mean(&y));
        let cov: f64 = x.iter().zip(&y).map(|(p, q)| (p - mx) * (q - my)).sum();
        let var = |v: &[f64], m: f64| v.iter().map(|p| (p - m).powi(2)).sum::<f64>();
        cov / (var(&x, mx) * var(&y, my)).sqrt()
    }

    #[test]
    fn half_strength_takes_out_less_and_keeps_the_sound_on_its_moment() {
        let Some(unit) = unit() else { return };
        let frames = 6 * RATE as usize;
        // Steady noise with one loud knock at 3 s (Swift's test).
        let mut input = noise(0.05, frames);
        for (i, v) in input.iter_mut().enumerate().skip(3 * RATE as usize).take(240) {
            *v += (0.8 * (2.0 * std::f64::consts::PI * 2_000.0 * i as f64 / RATE).cos()) as f32;
        }
        let half = voice::render(std::slice::from_ref(&input), RATE, &only_noise_removal(0.5), Some(unit), &|| false).expect("rendered");
        let whole = voice::render(std::slice::from_ref(&input), RATE, &only_noise_removal(1.0), Some(unit), &|| false).expect("rendered");
        assert!(!half.report.noise_removal_unavailable && !whole.report.noise_removal_unavailable);
        let level = |s: &[f32]| rms(s, 4.5, 5.5);
        assert!(level(&half.channels[0]) < level(&input) * 0.7, "half strength takes noise out");
        assert!(level(&half.channels[0]) > level(&whole.channels[0]) * 1.5, "but less than full strength");
        let knock = half.channels[0].iter().enumerate().skip(2 * RATE as usize).find(|(_, v)| v.abs() > 0.25).map(|(i, _)| i as f64 / RATE);
        assert!((knock.unwrap_or(0.0) - 3.0).abs() < 0.001, "the sound stays on its moment however late the unit answers: {knock:?}");
    }

    #[test]
    fn at_strength_zero_the_sound_passes_as_it_came_in() {
        let Some(unit) = unit() else { return };
        let input = noise(0.05, 2 * RATE as usize);
        let zero = voice::render(std::slice::from_ref(&input), RATE, &only_noise_removal(0.0), Some(unit), &|| false).expect("rendered");
        assert!(!zero.report.noise_removal_unavailable);
        assert_eq!(zero.channels[0], input, "Noise removal at 0 is off");
    }
}
