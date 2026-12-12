//! Motion blur (Swift `MotionBlur.swift`): which states one output frame averages, the way a
//! camera's open shutter smears what moves fast within one frame. The compositor draws them and
//! averages the drawings (`cornermark-video`'s `Compositor::draw_samples`).

use crate::frame_state::{FrameState, frame_state};
use crate::project::{MotionBlur, MotionBlurScope, ProjectSource, RecordingProject};

impl MotionBlur {
    /// The fewest drawings a moving frame averages with the shutter open all the way.
    pub const SAMPLES_PER_FRAME: usize = 16;
    /// Neighbouring drawings land at most this many output pixels apart.
    pub const SAMPLE_SPACING: f64 = 1.5;
    pub const MAX_SAMPLES: usize = 64;
    /// Below this many output pixels of movement inside the shutter window the frame is sharp.
    pub const STILL_THRESHOLD: f64 = 0.05;

    /// The shutter angle held in its range.
    pub fn angle(&self) -> f64 {
        self.shutter_angle.max(Self::SHUTTER_RANGE.0).min(Self::SHUTTER_RANGE.1)
    }

    /// The fewest drawings a moving frame averages at this angle.
    pub fn sample_count(&self) -> usize {
        ((self.angle() / 360.0 * Self::SAMPLES_PER_FRAME as f64).ceil() as usize).max(2)
    }

    /// `count` moments evenly spaced inside a shutter window centred on `t`.
    pub fn sample_times(&self, t: f64, fps: i64, count: Option<usize>) -> Vec<f64> {
        let n = count.unwrap_or_else(|| self.sample_count());
        let window = self.angle() / 360.0 / fps.max(1) as f64;
        (0..n).map(|i| t + window * ((i as f64 + 0.5) / n as f64 - 0.5)).collect()
    }
}

/// The states one output frame averages (Swift `frameSamples`). One state, the sharp frame, when
/// blur is off or nothing it covers moves inside the shutter window. Each sample is the frame at
/// `t` with the crop, and the pointer when the scope covers it, taken at its own moment; the
/// recording's picture, the camera, the rings and the badge stay those of `t`. `pixels_across` is
/// the width the recording is drawn at: the faster it moves, the more samples.
pub fn frame_samples(project: &RecordingProject, t: f64, fps: i64, pixels_across: f64) -> Vec<FrameState> {
    let sharp = frame_state(project, t);
    let blur = project.edits.motion_blur;
    if blur.scope == MotionBlurScope::Off {
        return vec![sharp];
    }
    let timeline = project.timeline();
    let clip = timeline.clip_index(t);
    let sample = |at: f64| {
        let moment = frame_state(project, at);
        let mut state = sharp.clone();
        state.crop = moment.crop;
        // Across a cut the pointer is somewhere else in the recording, which is not movement.
        if blur.scope == MotionBlurScope::ZoomsAndCursor && timeline.clip_index(at) == clip {
            state.cursor = moment.cursor;
        }
        state
    };
    let window = blur.angle() / 360.0 / fps.max(1) as f64;
    let travel = pixels_moved(&sample(t - window / 2.0), &sample(t + window / 2.0), &project.source, pixels_across);
    if travel < MotionBlur::STILL_THRESHOLD {
        return vec![sharp];
    }
    let count = MotionBlur::MAX_SAMPLES.min(blur.sample_count().max((travel / MotionBlur::SAMPLE_SPACING).ceil() as usize + 1));
    blur.sample_times(t, fps, Some(count)).into_iter().map(sample).collect()
}

/// How far the farthest edge of the picture, or the pointer, travels between two states, in
/// pixels of a recording drawn `pixels_across` wide (Swift `FrameState.pixelsMoved`).
fn pixels_moved(a: &FrameState, b: &FrameState, area: &ProjectSource, pixels_across: f64) -> f64 {
    let (ca, cb) = (a.crop, b.crop);
    let width = ((ca.width + cb.width) / 2.0).max(1e-6);
    let height = ((ca.height + cb.height) / 2.0).max(1e-6);
    let across = pixels_across / width;
    let down = pixels_across * area.point_height / area.point_width.max(1.0) / height;
    let mut travel = (ca.x - cb.x).abs().max((ca.x + ca.width - cb.x - cb.width).abs()) * across;
    travel = travel.max((ca.y - cb.y).abs().max((ca.y + ca.height - cb.y - cb.height).abs()) * down);
    if let (Some(p), Some(q)) = (&a.cursor, &b.cursor) {
        travel = travel.max((p.x - q.x).hypot(p.y - q.y) * pixels_across / area.point_width.max(1.0) / width);
    }
    travel
}
