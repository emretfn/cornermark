//! H.264 MP4 through Media Foundation: the sink writer encodes (with a hardware encoder when the
//! system has one, else Microsoft's software encoder, as on the GPU-less CI runner) and the source
//! reader decodes. No ffmpeg. Fragmented files are not written (docs/windows-deviations.md).

use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncMPVDefaultBPictureCount, IMF2DBuffer, IMFAttributes, IMFMediaType, IMFSinkWriter, IMFSinkWriterEx, IMFSourceReaderEx,
    IMFTransform, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MAX_KEYFRAME_SPACING, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION,
    MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MF_PD_DURATION, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MF_XVP_DISABLE_FRC, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFStartup,
    MFT_CATEGORY_VIDEO_DECODER, MFT_CATEGORY_VIDEO_ENCODER, MFT_CATEGORY_VIDEO_PROCESSOR, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709, eAVEncH264VProfile_High,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{HSTRING, Interface};

use crate::media::{BgraFrame, MediaError, Pixels, VideoInfo, VideoSettings};

/// No system-held pictures on Windows yet (Windows.Graphics.Capture frames arrive with W3).
#[derive(Clone)]
pub enum Native {}

impl Native {
    pub fn size(&self) -> (u32, u32) {
        match *self {}
    }
    pub fn to_bgra(&self) -> BgraFrame {
        match *self {}
    }
}

fn failed(what: &str, e: windows::core::Error) -> MediaError {
    MediaError::Failed(format!("{what}: {e}"))
}

/// COM on this thread (multithreaded) and Media Foundation for the process.
pub(super) fn start() -> Result<(), MediaError> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    // SAFETY: CoInitializeEx may be called on any thread; a thread already in another apartment
    // answers RPC_E_CHANGED_MODE, which is fine for Media Foundation's free-threaded objects.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // SAFETY: MFStartup once per process.
    let started = STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(|e| format!("MFStartup failed: {e}")));
    started.clone().map_err(MediaError::Failed)
}

/// What a transform Media Foundation put in the chain does, for the log.
fn category_name(category: &windows::core::GUID) -> &'static str {
    match *category {
        c if c == MFT_CATEGORY_VIDEO_PROCESSOR => "processor",
        c if c == MFT_CATEGORY_VIDEO_ENCODER => "encoder",
        c if c == MFT_CATEGORY_VIDEO_DECODER => "decoder",
        _ => "other",
    }
}

/// Media Foundation's video processor converts frame rates by default: given pictures at uneven
/// times it repeats and drops pictures to fill a constant rate, which puts the same picture in
/// several frames, fills a gap the source left, and shifts every frame. A recording keeps the
/// source's own times (as AVFoundation does), so frame rate conversion is turned off in every
/// processor of the chain. Returns what the chain holds, for the log.
fn keep_source_times(transforms: impl Fn(u32) -> Option<(windows::core::GUID, IMFTransform)>) -> Vec<&'static str> {
    let mut chain = Vec::new();
    for index in 0..16 {
        let Some((category, transform)) = transforms(index) else { break };
        if category == MFT_CATEGORY_VIDEO_PROCESSOR {
            // SAFETY: a live transform's own attribute store.
            let _ = unsafe { transform.GetAttributes().and_then(|a| a.SetUINT32(&MF_XVP_DISABLE_FRC, 1)) };
        }
        chain.push(category_name(&category));
    }
    chain
}

fn pack(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

/// The attributes both media types share.
unsafe fn video_type(subtype: &windows::core::GUID, s: &VideoSettings) -> windows::core::Result<IMFMediaType> {
    // SAFETY: (caller) Media Foundation started; plain attribute writes.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(s.width, s.height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(s.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        Ok(t)
    }
}

pub struct Writer {
    writer: IMFSinkWriter,
    stream: u32,
    path: std::path::PathBuf,
    settings: VideoSettings,
    wrote: bool,
}

// SAFETY: the sink writer is free-threaded; `Mp4Writer` uses it from one thread at a time.
unsafe impl Send for Writer {}

