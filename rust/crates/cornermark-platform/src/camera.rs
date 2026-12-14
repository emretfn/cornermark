//! The system's camera for recordings (Recording sources' system side; Swift `LiveCameraSource`,
//! `CameraAccess`). macOS: an `AVCaptureSession` on the default video device. Windows: the first
//! video capture device through a Media Foundation source reader (W3).
//!
//! [`CameraStream::start`] never asks for access: without it, it fails with
//! [`CameraError::NotPermitted`] and opens nothing. Only [`request_access`] shows the system's
//! prompt, and only the live app calls it, when someone turns the camera on.

use crate::media::BgraFrame;

/// Why the camera did not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameraError {
    NotPermitted,
    NoDevice,
    Failed(String),
}

/// Hears each picture with its time on the host clock ([`host_clock_ns`]), on the camera's queue.
pub type OnPicture = Box<dyn Fn(BgraFrame, i64) + Send + Sync>;

/// The default camera, delivering `width` × `height` BGRA pictures until [`CameraStream::stop`].
pub struct CameraStream(super::os::camera::Stream);

impl CameraStream {
    pub fn start(width: u32, height: u32, on_picture: OnPicture) -> Result<CameraStream, CameraError> {
        super::os::camera::Stream::start(width, height, on_picture).map(CameraStream)
    }

    /// After it returns, no picture reaches `on_picture`.
    pub fn stop(self) {
        self.0.stop();
    }

    /// Camera sessions opened by this process (Swift `LiveCameraSource.sessionsOpened`), for the log.
    pub fn sessions_opened() -> u32 {
        super::os::camera::sessions_opened()
    }
}

/// Shows the system's camera prompt; `done(granted)` may run on any thread.
pub fn request_access(done: Box<dyn FnOnce(bool) + Send>) {
    super::os::camera::request_access(done);
}

/// Prompts shown by this process (Swift `CameraAccess.requests`), for the log.
pub fn requests() -> u32 {
    super::os::camera::requests()
}

/// Nanoseconds on the clock live screen frames are stamped with (macOS: the host time clock,
/// `CMClockGetHostTimeClock`; Windows: the performance counter).
pub fn host_clock_ns() -> i64 {
    super::os::camera::host_clock_ns()
}
