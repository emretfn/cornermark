//! A live `SCStream` for recordings (Swift `StreamFrameSource`). The caller has read
//! `CGPreflightScreenCaptureAccess` first (never prompts) and does not come here without it.
//!
//! Frames arrive on a serial dispatch queue of this module. Each complete one goes to `on_frame`
//! as the stream's own `CVPixelBuffer` (no copy) with its host-clock time; nothing Objective-C is
//! kept by the caller beyond that retained buffer.

use std::sync::Mutex;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, Message, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCRunningApplication, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamFrameInfoStatus,
    SCStreamOutput, SCStreamOutputType, SCWindow,
};

use super::media::Native;
use super::screen::{BGRA, Handover, Reply, appkit, error, main_height, reply, send, wait, with_content};
use crate::media::{NativeFrame, Pixels};
use crate::screen::ScreenError;
use crate::stream::{App, Filter, OnAudio, OnFrame, OnStop, StreamConfig, StreamTarget, Window, WindowGeometry};

/// `SCFrameStatusComplete`.
const COMPLETE: isize = 0;

pub fn content() -> Result<(Vec<App>, Vec<Window>), ScreenError> {
    let (reply, rx) = reply();
    with_content(false, reply, |content, reply| {
        // SAFETY: property reads of ScreenCaptureKit's snapshot.
        let lists = unsafe {
            let apps = content
                .applications()
                .iter()
                .map(|a| App { pid: a.processID(), bundle_id: a.bundleIdentifier().to_string() })
                .collect::<Vec<_>>();
            let windows = content
                .windows()
                .iter()
                .filter_map(|w| {
                    w.owningApplication().map(|a| Window { id: w.windowID(), owner_pid: a.processID(), layer: w.windowLayer() as i64 })
                })
                .collect::<Vec<_>>();
            (apps, windows)
        };
        send(reply, Ok(lists));
    });
    wait(rx)
}

fn shareable() -> Result<Retained<SCShareableContent>, ScreenError> {
    let (found, rx) = reply::<Handover<Retained<SCShareableContent>>>();
    with_content(false, found, |content, reply| send(reply, Ok(Handover(content.retain()))));
    wait(rx).map(|h| h.0)
}

fn window(content: &SCShareableContent, id: u32) -> Option<Retained<SCWindow>> {
    // SAFETY: property reads.
    unsafe { content.windows().iter().find(|w| w.windowID() == id) }
}

pub fn window_geometry(id: u32) -> Result<WindowGeometry, ScreenError> {
    let content = shareable()?;
    let w = window(&content, id).ok_or_else(|| ScreenError::Other(format!("window {id} not found")))?;
    // SAFETY: a filter made from a window ScreenCaptureKit listed; property reads.
    unsafe {
        let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &w);
        Ok(WindowGeometry { frame: appkit(w.frame(), main_height()), scale: f64::from(filter.pointPixelScale()) })
    }
}

/// The display filter for `plan` built from `content`'s own objects (Swift `StreamFrameSource.filter`).
fn display_filter(content: &SCShareableContent, display: u32, filter: &Filter) -> Result<Retained<SCContentFilter>, ScreenError> {
    // SAFETY: property reads and a filter built from this content's objects.
    unsafe {
        let d = content.displays().iter().find(|d| d.displayID() == display).ok_or(ScreenError::NoDisplay)?;
        let apps: Vec<Retained<SCRunningApplication>> =
            content.applications().iter().filter(|a| filter.excluded_pids.contains(&a.processID())).collect();
        let excepted: Vec<Retained<SCWindow>> =
            content.windows().iter().filter(|w| filter.excepted_windows.contains(&w.windowID())).collect();
        Ok(SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            &d,
            &NSArray::from_retained_slice(&apps),
            &NSArray::from_retained_slice(&excepted),
        ))
    }
}

