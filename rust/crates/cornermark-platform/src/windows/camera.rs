//! The camera on Windows (W3; Swift `LiveCameraSource`'s system side): the first video capture
//! device Media Foundation lists, read through a source reader on a thread of its own.
//!
//! - It never asks: desktop apps have no camera prompt on Windows, so the privacy switches are
//!   read first ([`crate::camera_access`]) and nothing opens without them.
//! - The camera opens in the native format closest to the asked size at 30 fps
//!   ([`pick_camera_format`]); Media Foundation's video processing turns it into RGB32, and a
//!   picture of another size is scaled to fill the asked size, cut evenly from the sides that
//!   stick out ([`fill`]), so a recording always gets the size it asked for, as on macOS.
//! - Times: the device's own time stamp (`MFSampleExtension_DeviceTimestamp`, performance counter
//!   ticks of 100 ns), the clock screen frames and sound use; else the time the picture arrived.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use ::windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaSource, IMFSourceReader, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video, MFSampleExtension_DeviceTimestamp, MFVideoFormat_RGB32,
};
use ::windows::Win32::System::Com::CoTaskMemFree;

use super::media::{sample_bgra, start};
use crate::camera::{CameraError, OnPicture};
use crate::windows_record::{CameraFormat, fill, pick_camera_format};

static SESSIONS: AtomicU32 = AtomicU32::new(0);

pub fn sessions_opened() -> u32 {
    SESSIONS.load(Ordering::SeqCst)
}

/// Desktop apps have no camera prompt: the privacy switches answer.
pub fn request_access(done: Box<dyn FnOnce(bool) + Send>) {
    done(crate::camera_access() == crate::DeviceAccess::Allowed);
}

/// No prompt is ever shown on Windows.
pub fn requests() -> u32 {
    0
}

/// The performance counter in nanoseconds: the clock screen frames and sound are stamped with.
pub fn host_clock_ns() -> i64 {
    super::audio::host_clock_ns()
}

fn failed(what: &str, e: ::windows::core::Error) -> CameraError {
    CameraError::Failed(format!("{what}: {e}"))
}

/// The first video capture device, activated.
unsafe fn first_camera() -> Result<IMFMediaSource, CameraError> {
    // SAFETY: (caller) Media Foundation started; the activation array is freed after the first
    // entry is used, every entry released.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1).map_err(|e| failed("MFCreateAttributes", e))?;
        let attributes = attributes.ok_or(CameraError::NoDevice)?;
        attributes
            .SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)
            .map_err(|e| failed("attributes", e))?;
        let (mut list, mut count): (*mut Option<IMFActivate>, u32) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&attributes, &mut list, &mut count).map_err(|e| failed("MFEnumDeviceSources", e))?;
        if list.is_null() {
            return Err(CameraError::NoDevice);
        }
        let entries = std::slice::from_raw_parts_mut(list, count as usize);
        let source = entries.first().and_then(|a| a.as_ref()).map(|a| a.ActivateObject::<IMFMediaSource>());
        for entry in entries.iter_mut() {
            entry.take();
        }
        CoTaskMemFree(Some(list as *const _));
        match source {
            None => Err(CameraError::NoDevice),
            Some(source) => source.map_err(|e| failed("the camera could not start", e)),
        }
    }
}

/// The reader's native formats, as (index, format).
unsafe fn formats(reader: &IMFSourceReader, stream: u32) -> Vec<(u32, CameraFormat)> {
    let mut out = Vec::new();
    // SAFETY: (caller) a live reader; reads of the media types it lists.
    unsafe {
        for i in 0.. {
            let Ok(t) = reader.GetNativeMediaType(stream, i) else { break };
            let Ok(size) = t.GetUINT64(&MF_MT_FRAME_SIZE) else { continue };
            let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            let fps = if rate as u32 == 0 { 0.0 } else { f64::from((rate >> 32) as u32) / f64::from(rate as u32) };
            out.push((i, CameraFormat { width: (size >> 32) as u32, height: size as u32, fps }));
        }
    }
    out
}