impl Writer {
    pub fn create(path: &Path, s: &VideoSettings) -> Result<Writer, MediaError> {
        start()?;
        let _ = std::fs::remove_file(path);
        // SAFETY: Media Foundation calls with valid interfaces and attribute keys.
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 1).map_err(|e| failed("MFCreateAttributes", e))?;
            let attributes = attributes.ok_or(MediaError::Unsupported)?;
            // A hardware encoder when there is one; Media Foundation falls back to its software encoder.
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(|e| failed("attributes", e))?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attributes)
                .map_err(|e| failed("MFCreateSinkWriterFromURL", e))?;
            let out = video_type(&MFVideoFormat_H264, s).map_err(|e| failed("output type", e))?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, s.bit_rate.min(u64::from(u32::MAX)) as u32).map_err(|e| failed("bit rate", e))?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).map_err(|e| failed("profile", e))?;
            let _ = out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, s.fps * 2);
            let _ = out.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32);
            let _ = out.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32);
            let _ = out.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32);
            let stream = writer.AddStream(&out).map_err(|e| failed("AddStream", e))?;
            let input = video_type(&MFVideoFormat_RGB32, s).map_err(|e| failed("input type", e))?;
            // A positive stride: rows top first.
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, s.width * 4).map_err(|e| failed("stride", e))?;
            // No B-frames: every frame is shown when it is decoded, as on macOS (`VideoSettings`).
            let mut encoding: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut encoding, 1).map_err(|e| failed("MFCreateAttributes", e))?;
            let encoding = encoding.ok_or(MediaError::Unsupported)?;
            encoding.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0).map_err(|e| failed("encoding", e))?;
            writer.SetInputMediaType(stream, &input, &encoding).map_err(|e| failed("SetInputMediaType", e))?;
            if let Ok(ex) = writer.cast::<IMFSinkWriterEx>() {
                let chain = keep_source_times(|i| {
                    let (mut category, mut transform) = (windows::core::GUID::zeroed(), None);
                    // Valid out pointers; an index past the chain fails.
                    ex.GetTransformForStream(stream, i, Some(&mut category), &mut transform).ok()?;
                    transform.map(|t| (category, t))
                });
                eprintln!("cornermark: video writer chain {}", chain.join(" > "));
            }
            writer.BeginWriting().map_err(|e| failed("BeginWriting", e))?;
            Ok(Writer { writer, stream, path: path.to_path_buf(), settings: s.clone(), wrote: false })
        }
    }

    /// The sink writer holds back a caller it cannot keep up with, so it always takes the next picture.
    pub fn is_ready(&self) -> bool {
        true
    }

    pub fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), MediaError> {
        let frame = pixels.to_bgra();
        let (w, h) = (self.settings.width as usize, self.settings.height as usize);
        let row = w * 4;
        // SAFETY: the buffer is locked while its `w × h × 4` bytes are written; each copied row
        // lies inside both pictures.
        unsafe {
            let buffer = MFCreateMemoryBuffer((row * h) as u32).map_err(|e| failed("MFCreateMemoryBuffer", e))?;
            let mut data: *mut u8 = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None).map_err(|e| failed("Lock", e))?;
            let copy = row.min(frame.width as usize * 4);
            for y in 0..h.min(frame.height as usize) {
                std::ptr::copy_nonoverlapping(frame.data.as_ptr().add(y * frame.stride), data.add(y * row), copy);
            }
            buffer.Unlock().map_err(|e| failed("Unlock", e))?;
            buffer.SetCurrentLength((row * h) as u32).map_err(|e| failed("SetCurrentLength", e))?;
            let sample = MFCreateSample().map_err(|e| failed("MFCreateSample", e))?;
            sample.AddBuffer(&buffer).map_err(|e| failed("AddBuffer", e))?;
            sample.SetSampleTime(time_ns / 100).map_err(|e| failed("SetSampleTime", e))?;
            sample.SetSampleDuration(10_000_000 / i64::from(self.settings.fps.max(1))).map_err(|e| failed("SetSampleDuration", e))?;
            self.writer.WriteSample(self.stream, &sample).map_err(|e| failed("WriteSample", e))?;
        }
        self.wrote = true;
        Ok(())
    }

    pub fn finish(self, _end_ns: i64) -> Result<(), MediaError> {
        if !self.wrote {
            self.cancel();
            return Err(MediaError::Failed("No frames".into()));
        }
        // SAFETY: finishing a writer that began writing.
        unsafe { self.writer.Finalize() }.map_err(|e| failed("Finalize", e))
    }

    pub fn cancel(self) {
        let path = self.path.clone();
        drop(self);
        let _ = std::fs::remove_file(path);
    }
}

