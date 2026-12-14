//! Noise removal through RNNoise (W4, `cornermark_record::rnnoise`), the engine Windows uses where
//! macOS has Apple's sound isolation unit. RNNoise is deterministic, so unlike Apple's unit it has
//! a golden (`tests/fixtures/rnnoise-golden.json`); these run on every OS.

use std::path::{Path, PathBuf};

use cornermark_core::project::VoiceCleanup;
use cornermark_record::rnnoise::Rnnoise;
use cornermark_record::voice::{self, CleanupStep, NoiseRemoval, VoiceIsolation};

const RATE: f64 = 48_000.0;

/// A seeded noise source (the same LCG as the Swift fixture generator), uniform in -1…1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// Vowels' first three formants (Hz), as a man says them: a, e, i, o, u.
const VOWELS: [[f64; 3]; 5] =
    [[730.0, 1090.0, 2440.0], [530.0, 1840.0, 2480.0], [270.0, 2290.0, 3010.0], [570.0, 840.0, 2410.0], [300.0, 870.0, 2240.0]];

/// Spoken-like sound with no recording: syllables of a voiced source (harmonics of a pitch that
/// glides and wavers) shaped by the formants of one vowel each, 180 ms apart with short gaps, in
/// words separated by pauses. `seconds` long at `rate`; speaking in `[from, to)`.
fn speech(seconds: f64, from: f64, to: f64, rate: f64) -> Vec<f32> {
    let frames = (seconds * rate) as usize;
    let mut out = vec![0.0f32; frames];
    let mut phase = 0.0f64;
    let mut jitter = Noise(0x5EED_0001);
    let mut wobble = 0.0;
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / rate;
        if t < from || t >= to {
            continue;
        }
        let s = t - from;
        // Words of four syllables (0.72 s), then a 0.28 s pause.
        let in_word = s % 1.0;
        if in_word >= 0.72 {
            continue;
        }
        let syllable = (s / 1.0).floor() as usize * 4 + (in_word / 0.18) as usize;
        let at = in_word % 0.18;
        if at >= 0.15 {
            continue;
        }
        let envelope = (std::f64::consts::PI * at / 0.15).sin().powf(0.6);
        if i % 480 == 0 {
            wobble = 0.9 * wobble + 0.1 * jitter.next();
        }
        let pitch = 115.0 + 25.0 * (2.0 * std::f64::consts::PI * 0.7 * s).sin() + 3.0 * wobble;
        phase += pitch / rate;
        let formants = VOWELS[syllable * 3 % VOWELS.len()];
        let mut v = 0.0;
        let mut n = 1.0;
        while n * pitch < 4_000.0 {
            let f = n * pitch;
            let gain: f64 =
                formants.iter().zip([80.0, 90.0, 120.0]).map(|(&centre, width)| 1.0 / (1.0 + ((f - centre) / width).powi(2))).sum::<f64>()
                    + 0.02;
            v += gain / n.sqrt() * (2.0 * std::f64::consts::PI * n * phase).sin();
            n += 1.0;
        }
        *o = (0.08 * envelope * v) as f32;
    }
    out
}

/// Steady broadband fan noise of about `amplitude` peak, gently low-passed.
fn fan(amplitude: f64, frames: usize, seed: u64) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut last = 0.0;
    (0..frames)
        .map(|_| {
            last = 0.6 * last + 0.4 * noise.next();
            (amplitude * last) as f32
        })
        .collect()
}

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

fn rms(s: &[f32], from: f64, to: f64, rate: f64) -> f64 {
    let part = &s[(from * rate) as usize..((to * rate) as usize).min(s.len())];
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

/// The Noise removal unit RNNoise makes, whatever this OS's own unit is.
fn rnnoise_unit(strength: f64, channels: usize, rate: f64) -> Option<Box<dyn CleanupStep>> {
    Some(Box::new(NoiseRemoval::new(Box::new(Rnnoise::new(channels, rate)), strength, channels)))
}

fn clean(input: &[f32], rate: f64, strength: f64) -> Vec<f32> {
    let cleaned = voice::render(&[input.to_vec()], rate, &only_noise_removal(strength), Some(&rnnoise_unit), &|| false).expect("rendered");
    assert!(!cleaned.report.noise_removal_unavailable, "RNNoise always runs");
    cleaned.channels.into_iter().next().unwrap()
}

/// Speech-to-noise of the spoken-like test sound: its second word over the pause after the last.
fn speech_to_noise(s: &[f32], rate: f64) -> f64 {
    db(rms(s, 1.0, 1.72, rate) / rms(s, 4.2, 5.8, rate))
}

/// Six seconds at `rate`: fan noise throughout, someone speaking from 1 s to 4 s.
fn speaking_over_a_fan(rate: f64) -> (Vec<f32>, Vec<f32>) {
    let voice = speech(6.0, 1.0, 4.0, rate);
    let noisy = add(&voice, &fan(0.05, voice.len(), 0x9E37_79B9_7F4A_7C15));
    (voice, noisy)
}

/// How many frames `out` lies behind `reference`: the shift in -8…8 with the best correlation.
fn lag(reference: &[f32], out: &[f32], rate: f64) -> i64 {
    let (from, to) = ((1.0 * rate) as i64, (3.7 * rate) as i64);
    let corr = |shift: i64| -> f64 { (from..to).map(|i| f64::from(reference[i as usize]) * f64::from(out[(i + shift) as usize])).sum() };
    (-8..=8).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).expect("shifts")
}

