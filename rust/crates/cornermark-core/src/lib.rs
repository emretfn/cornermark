//! Cornermark's OS-independent core (spec #64, ticket F5): geometry, the screenshot document and its edits with undo,
//! annotation geometry, crop geometry and the capture overlay's selection state machine. No OS dependency and no
//! unsafe code; the Swift sources named in each module are the reference.
#![forbid(unsafe_code)]

pub mod annotation_geometry;
pub mod arrow_shape;
pub mod audio_level;
pub mod camera;
pub mod capture_store;
pub mod clip_timeline;
pub mod crop_geometry;
pub mod cursor_track;
pub mod document;
pub mod document_json;
pub mod edit;
pub mod frame_state;
pub mod geometry;
pub mod grid_position;
pub mod input;
pub mod motion_blur;
pub mod plist;
pub mod project;
pub mod project_json;
pub mod selection;
pub mod update;
pub mod video_export;
pub mod zoom;
