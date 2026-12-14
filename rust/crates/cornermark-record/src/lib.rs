//! Cornermark's recording pipeline (Swift `CornermarkCapture/Recording`), behind two seams:
//!
//! ```text
//!   FrameSource ──VideoFrame──▶ [camera, FrameStage] ──▶ RecordingWriter ──▶ VideoEncoder ──▶ file.mp4
//!   (screen, synthetic)          (R4/R5/V1)      (timing, pauses)    (native H.264)
//!                                    ▲ click and key marks ([`input`], R5)
//! ```
//!
//! - [`FrameSource`] is the Recording sources boundary for pictures: [`ScreenFrameSource`] films the
//!   live screen (ScreenCaptureKit on macOS; Windows.Graphics.Capture arrives with W3), and
//!   [`synthetic::SyntheticFrameSource`] films known frames with no screen and no permission.
//! - [`encoder::Encoders`] is the Media boundary for video files: [`encoder::SystemEncoders`] is the
//!   system's own H.264 MP4 encoder (VideoToolbox via AVAssetWriter, Media Foundation). No ffmpeg.
//! - A [`VideoFrame`] carries [`Pixels`]: BGRA rows in memory, or a picture the system already holds
//!   ([`source::NativeFrame`], a `CVPixelBuffer` from the stream), which reaches the encoder without a copy.
//! - [`Recorder`] ties one source to one file; [`writer::RecordingWriter`] owns the timing rules.
//!
//! Nothing here is unsafe; the system calls live in `cornermark-platform`.

pub mod audio;
pub mod camera;
pub mod encoder;
pub mod exclusion;
pub mod gif;
pub mod input;
pub mod mix;
pub mod options;
pub mod pointer;
pub mod recorder;
pub mod rnnoise;
pub mod screen;
pub mod source;
pub mod synthetic;
pub mod track;
pub mod voice;
pub mod writer;

pub use audio::{AudioChunk, AudioSource, AudioUnavailable};
pub use encoder::{AudioEncoder, Encoders, SystemEncoders, VideoEncoder};
pub use options::{FrameFormat, PixelDensity, RecordingOptions};
pub use recorder::{AudioRecording, Recorder, RecordingReport};
pub use screen::{RecordingTarget, ScreenFrameSource};
pub use source::{FrameSource, Pixels, VideoFrame};
pub use track::{AudioTrackReport, TrackKind};

/// Why a recording did not start or finish (Swift `RecordingError`; `Display` = its description).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingError {
    PermissionDenied,
    WindowNotFound(u32),
    DisplayNotFound,
    NoFrames,
    Writer(String),
    Source(String),
}

impl std::fmt::Display for RecordingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordingError::PermissionDenied => f.write_str("permissionDenied"),
            RecordingError::WindowNotFound(id) => write!(f, "windowNotFound({id})"),
            RecordingError::DisplayNotFound => f.write_str("displayNotFound"),
            RecordingError::NoFrames => f.write_str("noFrames"),
            RecordingError::Writer(m) => write!(f, "writer({m})"),
            RecordingError::Source(m) => write!(f, "source({m})"),
        }
    }
}

impl std::error::Error for RecordingError {}