#[test]
fn noise_removal_raises_speech_to_noise_and_keeps_the_voice_in_time_at_any_rate() {
    for rate in [48_000.0, 44_100.0, 32_000.0, 16_000.0] {
        let (voice, noisy) = speaking_over_a_fan(rate);
        let out = clean(&noisy, rate, 1.0);
        assert_eq!(out.len(), noisy.len(), "{rate} Hz: the track keeps its length");
        let (before, after) = (speech_to_noise(&noisy, rate), speech_to_noise(&out, rate));
        assert!(after > before + 20.0, "{rate} Hz: speech-to-noise {before:.1} dB → {after:.1} dB");
        let (voice_in, voice_out) = (db(rms(&noisy, 1.0, 3.7, rate)), db(rms(&out, 1.0, 3.7, rate)));
        assert!((voice_out - voice_in).abs() < 3.0, "{rate} Hz: the voice stays as loud ({voice_in:.1} → {voice_out:.1} dB)");
        assert_eq!(lag(&voice, &out, rate), 0, "{rate} Hz: the voice comes out where it went in");
    }
}

/// The Swift fixture generator's "voice-with-room-noise" Microphone track (F1): a 180 Hz voice in
/// bursts over a 60 Hz hum and faint hiss. RNNoise takes the hum down between the bursts.
#[test]
fn the_voice_with_room_noise_fixture_comes_out_with_more_voice_over_noise() {
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/voice/inputs/voice-with-room-noise.wav"));
    let input = read_wav(&path);
    let out = clean(&input, RATE, 1.0);
    // Bursts are on for the first 0.3 s of every 0.5 s, loud in the first second.
    let level = |s: &[f32], keep: &dyn Fn(f64) -> bool| -> f64 {
        let picked: Vec<f64> =
            s.iter().enumerate().filter(|(i, _)| keep(*i as f64 / RATE)).map(|(_, v)| f64::from(*v) * f64::from(*v)).collect();
        (picked.iter().sum::<f64>() / picked.len() as f64).sqrt()
    };
    let speaking = |t: f64| t < 1.0 && (0.05..0.25).contains(&(t % 0.5));
    let quiet = |t: f64| (0.33..0.47).contains(&(t % 0.5));
    let snr = |s: &[f32]| db(level(s, &speaking) / level(s, &quiet));
    let (before, after) = (snr(&input), snr(&out));
    assert!(after > before + 3.0, "speech-to-noise {before:.1} dB → {after:.1} dB");
}

#[test]
fn strength_mixes_the_cleaned_voice_with_the_sound_as_recorded() {
    let (_, noisy) = speaking_over_a_fan(RATE);
    assert_eq!(clean(&noisy, RATE, 0.0), noisy, "strength 0 gives the sound back as it was");
    let quiet = |s: &[f32]| db(rms(s, 4.2, 5.8, RATE));
    let (none, half, whole) = (quiet(&noisy), quiet(&clean(&noisy, RATE, 0.5)), quiet(&clean(&noisy, RATE, 1.0)));
    assert!(whole < half && half < none, "noise left: none {none:.1}, half {half:.1}, whole {whole:.1} dB");
    // Half the noise's amplitude is left at half strength: 6 dB down.
    assert!((none - half - 6.0).abs() < 1.0, "half strength takes about 6 dB off: {none:.1} → {half:.1}");
}