/// A source reader on `source` handing over RGB32 pictures, in the native format closest to
/// `want`, and the pictures' size.
unsafe fn reader_for(source: &IMFMediaSource, stream: u32, want: (u32, u32)) -> Result<(IMFSourceReader, (u32, u32)), CameraError> {
    // SAFETY: (caller) Media Foundation started and `source` activated.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1).map_err(|e| failed("MFCreateAttributes", e))?;
        let attributes = attributes.ok_or(CameraError::NoDevice)?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| failed("attributes", e))?;
        let reader =
            MFCreateSourceReaderFromMediaSource(source, &attributes).map_err(|e| failed("MFCreateSourceReaderFromMediaSource", e))?;
        let listed = formats(&reader, stream);
        let only: Vec<CameraFormat> = listed.iter().map(|(_, f)| *f).collect();
        if let Some(pick) = pick_camera_format(&only, want)
            && let Ok(native) = reader.GetNativeMediaType(stream, listed[pick].0)
        {
            let _ = reader.SetCurrentMediaType(stream, None, &native);
        }
        let rgb = MFCreateMediaType().map_err(|e| failed("MFCreateMediaType", e))?;
        rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| failed("type", e))?;
        rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| failed("type", e))?;
        reader.SetCurrentMediaType(stream, None, &rgb).map_err(|e| failed("the camera's pictures cannot be read", e))?;
        let current = reader.GetCurrentMediaType(stream).map_err(|e| failed("GetCurrentMediaType", e))?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| failed("frame size", e))?;
        Ok((reader, ((size >> 32) as u32, size as u32)))
    }
}

struct Reader(IMFSourceReader, IMFMediaSource);
// SAFETY: Media Foundation's source reader and device source are free-threaded; the reader is
// used by the camera thread alone, then shut down after that thread ends.
unsafe impl Send for Reader {}

pub struct Stream {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Stream {
    pub fn start(width: u32, height: u32, on_picture: OnPicture) -> Result<Stream, CameraError> {
        if crate::camera_access() != crate::DeviceAccess::Allowed {
            return Err(CameraError::NotPermitted);
        }
        start().map_err(|e| CameraError::Failed(e.to_string()))?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        // SAFETY: Media Foundation calls on objects made here.
        // SAFETY: Media Foundation calls on objects made here; a camera that fails to set up is
        // shut down again, so it does not stay on.
        let (reader, size) = unsafe {
            let source = first_camera()?;
            match reader_for(&source, stream, (width, height)) {
                Ok((reader, size)) => (Reader(reader, source), size),
                Err(e) => {
                    let _ = source.Shutdown();
                    return Err(e);
                }
            }
        };
        SESSIONS.fetch_add(1, Ordering::SeqCst);
        let running = Arc::new(AtomicBool::new(true));
        let alive = running.clone();
        let thread = std::thread::spawn(move || {
            let whole = reader;
            let (reader, source) = (whole.0, whole.1);
            let _ = start();
            while alive.load(Ordering::SeqCst) {
                let (mut flags, mut sample) = (0u32, None);
                // SAFETY: a live reader read by this thread alone; the sample's pixels are
                // copied out while locked.
                let read = unsafe { reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)) };
                if read.is_err() || flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                    eprintln!("cornermark: the camera stopped: {read:?}");
                    break;
                }
                let Some(sample) = sample else { continue };
                if !alive.load(Ordering::SeqCst) {
                    break;
                }
                // SAFETY: plain attribute read and a locked copy of the sample's pixels.
                let (stamp, pixels) =
                    unsafe { (sample.GetUINT64(&MFSampleExtension_DeviceTimestamp).ok(), sample_bgra(&sample, size.0, size.1, None)) };
                let Ok(pixels) = pixels else { continue };
                let time = stamp.map_or_else(host_clock_ns, |ticks| ticks as i64 * 100);
                let picture = if (pixels.width, pixels.height) == (width, height) { pixels } else { fill(&pixels, width, height) };
                on_picture(picture, time);
            }
            // SAFETY: the reader is no longer read; shutting the device source down frees the camera.
            unsafe {
                drop(reader);
                let _ = source.Shutdown();
            }
        });
        Ok(Stream { running, thread: Some(thread) })
    }

    /// Waits for the picture being read (at most one frame time); none follows.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.halt();
    }
}