pub struct Ivars {
    on_frame: OnFrame,
    on_audio: Option<OnAudio>,
    on_stop: OnStop,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; `StreamOutput` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Ivars]
    struct StreamOutput;

    unsafe impl NSObjectProtocol for StreamOutput {}

    unsafe impl SCStreamOutput for StreamOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Audio {
                // SAFETY: a valid sample buffer stamped on the host clock (Swift `StreamAudio.receive`).
                if let (Some(on_audio), Some(packet)) = (self.ivars().on_audio.as_ref(), unsafe { super::audio::packet(sample, None) }) {
                    on_audio(packet);
                }
                return;
            }
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // SAFETY: reads of a valid sample buffer; the attachments array, when present, holds
            // dictionaries (toll-free bridged to NSDictionary).
            unsafe {
                if !sample.is_valid() || !complete(sample) {
                    return;
                }
                let Some(pixels) = sample.image_buffer() else { return };
                let t = sample.presentation_time_stamp();
                (self.ivars().on_frame)(Pixels::Native(NativeFrame(Native::new(pixels))), nanos(t));
            }
        }
    }

    unsafe impl SCStreamDelegate for StreamOutput {
        #[unsafe(method(stream:didStopWithError:))]
        fn stream_did_stop(&self, _stream: &SCStream, error: &NSError) {
            (self.ivars().on_stop)(error.localizedDescription().to_string());
        }
    }
);

