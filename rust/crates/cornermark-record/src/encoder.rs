//! The encoder side of the pipeline seam. [`SystemEncoders`] is the Media boundary's native H.264
//! MP4 writer (VideoToolbox through AVAssetWriter on macOS, Media Foundation on Windows).

use std::path::Path;

pub use cornermark_platform::media::VideoSettings;
use cornermark_platform::audio::{AacWriter, AudioSettings};
use cornermark_platform::media::{Mp4Writer, Pixels};

use crate::RecordingError;

/// One video file being encoded. Times are nanoseconds on the video's timeline, first frame at 0.
pub trait VideoEncoder: Send {
    /// Whether another picture is taken now.
    fn is_ready(&self) -> bool;
    fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), String>;
    /// Writes the end of the file; `end_ns` is where the last picture ends.
    fn finish(self: Box<Self>, end_ns: i64) -> Result<(), String>;
    /// Stops and deletes the file.
    fn cancel(self: Box<Self>);
}

/// One sound track being encoded (AAC in M4A). Samples follow on without gaps from time 0.
pub trait AudioEncoder: Send {
    /// Interleaved samples, the track's channels per frame.
    fn append(&mut self, interleaved: &[f32]) -> Result<(), String>;
    fn finish(self: Box<Self>) -> Result<(), String>;
    /// Stops and deletes the file.
    fn cancel(self: Box<Self>);
}

/// Opens encoders. The recorder asks for one per file.
pub trait Encoders: Send + Sync {
    fn open(&self, path: &Path, settings: &VideoSettings) -> Result<Box<dyn VideoEncoder>, RecordingError>;

    /// A sound track's encoder: the system's AAC encoder unless an implementation says otherwise.
    fn open_audio(&self, path: &Path, settings: &AudioSettings) -> Result<Box<dyn AudioEncoder>, RecordingError> {
        AacWriter::create(path, settings)
            .map(|w| Box::new(SystemAudio(w)) as Box<dyn AudioEncoder>)
            .map_err(|e| RecordingError::Writer(e.to_string()))
    }
}

struct SystemAudio(AacWriter);

impl AudioEncoder for SystemAudio {
    fn append(&mut self, interleaved: &[f32]) -> Result<(), String> {
        self.0.append(interleaved).map_err(|e| e.to_string())
    }
    fn finish(self: Box<Self>) -> Result<(), String> {
        self.0.finish().map_err(|e| e.to_string())
    }
    fn cancel(self: Box<Self>) {
        self.0.cancel();
    }
}

/// The system's hardware (or, on a GPU-less Windows runner, software) H.264 encoder.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemEncoders;

struct System(Mp4Writer);

impl VideoEncoder for System {
    fn is_ready(&self) -> bool {
        self.0.is_ready()
    }
    fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), String> {
        self.0.append(pixels, time_ns).map_err(|e| e.to_string())
    }
    fn finish(self: Box<Self>, end_ns: i64) -> Result<(), String> {
        self.0.finish(end_ns).map_err(|e| e.to_string())
    }
    fn cancel(self: Box<Self>) {
        self.0.cancel();
    }
}

impl Encoders for SystemEncoders {
    fn open(&self, path: &Path, settings: &VideoSettings) -> Result<Box<dyn VideoEncoder>, RecordingError> {
        Mp4Writer::create(path, settings)
            .map(|w| Box::new(System(w)) as Box<dyn VideoEncoder>)
            .map_err(|e| RecordingError::Writer(e.to_string()))
    }
}
