//! What one frame of the finished video shows (Swift `FrameState`, `frameState(_:outputTime:)`):
//! the compositor's input. V1 fills the source moment and the crop; the pointer, the camera
//! bubble and the click rings and keystroke badge join as fields here in V3/V4, together with the
//! layers that draw them (`cornermark-video`'s compositor).

use crate::project::RecordingProject;

/// The part of the recording a frame shows, 0…1 of each side, top-left origin (Swift `ZoomRect`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ZoomRect {
    pub const FULL: ZoomRect = ZoomRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };

    /// 1 is the whole picture, 2 shows half its width.
    pub fn scale(&self) -> f64 {
        1.0 / self.width
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameState {
    /// Seconds into the recording whose picture the frame shows.
    pub source_time: f64,
    /// The part of the recorded area the picture shows ([`crate::zoom::camera_rect`]).
    pub crop: ZoomRect,
}

/// The frame `output_time` seconds into the finished video. Clips map it to the recording.
pub fn frame_state(project: &RecordingProject, output_time: f64) -> FrameState {
    // Zooms sit on the finished video's timeline, so the crop follows output time after clips
    // have mapped it to the source.
    FrameState { source_time: project.timeline().source_time(output_time), crop: crate::zoom::camera_rect(project, output_time) }
}