impl StreamOutput {
    fn new(on_frame: OnFrame, on_audio: Option<OnAudio>, on_stop: OnStop) -> Retained<StreamOutput> {
        let this = StreamOutput::alloc().set_ivars(Ivars { on_frame, on_audio, on_stop });
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

fn nanos(t: CMTime) -> i64 {
    if t.timescale <= 0 {
        return 0;
    }
    (i128::from(t.value) * 1_000_000_000 / i128::from(t.timescale)) as i64
}

/// Whether the frame's status attachment says complete (idle and blank frames are not).
unsafe fn complete(sample: &CMSampleBuffer) -> bool {
    // SAFETY: (caller) a valid sample buffer.
    unsafe {
        let Some(array) = sample.sample_attachments_array(false) else { return false };
        let array: &NSArray<NSDictionary<NSString, NSNumber>> = &*(&*array as *const _ as *const NSArray<NSDictionary<NSString, NSNumber>>);
        let Some(info) = array.firstObject() else { return false };
        info.objectForKey(SCStreamFrameInfoStatus).is_some_and(|n| n.integerValue() == COMPLETE)
    }
}

/// Waits for a ScreenCaptureKit completion handler that reports only an error.
type Completion = (RcBlock<dyn Fn(*mut NSError)>, std::sync::mpsc::Receiver<Result<(), ScreenError>>);

fn completion() -> Completion {
    let (reply, rx): (Reply<()>, _) = reply();
    let block = RcBlock::new(move |e: *mut NSError| send(&reply, if e.is_null() { Ok(()) } else { Err(error(e)) }));
    (block, rx)
}

pub struct Stream {
    stream: Retained<SCStream>,
    _output: Retained<StreamOutput>,
    _queue: DispatchRetained<DispatchQueue>,
    _audio_queue: Option<DispatchRetained<DispatchQueue>>,
    display: Option<u32>,
    stopped: Mutex<bool>,
}

// SAFETY: SCStream is used from any thread in Swift (start, update and stop from tasks); here
// every call goes through `&self` with `stopped` serializing stop. The output object's ivars are
// Send + Sync closures.
unsafe impl Send for Stream {}
// SAFETY: as above.
unsafe impl Sync for Stream {}

impl Stream {
    pub fn start(
        target: StreamTarget,
        c: StreamConfig,
        filter: &Filter,
        on_frame: OnFrame,
        on_stop: OnStop,
    ) -> Result<Stream, ScreenError> {
        Self::start_with_audio(target, c, filter, on_frame, None, on_stop)
    }

    pub fn start_with_audio(
        target: StreamTarget,
        c: StreamConfig,
        filter: &Filter,
        on_frame: OnFrame,
        on_audio: Option<OnAudio>,
        on_stop: OnStop,
    ) -> Result<Stream, ScreenError> {
        let content = shareable()?;
        // SAFETY: ScreenCaptureKit calls with objects it handed out and a fresh configuration.
        unsafe {
            let config = SCStreamConfiguration::new();
            config.setWidth(c.width as usize);
            config.setHeight(c.height as usize);
            config.setShowsCursor(c.shows_cursor);
            config.setPixelFormat(BGRA);
            config.setColorSpaceName(objc2_core_graphics::kCGColorSpaceSRGB);
            // The stream spaces frames about a millisecond wider than asked: 8% headroom keeps 60 fps (Swift).
            config.setMinimumFrameInterval(CMTime::new((0.92 / f64::from(c.fps.max(1)) * 60_000.0).round() as i64, 60_000));
            config.setQueueDepth(6);
            let audio = on_audio.is_some();
            if audio {
                // What the Mac plays, leaving out Cornermark's own sounds (Swift).
                config.setCapturesAudio(true);
                config.setExcludesCurrentProcessAudio(true);
                config.setSampleRate(48_000);
                config.setChannelCount(2);
            }
            let (scfilter, display) = match target {
                StreamTarget::Window(id) => {
                    let w = window(&content, id).ok_or_else(|| ScreenError::Other(format!("window {id} not found")))?;
                    (SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &w), None)
                }
                StreamTarget::Display { id, source_rect } => {
                    if let Some([x, y, w, h]) = source_rect {
                        config.setSourceRect(CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)));
                    }
                    (display_filter(&content, id, filter)?, Some(id))
                }
            };
            let output = StreamOutput::new(on_frame, on_audio, on_stop);
            let delegate: &ProtocolObject<dyn SCStreamDelegate> = ProtocolObject::from_ref(&*output);
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &scfilter, &config, Some(delegate));
            let queue = DispatchQueue::new("cornermark.stream-frames", None);
            let as_output: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*output);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(as_output, SCStreamOutputType::Screen, Some(&queue))
                .map_err(|e| ScreenError::Other(e.localizedDescription().to_string()))?;
            let audio_queue = if audio {
                let queue = DispatchQueue::new("cornermark.stream-audio", None);
                stream
                    .addStreamOutput_type_sampleHandlerQueue_error(as_output, SCStreamOutputType::Audio, Some(&queue))
                    .map_err(|e| ScreenError::Other(e.localizedDescription().to_string()))?;
                Some(queue)
            } else {
                None
            };
            let (done, rx) = completion();
            stream.startCaptureWithCompletionHandler(Some(&done));
            wait(rx)?;
            Ok(Stream { stream, _output: output, _queue: queue, _audio_queue: audio_queue, display, stopped: Mutex::new(false) })
        }
    }

    pub fn update_filter(&self, filter: &Filter) -> Result<(), ScreenError> {
        let Some(display) = self.display else { return Ok(()) };
        let content = shareable()?;
        let scfilter = display_filter(&content, display, filter)?;
        let (done, rx) = completion();
        // SAFETY: a filter made from fresh content for the same display.
        unsafe { self.stream.updateContentFilter_completionHandler(&scfilter, Some(&done)) };
        wait(rx)
    }

    /// Stops capture and waits for ScreenCaptureKit to confirm, so no frame is on its way after.
    pub fn stop(self) {
        self.stop_capture(true);
    }

    fn stop_capture(&self, wait_for_it: bool) {
        let mut stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        if *stopped {
            return;
        }
        *stopped = true;
        let (done, rx) = completion();
        // SAFETY: stopping a stream that was started.
        unsafe { self.stream.stopCaptureWithCompletionHandler(Some(&done)) };
        if wait_for_it {
            let _ = wait(rx);
        }
    }
}

impl Drop for Stream {
    /// Dropped without `stop` (for instance on the stream's own queue after it failed): ask it to stop, without waiting.
    fn drop(&mut self) {
        self.stop_capture(false);
    }
}
