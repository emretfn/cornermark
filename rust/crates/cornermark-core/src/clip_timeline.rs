//! The finished video's timeline (Swift `ClipTimeline.swift`): the project's clips back to back.
//! Output time runs over the clips in order, source time is the recording's own. Clips are
//! ordered, apart and inside the source, so source time never runs backwards as output time runs
//! forward, and every track recorded on the source's clock maps through [`ClipTimeline::source_time`].

/// A kept piece of the recording, in seconds of the source video (Swift `Clip`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub start: f64,
    pub end: f64,
}

impl Clip {
    pub fn new(start: f64, end: f64) -> Clip {
        Clip { start, end }
    }

    pub fn duration(&self) -> f64 {
        self.end - self.start
    }
}

/// Which edge of a clip a trim moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipTimeline {
    pub clips: Vec<Clip>,
    pub source_duration: f64,
    /// Source frames per second. Edits put clip edges on this grid, so an output frame always
    /// lands on whole source frames.
    pub fps: f64,
}

impl ClipTimeline {
    /// Puts any list of clips into shape: inside the source, ordered, apart and not empty. A
    /// project without clips, or whose clips all fell outside the source, keeps the whole
    /// recording. `duration` and `fps` are the source's.
    pub fn new(clips: &[Clip], duration: f64, fps: i64) -> ClipTimeline {
        let duration = duration.max(0.0);
        let mut sorted = clips.to_vec();
        // Swift's `sorted(by:)` keeps equal elements in order, as `sort_by` does.
        sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        let mut kept: Vec<Clip> = Vec::new();
        for clip in sorted {
            let start = clip.start.max(kept.last().map_or(0.0, |c| c.end)).max(0.0);
            let end = clip.end.min(duration);
            if end - start > 1e-9 {
                kept.push(Clip { start, end });
            }
        }
        if kept.is_empty() {
            kept.push(Clip { start: 0.0, end: duration });
        }
        ClipTimeline { clips: kept, source_duration: duration, fps: fps.max(1) as f64 }
    }

    fn like(&self, clips: Vec<Clip>) -> ClipTimeline {
        ClipTimeline { clips, source_duration: self.source_duration, fps: self.fps }
    }

    pub fn frame(&self) -> f64 {
        1.0 / self.fps
    }

    /// The finished video's length.
    pub fn duration(&self) -> f64 {
        self.clips.iter().map(Clip::duration).sum()
    }

    /// Where each clip begins in the finished video.
    pub fn starts(&self) -> Vec<f64> {
        let mut at = 0.0;
        self.clips
            .iter()
            .map(|c| {
                let s = at;
                at += c.duration();
                s
            })
            .collect()
    }

    /// Where one clip ends and the next begins, in the finished video.
    pub fn cuts(&self) -> Vec<f64> {
        self.starts().into_iter().skip(1).collect()
    }

    /// The clip playing at `t`. A cut belongs to the clip it starts.
    pub fn clip_index(&self, t: f64) -> usize {
        self.starts().iter().rposition(|s| *s <= t + 1e-9).unwrap_or(0)
    }

    /// The source moment shown at `t` seconds of the finished video. At the end and past it, the
    /// middle of the last kept frame.
    pub fn source_time(&self, t: f64) -> f64 {
        let last = self.clips[self.clips.len() - 1];
        if t >= self.duration() - 1e-9 {
            return (last.end - self.frame() / 2.0).max(last.start);
        }
        let i = self.clip_index(t.max(0.0));
        self.clips[i].start + t.max(0.0) - self.starts()[i]
    }

    /// Where a source moment plays in the finished video, or `None` when it was cut out.
    pub fn output_time(&self, s: f64) -> Option<f64> {
        self.clips
            .iter()
            .zip(self.starts())
            .find(|(c, _)| s >= c.start - 1e-9 && s < c.end - 1e-9)
            .map(|(c, at)| at + s - c.start)
    }

    /// Two clips where one was, cut at the source frame nearest `t`. `None` when either piece
    /// would be shorter than a frame.
    pub fn splitting(&self, t: f64) -> Option<ClipTimeline> {
        let i = self.clip_index(t);
        let clip = self.clips[i];
        let cut = self.snap(clip.start + t - self.starts()[i]);
        if cut - clip.start < self.frame() - 1e-9 || clip.end - cut < self.frame() - 1e-9 {
            return None;
        }
        let mut next = self.clips.clone();
        next.splice(i..=i, [Clip { start: clip.start, end: cut }, Clip { start: cut, end: clip.end }]);
        Some(self.like(next))
    }

    /// Without clip `index`. `None` for the last clip left, since a video needs at least one.
    pub fn deleting(&self, index: usize) -> Option<ClipTimeline> {
        if self.clips.len() <= 1 || index >= self.clips.len() {
            return None;
        }
        let mut next = self.clips.clone();
        next.remove(index);
        Some(self.like(next))
    }

    /// Clip `index` with `edge` moved to the source frame nearest `source`.
    pub fn trimming(&self, index: usize, edge: Edge, source: f64) -> ClipTimeline {
        let Some(mut clip) = self.clips.get(index).copied() else { return self.clone() };
        match edge {
            Edge::Start => {
                let lowest = if index > 0 { self.clips[index - 1].end } else { 0.0 };
                clip.start = self.snap(source).max(lowest).min(clip.end - self.frame());
                clip.start = clip.start.max(lowest);
            }
            Edge::End => {
                let highest = if index < self.clips.len() - 1 { self.clips[index + 1].start } else { self.source_duration };
                let end = if self.snap(source) > highest - 1e-9 { highest } else { self.snap(source) };
                clip.end = end.min(highest).max(clip.start + self.frame());
                clip.end = clip.end.min(highest);
            }
        }
        let mut next = self.clips.clone();
        next[index] = clip;
        self.like(next)
    }

    /// Swift `(s * fps).rounded() / fps`: halves away from zero.
    pub fn snap(&self, s: f64) -> f64 {
        (s * self.fps).round() / self.fps
    }
}
