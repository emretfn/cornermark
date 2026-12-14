//! The cleaned Microphone track kept inside the project folder beside the recorded one (Swift
//! `VoiceCleanupCache`). It is a cache: its name is made from the settings, the recorded file and
//! [`VERSION`] exactly as the Swift app makes it, so a copy either app made plays in the other, a
//! copy made for anything else is never used, and it can always be made again.
//!
//! A copy is written in the recorded file's own format (AAC at 128 kbit/s a channel for an M4A,
//! 32-bit float for a WAV), under a hidden name first and moved in whole, so a half-written file
//! never carries a settings name.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use cornermark_core::document_json::swift_double;
use cornermark_core::project::VoiceCleanup;
use cornermark_platform::audio::{AacWriter, AudioSettings};
use sha2::{Digest, Sha256};

/// Bump when a step starts sounding different, so files cleaned by an older build are made again.
/// The Swift app's value: both apps make the same sound.
pub const VERSION: u32 = 6;
pub const PREFIX: &str = "voice-cleanup-";

/// The settings as far as the sound goes (Swift `VoiceCleanupCache.sound(of:)`): the master
/// switch and the values of steps that are off do not change it, and Noise removal at strength 0
/// is off.
pub fn sound_of(settings: &VoiceCleanup) -> VoiceCleanup {
    let d = VoiceCleanup::default();
    let mut s = settings.clamped();
    s.is_on = true;
    if !s.low_cut_on {
        s.low_cut_frequency = d.low_cut_frequency;
    }
    if !s.runs_noise_removal() {
        s.noise_removal_on = false;
        s.noise_removal_strength = d.noise_removal_strength;
    }
    if !s.noise_gate_on {
        s.noise_gate_threshold = d.noise_gate_threshold;
    }
    s
}

/// The settings without Noise removal, whose copy these settings play where Noise removal cannot run.
pub fn without_noise_removal(settings: &VoiceCleanup) -> VoiceCleanup {
    VoiceCleanup { noise_removal_on: false, ..*settings }
}

/// `settings` as Swift's `JSONEncoder` with `.sortedKeys` writes them, compact.
fn settings_json(s: &VoiceCleanup) -> String {
    format!(
        "{{\"isOn\":{},\"levelingOn\":{},\"lowCutFrequency\":{},\"lowCutOn\":{},\"noiseGateOn\":{},\"noiseGateThreshold\":{},\"noiseRemovalOn\":{},\"noiseRemovalStrength\":{}}}",
        s.is_on,
        s.leveling_on,
        swift_double(s.low_cut_frequency),
        s.low_cut_on,
        s.noise_gate_on,
        swift_double(s.noise_gate_threshold),
        s.noise_removal_on,
        swift_double(s.noise_removal_strength)
    )
}

/// A Double as Swift's string interpolation writes it: like `JSONEncoder`, but an integral value
/// keeps its `.0`.
fn swift_description(v: f64) -> String {
    let s = swift_double(v);
    if v.is_finite() && v.fract() == 0.0 && !s.contains('e') { format!("{s}.0") } else { s }
}

/// The recorded file's size and modification time as Foundation reads them (`attributesOfItem`:
/// `.size`, `.modificationDate.timeIntervalSince1970`); 0 for what cannot be read.
fn size_and_modified(path: &Path) -> (u64, f64) {
    let Ok(meta) = std::fs::metadata(path) else { return (0, 0.0) };
    let modified = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |d| d.as_secs() as f64 + f64::from(d.subsec_nanos()) * 1e-9);
    (meta.len(), modified)
}

/// The start of the name of every cleaned copy of `microphone`.
fn lead(microphone: &Path) -> String {
    let stem = microphone.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{PREFIX}{stem}-")
}

fn extension(microphone: &Path) -> String {
    microphone.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default()
}

fn with_extension(name: String, ext: &str) -> String {
    if ext.is_empty() { name } else { format!("{name}.{ext}") }
}