/// The answer does not depend on how the sound is handed over: any slicing, at any rate, gives
/// the same samples, and every frame asked for is ready (no rate makes RNNoise fall behind).
#[test]
fn any_slicing_at_any_rate_gives_the_same_answer() {
    let mut picks = Noise(0xC0FF_EE00);
    for rate in [8_000.0, 11_025.0, 22_050.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0] {
        let input = add(&speech(1.5, 0.2, 1.4, rate), &fan(0.02, (1.5 * rate) as usize, 7));
        let run = |slices: &mut dyn FnMut() -> usize| -> Vec<f32> {
            let mut isolation = Rnnoise::new(1, rate);
            let mut out = Vec::with_capacity(input.len());
            let mut buffer = vec![vec![0.0f32; NoiseRemoval::SLICE]];
            let mut at = 0;
            while at < input.len() {
                let n = slices().clamp(1, NoiseRemoval::SLICE).min(input.len() - at);
                isolation.feed(&[&input[at..at + n]]);
                assert!(isolation.render(n, &mut buffer), "{rate} Hz: {n} frames at {at} are ready");
                out.extend_from_slice(&buffer[0][..n]);
                at += n;
            }
            out
        };
        let whole = run(&mut || NoiseRemoval::SLICE);
        let sliced = run(&mut || 1 + (picks.next().abs() * 700.0) as usize);
        let single = run(&mut || 1);
        assert_eq!(whole, sliced, "{rate} Hz: random slices");
        assert_eq!(whole, single, "{rate} Hz: one frame at a time");
        assert!(whole.iter().all(|v| v.is_finite()), "{rate} Hz: finite samples");
    }
}

#[test]
fn every_channel_is_cleaned_on_its_own() {
    let (_, noisy) = speaking_over_a_fan(RATE);
    let silent = vec![0.0f32; noisy.len()];
    let cleaned =
        voice::render(&[noisy.clone(), silent.clone()], RATE, &only_noise_removal(1.0), Some(&rnnoise_unit), &|| false).expect("rendered");
    assert_eq!(cleaned.channels[0], clean(&noisy, RATE, 1.0), "the voice channel as if alone");
    assert!(cleaned.channels[1].iter().all(|v| v.abs() < 1e-6), "the silent channel stays silent");
}

/// RNNoise is deterministic: the same sound gives the same samples every run, and the level of
/// every 10 ms of the answer matches the checked-in golden (made on an Apple silicon Mac) within
/// what floating-point differences between processors allow. Set `CORNERMARK_RNNOISE_GOLDEN=write`
/// to write it again.
#[test]
fn the_answer_is_the_same_every_run_and_matches_the_golden() {
    let golden_path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rnnoise-golden.json"));
    let mut levels = serde_json::Map::new();
    for rate in [48_000.0, 44_100.0] {
        let (_, noisy) = speaking_over_a_fan(rate);
        let out = clean(&noisy, rate, 1.0);
        assert_eq!(out, clean(&noisy, rate, 1.0), "{rate} Hz: two runs give the same samples");
        let window = (rate / 100.0) as usize;
        let frames: Vec<f64> = out
            .chunks(window)
            .map(|c| {
                let rms = (c.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / c.len() as f64).sqrt();
                (db(rms).max(-120.0) * 100.0).round() / 100.0
            })
            .collect();
        levels.insert(format!("{}", rate as u32), serde_json::json!(frames));
    }
    if std::env::var("CORNERMARK_RNNOISE_GOLDEN").as_deref() == Ok("write") {
        std::fs::create_dir_all(golden_path.parent().unwrap()).unwrap();
        std::fs::write(&golden_path, serde_json::to_string(&serde_json::Value::Object(levels)).unwrap() + "\n").unwrap();
        return;
    }
    let golden: serde_json::Value = serde_json::from_slice(&std::fs::read(&golden_path).expect("rnnoise-golden.json")).expect("json");
    for (rate, frames) in &levels {
        let expected = golden[rate].as_array().unwrap_or_else(|| panic!("golden has {rate} Hz"));
        let frames = frames.as_array().unwrap();
        assert_eq!(frames.len(), expected.len(), "{rate} Hz: frame count");
        let (mut worst, mut sum, mut count) = (0.0f64, 0.0, 0);
        for (i, (a, b)) in frames.iter().zip(expected).enumerate() {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if a.max(b) < -60.0 {
                // Below -60 dBFS only "it is quiet" matters.
                assert!(a.min(b) < -50.0, "{rate} Hz frame {i}: {a} dB, golden {b} dB");
                continue;
            }
            worst = worst.max((a - b).abs());
            sum += (a - b).abs();
            count += 1;
        }
        let mean = sum / f64::from(count);
        assert!(worst < 1.0 && mean < 0.1, "{rate} Hz: 10 ms levels differ by up to {worst:.2} dB (mean {mean:.3} dB)");
    }
}

fn read_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&bytes[36..40], b"data");
    let n = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    bytes[44..44 + n].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}
