//! A finished video's sound (Swift `AudioMux`, `AudioMixReader`): every recorded track, at its
//! recorded level, summed into one 48 kHz stereo track as long as the video, because a player plays
//! one track at a time. The pictures are copied as they are; only the sound is encoded.

use std::path::{Path, PathBuf};

use cornermark_platform::audio::{self as platform, DecodedAudio};

use crate::RecordingError;
use crate::track::Resampler;

/// The mixed track's rate.
pub const RATE: f64 = 48_000.0;

/// `tracks` summed into interleaved stereo at 48 kHz, cut or padded with silence to `seconds`.
/// A mono track plays from both sides; a missing or unreadable file is left out.
pub fn mix(tracks: &[DecodedAudio], seconds: f64) -> Vec<f32> {
    let frames = (seconds * RATE).round().max(0.0) as usize;
    let mut out = vec![0.0f32; frames * 2];
    for track in tracks {
        if track.channels.is_empty() {
            continue;
        }
        let channels = if track.rate == RATE {
            track.channels.clone()
        } else {
            match Resampler::new(track.rate, RATE, track.channels.len()) {
                Some(mut r) => {
                    let mut c = r.convert(&track.channels, false);
                    for (all, rest) in c.iter_mut().zip(r.convert(&[], true)) {
                        all.extend(rest);
                    }
                    c
                }
                None => continue,
            }
        };
        let (left, right) = (&channels[0], &channels[channels.len().min(2) - 1]);
        for i in 0..frames.min(left.len()) {
            out[2 * i] += left[i];
            out[2 * i + 1] += right[i];
        }
    }
    out
}

/// Copies the pictures of `video` into `output` with `audio` mixed into one AAC track of `seconds`.
/// Fails when none of the files has sound.
pub fn mux(video: &Path, audio: &[PathBuf], seconds: f64, output: &Path) -> Result<(), RecordingError> {
    let tracks: Vec<DecodedAudio> = audio.iter().filter_map(|p| platform::read_audio(p).ok()).collect();
    if tracks.is_empty() {
        return Err(RecordingError::Writer("there is no sound to add".into()));
    }
    let stereo = mix(&tracks, seconds);
    platform::mux(video, &stereo, output).map_err(|e| RecordingError::Writer(e.to_string()))
}

/// What became of Voice cleanup while a plain recording's sound was added (Swift `AudioMux.Cleanup`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cleanup {
    /// Nothing was cleaned: there was no microphone to clean, or the recording setting is off.
    Off,
    /// The Microphone track went in cleaned. Noise removal is the one step a system can lack.
    Cleaned { noise_removal_unavailable: bool },
    /// Cleaning failed, so the Microphone track went in as recorded; `reason` is for the log.
    Failed { reason: String },
}

impl std::fmt::Display for Cleanup {
    /// As Swift's log writes it (`String(describing:)`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cleanup::Off => f.write_str("off"),
            Cleanup::Cleaned { noise_removal_unavailable } => write!(f, "cleaned(noiseRemovalUnavailable: {noise_removal_unavailable})"),
            Cleanup::Failed { reason } => write!(f, "failed(reason: {reason:?})"),
        }
    }
}

/// How a recording's microphone is cleaned: its decoded samples into cleaned ones.
pub type CleanVoice = dyn Fn(&DecodedAudio) -> Result<crate::voice::Cleaned, String> + Send + Sync;

/// A plain MP4 recording's cleaning (Swift `AudioMux.cleanRecordingVoice`): every step on at the
/// project defaults, with the system's Noise removal where there is one.
pub fn clean_recording_voice(track: &DecodedAudio) -> Result<crate::voice::Cleaned, String> {
    crate::voice::render(&track.channels, track.rate, &crate::voice::recording_cleanup(), crate::voice::system_noise_removal(), &|| false)
        .ok_or_else(|| "stopped".to_owned())
}

/// [`mux`], with `microphone`, one of `audio`, cleaned first by `clean` after the recording,
/// never live (Swift `AudioMux.mux(video:audio:cleaning:to:clean:)`). `None` mixes the files as
/// they are. Other tracks, such as the System audio track, are never cleaned, and the recorded
/// files are never changed. When cleaning or mixing the cleaned sound fails, the microphone goes
/// in as recorded and the answer says so; this fails only when no sound can be added at all.
pub fn mux_cleaning(
    video: &Path,
    audio: &[PathBuf],
    microphone: Option<&Path>,
    seconds: f64,
    output: &Path,
    clean: &CleanVoice,
) -> Result<Cleanup, RecordingError> {
    let Some(microphone) = microphone.filter(|m| audio.iter().any(|a| a == m)) else {
        mux(video, audio, seconds, output)?;
        return Ok(Cleanup::Off);
    };
    let decoded: Vec<(bool, DecodedAudio)> =
        audio.iter().filter_map(|p| platform::read_audio(p).ok().map(|d| (p.as_path() == microphone, d))).collect();
    if decoded.is_empty() {
        return Err(RecordingError::Writer("there is no sound to add".into()));
    }
    let reason = match decoded.iter().find(|(is_mic, _)| *is_mic) {
        None => "the microphone could not be read".to_owned(),
        Some((_, mic)) => match clean(mic) {
            Err(e) => format!("the microphone could not be cleaned: {e}"),
            Ok(cleaned) => {
                let tracks: Vec<DecodedAudio> = decoded
                    .iter()
                    .map(|(is_mic, d)| if *is_mic { DecodedAudio { channels: cleaned.channels.clone(), ..d.clone() } } else { d.clone() })
                    .collect();
                match platform::mux(video, &mix(&tracks, seconds), output) {
                    Ok(()) => return Ok(Cleanup::Cleaned { noise_removal_unavailable: cleaned.report.noise_removal_unavailable }),
                    // A cleaned copy the mixer cannot take must not cost the recording its sound.
                    Err(e) => format!("the cleaned microphone could not be mixed: {e}"),
                }
            }
        },
    };
    let tracks: Vec<DecodedAudio> = decoded.into_iter().map(|(_, d)| d).collect();
    platform::mux(video, &mix(&tracks, seconds), output).map_err(|e| RecordingError::Writer(e.to_string()))?;
    Ok(Cleanup::Failed { reason })
}