/// Where the cleaned copy of `microphone` for `settings` lives, whether or not it has been made
/// (Swift `VoiceCleanupCache.file(for:settings:)`). Its name starts with the microphone's, so
/// copies of two recorded files in one folder never mix.
pub fn file(microphone: &Path, settings: &VoiceCleanup) -> PathBuf {
    let (size, modified) = size_and_modified(microphone);
    let name = microphone.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let key = format!("{VERSION}|{name}|{size}|{}|{}", swift_description(modified), settings_json(&sound_of(settings)));
    let digest: String = Sha256::digest(key.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    folder(microphone).join(with_extension(format!("{}{digest}", lead(microphone)), &extension(microphone)))
}

fn folder(microphone: &Path) -> PathBuf {
    microphone.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// The copies of `microphone` that can play for `settings`: first the one cleaned for them, then,
/// when they run Noise removal, the one cleaned without it, which plays where Noise removal
/// cannot run.
pub fn candidates(microphone: &Path, settings: &VoiceCleanup) -> Vec<PathBuf> {
    let asked = file(microphone, settings);
    let without = file(microphone, &without_noise_removal(settings));
    if asked == without { vec![asked] } else { vec![asked, without] }
}

/// The cleaned copy of `microphone` that plays for `settings` now, `None` until it is made. Where
/// Noise removal cannot run (`noise_removal_here` false), that is the copy made without it.
pub fn ready(microphone: &Path, settings: &VoiceCleanup, noise_removal_here: bool) -> Option<PathBuf> {
    let candidates = candidates(microphone, settings);
    if candidates[0].exists() {
        return Some(candidates[0].clone());
    }
    if candidates.len() < 2 || noise_removal_here {
        return None;
    }
    candidates.into_iter().skip(1).find(|c| c.exists())
}

/// A hidden name to write a copy of `microphone` under before it is moved in whole: the lead
/// after a dot and a UUID-shaped stem, as Swift names its half-written copies.
pub fn partial(microphone: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let n = nanos ^ (u128::from(std::process::id()) << 96) ^ (u128::from(NEXT.fetch_add(1, Ordering::Relaxed)) << 64);
    let hex = format!("{n:032X}");
    let id = format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]);
    folder(microphone).join(with_extension(format!(".{}{id}", lead(microphone)), &extension(microphone)))
}

/// Whether the file named `name` is a cleaned copy of `microphone`, or with `partial` one being written.
fn is_copy(name: &str, microphone: &Path, partial: bool) -> bool {
    let lead = format!("{}{}", if partial { "." } else { "" }, lead(microphone));
    let ext = extension(microphone);
    let ext = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let Some(stem) = name.strip_prefix(&lead).and_then(|r| r.strip_suffix(&ext)) else { return false };
    if partial {
        // A UUID, as Swift names them, or ours.
        stem.len() == 36 && stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    } else {
        stem.len() == 16 && stem.chars().all(|c| c.is_ascii_hexdigit())
    }
}

/// The cleaned copies of `microphone` to remove: all but the ones in `keeping`, and with
/// `partials` also the half-written ones, which only go when no render of `microphone` writes one.
pub fn stale(microphone: &Path, keeping: &[PathBuf], partials: bool) -> Vec<PathBuf> {
    let folder = folder(microphone);
    let kept: Vec<_> = keeping.iter().filter_map(|k| k.file_name()).collect();
    let Ok(entries) = std::fs::read_dir(&folder) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| {
            !kept.iter().any(|k| *k == std::ffi::OsStr::new(name))
                && (is_copy(name, microphone, false) || partials && is_copy(name, microphone, true))
        })
        .map(|name| folder.join(name))
        .collect()
}

/// Writes `channels` at `rate` to `path` in the format its extension names, as Swift writes a
/// cleaned copy in the recorded file's format. Fails for a format this build does not write.
pub fn write(path: &Path, channels: &[Vec<f32>], rate: f64) -> Result<(), String> {
    let count = channels.len();
    let frames = channels.first().map_or(0, Vec::len);
    let interleaved: Vec<f32> = (0..frames).flat_map(|i| channels.iter().map(move |c| c[i])).collect();
    match extension(path).to_ascii_lowercase().as_str() {
        "m4a" | "mp4" | "m4v" | "mov" | "aac" if count == 1 || count == 2 => {
            let settings = AudioSettings {
                rate: rate.round() as u32,
                channels: count as u32,
                // Swift `VoiceCleanupRenderer.outputSettings`: AAC keeps a cleaned track about as small as the recorded one.
                bit_rate: 128_000 * count as u32,
                real_time: false,
                fragment_seconds: None,
            };
            let mut writer = AacWriter::create(path, &settings).map_err(|e| e.to_string())?;
            if let Err(e) = writer.append(&interleaved) {
                writer.cancel();
                return Err(e.to_string());
            }
            writer.finish().map_err(|e| e.to_string())
        }
        "wav" | "wave" => write_wav(path, &interleaved, count, rate).map_err(|e| e.to_string()),
        other => Err(format!("no cleaned copy is written as .{other}")),
    }
}

/// 32-bit float WAV (format 3), as F1's voice fixtures are.
fn write_wav(path: &Path, interleaved: &[f32], channels: usize, rate: f64) -> std::io::Result<()> {
    let data = (interleaved.len() * 4) as u32;
    let rate = rate.round() as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&(channels as u16).to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4 * channels as u32).to_le_bytes());
    out.extend_from_slice(&(4 * channels as u16).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for v in interleaved {
        out.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, out)
}
