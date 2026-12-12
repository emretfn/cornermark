//! Cornermark's video editor engine (spec #64 "Compositor" and the export half of "Media"; Swift
//! `CornermarkVideoEditor` without its views). The editor window lives in the app crate
//! (`cornermark::video_editor`) and drives these pieces:
//!
//! - [`gpu`]: the wgpu device the compositor draws on (its own, or one made elsewhere).
//! - [`compositor`]: one frame of the finished video on the GPU (backdrop, the recording placed
//!   by the crop and clipped to the rounded frame); [`compositor::Placement`] is the geometry
//!   overlays use.
//! - [`frames`]: the recording's pictures by source time, decoded in order (Swift `ClipReader`).
//! - [`export`]: the export pipeline: decode → compositor → hardware H.264 encoder, with the
//!   sound tracks mixed in, on three threads.
//! - [`import`]: a video file made into a project (Swift `VideoImport`).
//! - [`sound`], [`voice_cache`]: the project's sound with Voice cleanup, its cleaned Microphone
//!   tracks kept beside the recording, the preview's player.
//! - [`thumbnails`]: the timeline's small pictures of the recording, and whether it has sound.
#![forbid(unsafe_code)]

pub mod compositor;
pub mod export;
pub mod frames;
pub mod gpu;
pub mod import;
pub mod preview;
pub mod sound;
pub mod thumbnails;
pub mod transport;
pub mod voice_cache;

pub use compositor::{Compositor, PixelOrder, Placement, SourcePicture};
pub use gpu::{Gpu, GpuError};
