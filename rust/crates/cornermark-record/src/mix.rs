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