pub fn read_video(path: &Path, limit: Option<usize>, each: &mut dyn FnMut(i64, &BgraFrame)) -> Result<VideoInfo, MediaError> {
    if !path.exists() {
        return Err(MediaError::Failed(format!("{} does not exist", path.display())));
    }
    start()?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: Media Foundation calls; sample buffers are read only while locked, row by row
    // within the pitch Media Foundation reports.
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 1).map_err(|e| failed("MFCreateAttributes", e))?;
        let attributes = attributes.ok_or(MediaError::Unsupported)?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| failed("attributes", e))?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attributes)
            .map_err(|e| failed("MFCreateSourceReaderFromURL", e))?;
        let wanted = MFCreateMediaType().map_err(|e| failed("MFCreateMediaType", e))?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| failed("type", e))?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| failed("type", e))?;
        reader.SetCurrentMediaType(stream, None, &wanted).map_err(|e| failed("SetCurrentMediaType", e))?;
        if let Ok(ex) = reader.cast::<IMFSourceReaderEx>() {
            keep_source_times(|i| {
                let (mut category, mut transform) = (windows::core::GUID::zeroed(), None);
                // Valid out pointers; an index past the chain fails.
                ex.GetTransformForStream(stream, i, Some(&mut category), &mut transform).ok()?;
                transform.map(|t| (category, t))
            });
        }
        let current = reader.GetCurrentMediaType(stream).map_err(|e| failed("GetCurrentMediaType", e))?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| failed("frame size", e))?;
        let (w, h) = ((size >> 32) as u32, size as u32);
        let duration = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .map(|v| v.Anonymous.Anonymous.Anonymous.uhVal as i64 * 100)
            .unwrap_or(0);
        let mut times = Vec::new();
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            reader
                .ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))
                .map_err(|e| failed("ReadSample", e))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer().map_err(|e| failed("ConvertToContiguousBuffer", e))?;
            let mut out = vec![0u8; w as usize * h as usize * 4];
            let row = w as usize * 4;
            if let Ok(two_d) = buffer.cast::<IMF2DBuffer>() {
                let (mut scan0, mut pitch): (*mut u8, i32) = (std::ptr::null_mut(), 0);
                two_d.Lock2D(&mut scan0, &mut pitch).map_err(|e| failed("Lock2D", e))?;
                for y in 0..h as isize {
                    std::ptr::copy_nonoverlapping(scan0.offset(y * pitch as isize), out.as_mut_ptr().add(y as usize * row), row);
                }
                two_d.Unlock2D().map_err(|e| failed("Unlock2D", e))?;
            } else {
                let mut data: *mut u8 = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None).map_err(|e| failed("Lock", e))?;
                let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(row as i32, |s| s as i32);
                let base = if stride < 0 { data.add((h as usize - 1) * row) } else { data };
                for y in 0..h as isize {
                    std::ptr::copy_nonoverlapping(base.offset(y * stride as isize), out.as_mut_ptr().add(y as usize * row), row);
                }
                buffer.Unlock().map_err(|e| failed("Unlock", e))?;
            }
            // RGB32 leaves the fourth byte undefined; pictures are opaque.
            for px in out.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            let ns = time * 100;
            times.push(ns);
            each(ns, &BgraFrame::packed(w, h, out));
            if limit.is_some_and(|n| times.len() >= n) {
                break;
            }
        }
        Ok(VideoInfo { width: w, height: h, frame_times_ns: times, duration_ns: duration })
    }
}
