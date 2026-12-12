//! Playback over the finished video's timeline (Swift `Transport`, `Timecode`). A pure state
//! machine: every method takes the host clock's `now` in seconds, so the same calls give the same
//! answers in a test and in the running app.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransportState {
    Paused {
        at: f64,
    },
    /// Playing since host time `since`, when the playhead was at `from`.
    Playing {
        from: f64,
        since: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    state: TransportState,
    duration: f64,
}

impl Transport {
    pub fn new(duration: f64) -> Transport {
        Transport { state: TransportState::Paused { at: 0.0 }, duration: duration.max(0.0) }
    }

    pub fn state(&self) -> TransportState {
        self.state
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.state, TransportState::Playing { .. })
    }

    /// The playhead at `now`. Playing never runs past the end.
    pub fn time(&self, now: f64) -> f64 {
        match self.state {
            TransportState::Paused { at } => at,
            TransportState::Playing { from, since } => self.clamp(from + (now - since).max(0.0)),
        }
    }

    /// Plays from the playhead, or from the start when the playhead is at the end.
    pub fn play(&mut self, now: f64) {
        if self.is_playing() || self.duration <= 0.0 {
            return;
        }
        let at = self.time(now);
        self.state = TransportState::Playing { from: if at >= self.duration { 0.0 } else { at }, since: now };
    }

    pub fn pause(&mut self, now: f64) {
        self.state = TransportState::Paused { at: self.time(now) };
    }

    pub fn toggle(&mut self, now: f64) {
        if self.is_playing() { self.pause(now) } else { self.play(now) }
    }

    /// Moves the playhead and keeps playing if it was.
    pub fn seek(&mut self, t: f64, now: f64) {
        let t = self.clamp(t);
        self.state = if self.is_playing() { TransportState::Playing { from: t, since: now } } else { TransportState::Paused { at: t } };
    }

    /// An edit made the video `duration` long. The playhead moves to `t`, and keeps playing if
    /// it was and `t` is before the end.
    pub fn set_duration(&mut self, duration: f64, t: f64, now: f64) {
        self.duration = duration.max(0.0);
        let at = self.clamp(t);
        self.state = if self.is_playing() && at < self.duration {
            TransportState::Playing { from: at, since: now }
        } else {
            TransportState::Paused { at }
        };
    }

    /// Stops at the end once playing reaches it. Returns whether that happened.
    pub fn settle(&mut self, now: f64) -> bool {
        if !self.is_playing() || self.time(now) < self.duration {
            return false;
        }
        self.state = TransportState::Paused { at: self.duration };
        true
    }

    fn clamp(&self, t: f64) -> f64 {
        t.clamp(0.0, self.duration)
    }
}

/// `0:01.25`: minutes, seconds and hundredths, the readout under the preview (Swift
/// `Timecode.text`), in ASCII digits; the app writes them in the language's digits.
pub fn timecode(seconds: f64) -> String {
    let hundredths = (seconds.max(0.0) * 100.0).floor() as i64;
    format!("{}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}
