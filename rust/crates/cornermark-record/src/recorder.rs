//! One recording, from the first frame to the finished file (Swift `Recorder`, video only: the
//! pointer, input, camera and sound tracks join here in R3–R7).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_core::geometry::Rect;

use crate::RecordingError;
use crate::encoder::Encoders;
use crate::options::FrameFormat;
use crate::source::{FailureSink, FrameSink, FrameSource, VideoFrame};
use crate::writer::{RecordingWriter, WriterReport};

/// A finished recording (Swift `RecordingReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingReport {
    pub video: WriterReport,
    /// What the pictures show, in global points.
    pub area: Rect,
}

/// Something to do with every frame before it is written (the compositor, click marks, the
/// camera: R4/R5). It may hand back more than one frame, or none.
pub type FrameStage = Arc<dyn Fn(VideoFrame) -> Vec<VideoFrame> + Send + Sync>;

pub struct Recorder {
    source: Box<dyn FrameSource>,
    encoders: Arc<dyn Encoders>,
    output: PathBuf,
    bits_per_pixel: f64,
    stage: Option<FrameStage>,
    writer: Mutex<Option<Arc<RecordingWriter>>>,
    format: Option<FrameFormat>,
}

impl Recorder {
    pub fn new(source: Box<dyn FrameSource>, encoders: Arc<dyn Encoders>, output: &Path, bits_per_pixel: f64) -> Recorder {
        Recorder {
            source,
            encoders,
            output: output.to_path_buf(),
            bits_per_pixel,
            stage: None,
            writer: Mutex::new(None),
            format: None,
        }
    }

    /// Runs every frame through `stage` before it is written.
    pub fn with_stage(mut self, stage: FrameStage) -> Recorder {
        self.stage = Some(stage);
        self
    }

    pub fn output(&self) -> &Path {
        &self.output
    }

    pub fn format(&self) -> Option<FrameFormat> {
        self.format
    }

    /// What the pictures show, in global points. Valid once `start` returns.
    pub fn point_area(&self) -> Rect {
        self.source.point_area()
    }

    /// The file being written, once `start` returned: its length so far, pause and resume.
    pub fn writer(&self) -> Option<Arc<RecordingWriter>> {
        self.writer.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Decides the frame size and what the pictures show, before `start` (a countdown shows over
    /// the area meanwhile). `start` prepares when this was not called.
    pub fn prepare(&mut self) -> Result<FrameFormat, RecordingError> {
        let format = self.source.prepare()?;
        self.format = Some(format);
        Ok(format)
    }

    /// Prepares the source, opens the file and starts the frames. `failed` hears a source that ends by itself.
    pub fn start(&mut self, failed: FailureSink) -> Result<(), RecordingError> {
        let format = match self.format {
            Some(f) => f,
            None => self.source.prepare()?,
        };
        let writer =
            Arc::new(RecordingWriter::create(self.encoders.as_ref(), &self.output, format, self.source.delivers_in_real_time(), self.bits_per_pixel)?);
        self.format = Some(format);
        *self.writer.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer.clone());
        let stage = self.stage.clone();
        let sink: FrameSink = Arc::new(move |frame: VideoFrame| match &stage {
            Some(stage) => stage(frame).iter().for_each(|f| writer.append(f)),
            None => writer.append(&frame),
        });
        if let Err(e) = self.source.start(sink, failed) {
            if let Some(writer) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
                writer.cancel();
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn pause(&self) {
        if let Some(w) = self.writer() {
            w.pause();
        }
    }

    pub fn resume(&self) {
        if let Some(w) = self.writer() {
            w.resume();
        }
    }

    /// The length of the video so far. A pause does not grow it.
    pub fn seconds(&self) -> f64 {
        self.writer().map_or(0.0, |w| w.seconds())
    }

    /// Stops the source and finishes the file.
    pub fn stop(&mut self) -> Result<RecordingReport, RecordingError> {
        self.source.stop();
        let writer = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or(RecordingError::NoFrames)?;
        let video = writer.finish()?;
        Ok(RecordingReport { video, area: self.source.point_area() })
    }

    /// Ends the recording and deletes its file.
    pub fn cancel(&mut self) {
        self.source.stop();
        if let Some(writer) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            writer.cancel();
        }
    }
}
