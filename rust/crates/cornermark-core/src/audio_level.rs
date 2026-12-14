//! How loud sound is, and when a recording microphone gives none (Swift `AudioLevel.swift`).

/// How loud a stretch of sound is, as linear amplitudes where 1 is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioLevel {
    pub rms: f32,
    pub peak: f32,
}

impl AudioLevel {
    pub const SILENCE: AudioLevel = AudioLevel { rms: 0.0, peak: 0.0 };

    /// The level of every sample in every channel together.
    pub fn measure<C: AsRef<[f32]>>(channels: &[C]) -> AudioLevel {
        let (mut sum, mut peak, mut count) = (0.0f64, 0.0f32, 0usize);
        for channel in channels {
            let channel = channel.as_ref();
            for &s in channel {
                sum += f64::from(s * s);
                peak = peak.max(s.abs());
            }
            count += channel.len();
        }
        AudioLevel { rms: if count == 0 { 0.0 } else { (sum / count as f64).sqrt() as f32 }, peak }
    }

    /// Decibels relative to full scale, never below -96.
    pub fn decibels(amplitude: f32) -> f32 {
        Self::decibels_above(amplitude, -96.0)
    }

    /// Decibels relative to full scale, never below `floor`.
    pub fn decibels_above(amplitude: f32, floor: f32) -> f32 {
        if amplitude <= 0.0 { floor } else { floor.max(20.0 * amplitude.log10()) }
    }

    /// Where a meter shows this level, 0 to 1, over -60 dBFS to full scale.
    pub fn meter_fraction(&self) -> f32 {
        let floor = -60.0;
        let db = Self::decibels_above(self.rms, floor);
        ((db - floor) / -floor).clamp(0.0, 1.0)
    }
}

/// Decides when a recording microphone gives no sound (muted, input volume at zero, or no longer
/// sending): every sample of [`MicrophoneSilence::DELAY`] seconds under -80 dBFS, or nothing at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicrophoneSilence {
    /// The last moment that had sound, or the start of listening.
    last_sound: f64,
}

impl MicrophoneSilence {
    pub const THRESHOLD: f32 = 0.0001;
    pub const DELAY: f64 = 3.0;

    pub fn new(start: f64) -> MicrophoneSilence {
        MicrophoneSilence { last_sound: start }
    }

    pub fn last_sound(&self) -> f64 {
        self.last_sound
    }

    /// One stretch of sound that ended at `end` seconds.
    pub fn hear(&mut self, level: AudioLevel, end: f64) {
        if level.peak >= Self::THRESHOLD {
            self.last_sound = self.last_sound.max(end);
        }
    }

    /// Starts the wait over, such as after a pause, when nothing was listened to.
    pub fn restart(&mut self, time: f64) {
        self.last_sound = self.last_sound.max(time);
    }

    pub fn is_silent(&self, now: f64) -> bool {
        now - self.last_sound >= Self::DELAY
    }
}
