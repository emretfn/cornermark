//! The Mac's camera (Swift `LiveCameraSource`, `CameraAccess`): an `AVCaptureSession` on the
//! default video device, with a video data output delivering BGRA pictures of a fixed size on a
//! serial queue of this module. It never asks for access: `start` reads the answer first and opens
//! nothing without it. Only `request_access` shows the prompt.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::{CMClock, CMSampleBuffer, CMSyncConvertTime, CMTime};
use objc2_core_video::kCVPixelFormatType_32BGRA;
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use super::media::Native;
use crate::camera::{CameraError, OnPicture};

static SESSIONS: AtomicU32 = AtomicU32::new(0);
static REQUESTS: AtomicU32 = AtomicU32::new(0);

pub fn sessions_opened() -> u32 {
    SESSIONS.load(Ordering::SeqCst)
}

pub fn requests() -> u32 {
    REQUESTS.load(Ordering::SeqCst)
}

pub fn request_access(done: Box<dyn FnOnce(bool) + Send>) {
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    let done = Mutex::new(Some(done));
    let block = RcBlock::new(move |granted: Bool| {
        if let Some(done) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            done(granted.as_bool());
        }
    });
    // SAFETY: an immutable framework constant and a block AVFoundation copies and calls once.
    unsafe {
        if let Some(video) = AVMediaTypeVideo {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &block);
        }
    }
}

pub fn host_clock_ns() -> i64 {
    // SAFETY: the host time clock is a process-wide singleton.
    nanos(unsafe { CMClock::host_time_clock().time() })
}

fn nanos(t: CMTime) -> i64 {
    if t.timescale <= 0 {
        return 0;
    }
    (i128::from(t.value) * 1_000_000_000 / i128::from(t.timescale)) as i64
}

pub struct Ivars {
    on_picture: Mutex<Option<OnPicture>>,
    clock: Mutex<Option<Retained<CMClock>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; `CameraOutput` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Ivars]
    struct CameraOutput;

    unsafe impl NSObjectProtocol for CameraOutput {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for CameraOutput {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            let guard = self.ivars().on_picture.lock().unwrap_or_else(|e| e.into_inner());
            let Some(on_picture) = guard.as_ref() else { return };
            // SAFETY: reads of a valid sample buffer delivered on this queue; the session's clock
            // and the host clock are CoreMedia clocks.
            unsafe {
                if !sample.is_valid() {
                    return;
                }
                let Some(pixels) = sample.image_buffer() else { return };
                let pts = sample.presentation_time_stamp();
                let host = CMClock::host_time_clock();
                let time = match self.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    Some(clock) => CMSyncConvertTime(pts, clock, &host),
                    None => pts,
                };
                on_picture(Native::new(pixels).to_bgra(), nanos(time));
            }
        }
    }
);

impl CameraOutput {
    fn new(on_picture: OnPicture) -> Retained<CameraOutput> {
        let this = CameraOutput::alloc().set_ivars(Ivars { on_picture: Mutex::new(Some(on_picture)), clock: Mutex::new(None) });
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Stream {
    session: Retained<AVCaptureSession>,
    output: Retained<CameraOutput>,
    queue: DispatchRetained<DispatchQueue>,
}

// SAFETY: AVCaptureSession may be started and stopped from any thread (Swift does both off the
// main thread); the delegate's state is behind mutexes.
unsafe impl Send for Stream {}

impl Stream {
    pub fn start(width: u32, height: u32, on_picture: OnPicture) -> Result<Stream, CameraError> {
        if super::camera_access() != crate::DeviceAccess::Allowed {
            return Err(CameraError::NotPermitted);
        }
        // SAFETY: AVFoundation calls with objects made here; the delegate outlives the session
        // (both kept in `Stream`), and its queue is serial.
        unsafe {
            let video = AVMediaTypeVideo.ok_or(CameraError::NoDevice)?;
            let device = AVCaptureDevice::defaultDeviceWithMediaType(video).ok_or(CameraError::NoDevice)?;
            let session = AVCaptureSession::new();
            let output = AVCaptureVideoDataOutput::new();
            // A fixed size keeps the camera's pictures steady whichever camera is used.
            let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            let (w, h) = (NSNumber::new_u32(width), NSNumber::new_u32(height));
            let (fk, wk, hk) = (NSString::from_str("PixelFormatType"), NSString::from_str("Width"), NSString::from_str("Height"));
            let keys: [&NSString; 3] = [&fk, &wk, &hk];
            let values: [&AnyObject; 3] = [&format, &w, &h];
            output.setVideoSettings(Some(&NSDictionary::from_slices(&keys, &values)));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
                .map_err(|e| CameraError::Failed(e.localizedDescription().to_string()))?;
            if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                return Err(CameraError::Failed("the camera cannot be used".into()));
            }
            session.addInput(&input);
            session.addOutput(&output);
            let delegate = CameraOutput::new(on_picture);
            let queue = DispatchQueue::new("cornermark.camera", None);
            output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
            *delegate.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()) = session.synchronizationClock();
            SESSIONS.fetch_add(1, Ordering::SeqCst);
            session.startRunning();
            Ok(Stream { session, output: delegate, queue })
        }
    }

    pub fn stop(self) {
        // SAFETY: stopping a session this module started; the barrier waits for a delegate call
        // under way, after which no picture is delivered.
        unsafe { self.session.stopRunning() };
        self.output.ivars().on_picture.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.queue.exec_sync(|| {});
    }
}
