//! What one frame of the finished video shows (Swift `FrameState`, `frameState(_:outputTime:)`):
//! the compositor's input. The source moment, the crop (V3's zooms), the pointer, the camera
//! bubble, and the click rings and keystroke badge (V4); `cornermark-video`'s compositor draws them.

use crate::camera::{CameraFrame, layout};
use crate::cursor_track::{CursorFrame, CursorTrack, first_click_index};
use crate::geometry::Size;
use crate::input::{ClickEvent, ClickHighlight, ClickRing, InputOverlay, InputOverlayState};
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameState {
    /// Seconds into the recording whose picture the frame shows.
    pub source_time: f64,
    /// The part of the recorded area the picture shows ([`crate::zoom::camera_rect`]).
    pub crop: ZoomRect,
    /// `None` when the viewer hid the pointer or the recording has none.
    pub cursor: Option<CursorFrame>,
    /// Where the camera goes (its picture is the camera file at `source_time`); ignores the crop.
    pub camera: Option<CameraFrame>,
    /// The click rings and the keystroke badge, in recording points like the pointer.
    pub input: InputOverlayState,
}

impl Default for ZoomRect {
    fn default() -> ZoomRect {
        ZoomRect::FULL
    }
}

impl FrameState {
    /// Only the source moment and the crop: no pointer, camera or marks.
    pub fn plain(source_time: f64, crop: ZoomRect) -> FrameState {
        FrameState { source_time, crop, ..FrameState::default() }
    }
}

/// The frame `output_time` seconds into the finished video. Clips map it to the recording.
pub fn frame_state(project: &RecordingProject, output_time: f64) -> FrameState {
    let source_time = project.timeline().source_time(output_time);
    let area = Size::new(project.source.point_width, project.source.point_height);
    let camera = project.source.camera.as_ref().and_then(|_| layout::frame(&project.edits.camera, area, source_time));
    FrameState {
        source_time,
        // Zooms sit on the finished video's timeline, so the crop follows output time after
        // clips have mapped it to the source.
        crop: crate::zoom::camera_rect(project, output_time),
        cursor: CursorTrack::frame(project, source_time),
        camera,
        input: input_overlay(project, source_time),
    }
}

/// The rings and the badge at `source_time` (Swift `RecordingProject.inputOverlay(at:)`).
pub fn input_overlay(project: &RecordingProject, source_time: f64) -> InputOverlayState {
    let e = &project.edits;
    let mut state = InputOverlay::state(&[], &project.events.keys, &e.clicks, &e.keystrokes, source_time);
    state.rings = click_rings(project, source_time);
    state
}

/// The click rings at `source_time`, each centred on the drawn pointer (Swift `clickRings(at:)`).
pub fn click_rings(project: &RecordingProject, source_time: f64) -> Vec<ClickRing> {
    let h = &project.edits.clicks;
    if !h.is_visible {
        return Vec::new();
    }
    let clicks = &project.events.clicks;
    clicks[first_click_index(clicks, source_time - ClickHighlight::LIFETIME)..]
        .iter()
        .take_while(|c| c.t <= source_time)
        .filter_map(|c| {
            let (x, y) = CursorTrack::anchor(c, project);
            InputOverlay::ring(&ClickEvent { t: c.t, x, y }, h, source_time)
        })
        .collect()
}
