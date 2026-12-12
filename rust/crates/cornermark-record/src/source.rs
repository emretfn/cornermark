//! The frame-source side of the pipeline seam (Swift `FrameSource`, `StreamLink`).

use std::sync::{Arc, Mutex};

use cornermark_core::geometry::Rect;
pub use cornermark_platform::media::{BgraFrame, NativeFrame, Pixels};

use crate::RecordingError;
use crate::options::FrameFormat;

/// One finished picture. `time_ns` is on the source's own clock, so only differences mean anything.
#[derive(Clone, Debug)]
pub struct VideoFrame {
    pub pixels: Pixels,
    pub time_ns: i64,
}

/// Where a source hands its frames. Called on a thread of the source's choosing.
pub type FrameSink = Arc<dyn Fn(VideoFrame) + Send + Sync>;
/// Called once when a source ends by itself (the window closed, the stream failed).
pub type FailureSink = Arc<dyn Fn(RecordingError) + Send + Sync>;

/// Where recorded pictures come from: the live screen, or a synthetic scene in tests.
///
/// Contract, for every implementation:
/// - `prepare` decides the [`FrameFormat`] and [`FrameSource::point_area`]; nothing is delivered before `start`.
/// - `start` hands frames to `deliver` until `stop`. A scripted source may deliver all of them inside `start`.
/// - Frames have the prepared size; their times increase.
/// - After `stop` returns, no frame reaches `deliver` (use [`Link`] to keep that promise).
pub trait FrameSource: Send {
    /// True when pictures arrive at the pace of the screen and cannot wait; false when the source
    /// can be held back until the encoder keeps up.
    fn delivers_in_real_time(&self) -> bool;
    fn prepare(&mut self) -> Result<FrameFormat, RecordingError>;
    /// What the pictures show, in global points (y up). Valid after `prepare`.
    fn point_area(&self) -> Rect;
    fn start(&mut self, deliver: FrameSink, failed: FailureSink) -> Result<(), RecordingError>;
    fn stop(&mut self);
    /// What the computer plays, recorded alongside these pictures where this source can (Swift
    /// `StreamFrameSource.systemAudio`). Asking, before `start`, turns it on. `None` by default.
    fn system_audio(&mut self) -> Option<Box<dyn crate::audio::AudioSource>> {
        None
    }
}

/// What a live source shares between the thread its frames arrive on and the one that stops it
/// (Swift `StreamLink`): `send` delivers with the lock held, so after `close` returns no frame
/// reaches the recorder. The recorder's sink must not call `close`.
pub struct Link<S> {
    inner: Mutex<(Option<FrameSink>, Option<S>)>,
}

impl<S> Default for Link<S> {
    fn default() -> Link<S> {
        Link { inner: Mutex::new((None, None)) }
    }
}

impl<S> Link<S> {
    fn lock(&self) -> std::sync::MutexGuard<'_, (Option<FrameSink>, Option<S>)> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn open(&self, deliver: FrameSink) {
        self.lock().0 = Some(deliver);
    }

    /// Remembers the running stream; `close` and `fail` hand it back once between them.
    pub fn attach(&self, stream: S) {
        self.lock().1 = Some(stream);
    }

    pub fn send(&self, frame: VideoFrame) {
        let guard = self.lock();
        if let Some(deliver) = &guard.0 {
            deliver(frame);
        }
    }

    /// Ends the hand-off for good; returns the stream if it still ran.
    pub fn close(&self) -> Option<S> {
        let mut guard = self.lock();
        guard.0 = None;
        guard.1.take()
    }

    /// The stream ended by itself; returns it if it still ran, so the failure is reported once.
    pub fn fail(&self) -> Option<S> {
        self.lock().1.take()
    }
}
