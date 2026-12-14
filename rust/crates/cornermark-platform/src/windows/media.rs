//! H.264 MP4 through Media Foundation: the sink writer encodes (with a hardware encoder when the
//! system has one, else Microsoft's software encoder, as on the GPU-less CI runner) and the source
//! reader decodes. No ffmpeg.
//!
//! - Frames the screen stream holds on the GPU ([`Native`], W3) reach the encoder as DXGI surfaces
//!   through a device manager on the recording device, so they never come back to memory; BGRA
//!   in memory is copied into a media buffer as before.
//! - A recording asks for fragments (`fragment_seconds`): the file is written as fragmented MP4
//!   (`MFTranscodeContainerType_FMPEG4`) with a key frame that often, so a recording cut off by a
//!   crash keeps every whole fragment (`super::audio::remux` rewrites them into a plain file).
//!   When the finished file reports no duration, it is rewritten as a plain MP4 at once, so every
//!   later reader sees what it sees on macOS. Where the fragmented sink is missing, a plain file
//!   is written (docs/windows-deviations.md).

use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncMPVDefaultBPictureCount, IMF2DBuffer, IMFAttributes, IMFDXGIDeviceManager, IMFMediaType, IMFSample, IMFSinkWriter,
    IMFSinkWriterEx, IMFSourceReaderEx, IMFTransform, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MAX_KEYFRAME_SPACING, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MF_PD_DURATION, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SINK_WRITER_D3D_MANAGER, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READER_MEDIASOURCE, MF_SOURCE_READERF_ENDOFSTREAM, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION, MF_XVP_DISABLE_FRC,
    MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFStartup, MFT_CATEGORY_VIDEO_DECODER,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_CATEGORY_VIDEO_PROCESSOR, MFTranscodeContainerType_FMPEG4, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709, eAVEncH264VProfile_High,
};
use windows::Win32::Media::MediaFoundation::{
    MF_MT_GEOMETRIC_APERTURE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255, MFVideoFormat_NV12,
    MFVideoTransferMatrix_BT601,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{HSTRING, Interface};

pub use super::gpu::Native;
use crate::media::{BgraFrame, MediaError, Pixels, VideoInfo, VideoSettings};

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

/// How a decoded NV12 picture lies in its buffer and how its colours read: the decoder rounds
/// the size up to whole macroblocks (1000 × 562 → 1008 × 576) and says which part is the picture.
#[derive(Clone, Copy, Debug)]
struct Nv12 {
    /// The picture inside the decoded frame: x, y, width, height.
    crop: (u32, u32, u32, u32),
    /// The decoded frame's own width and height.
    frame: (u32, u32),
    bt601: bool,
    full_range: bool,
}

impl Nv12 {
    unsafe fn of(t: &IMFMediaType) -> windows::core::Result<Nv12> {
        // SAFETY: (caller) a live media type; plain attribute reads.
        unsafe {
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let frame = ((size >> 32) as u32, size as u32);
            // MFVideoArea: OffsetX {fract u16, value i16}, OffsetY {…}, Area {cx i32, cy i32}.
            let area = |key: &windows::core::GUID| -> Option<(u32, u32, u32, u32)> {
                let mut blob = [0u8; 16];
                t.GetBlob(key, &mut blob, None).ok()?;
                let x = i16::from_le_bytes([blob[2], blob[3]]).max(0) as u32;
                let y = i16::from_le_bytes([blob[6], blob[7]]).max(0) as u32;
                let w = i32::from_le_bytes(blob[8..12].try_into().ok()?).max(0) as u32;
                let h = i32::from_le_bytes(blob[12..16].try_into().ok()?).max(0) as u32;
                (w > 0 && h > 0 && x + w <= frame.0 && y + h <= frame.1).then_some((x, y, w, h))
            };
            let crop =
                area(&MF_MT_MINIMUM_DISPLAY_APERTURE).or_else(|| area(&MF_MT_GEOMETRIC_APERTURE)).unwrap_or((0, 0, frame.0, frame.1));
            let matrix = t.GetUINT32(&MF_MT_YUV_MATRIX).ok();
            // Media Foundation's rule where a stream names no matrix: BT.601 below HD, else BT.709.
            let bt601 = matrix.map_or(crop.3 < 720, |m| m == MFVideoTransferMatrix_BT601.0 as u32);
            let full_range = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).ok() == Some(MFNominalRange_0_255.0 as u32);
            Ok(Nv12 { crop, frame, bt601, full_range })
        }
    }

    /// The picture as packed opaque BGRA, read at the buffer's own row pitch.
    unsafe fn bgra(&self, sample: &IMFSample) -> Result<BgraFrame, MediaError> {
        let (cx, cy, w, h) = self.crop;
        let mut out = vec![255u8; w as usize * h as usize * 4];
        // SAFETY: (caller) a decoded NV12 sample; the planes are read only while locked, inside
        // the length the buffer reports.
        unsafe {
            let own = if sample.GetBufferCount().is_ok_and(|n| n == 1) { sample.GetBufferByIndex(0).ok() } else { None };
            let buffer = match own {
                Some(b) => b,
                None => sample.ConvertToContiguousBuffer().map_err(|e| failed("ConvertToContiguousBuffer", e))?,
            };
            let two_d = buffer.cast::<IMF2DBuffer>().ok();
            let (base, pitch, length) = match &two_d {
                Some(b) => {
                    let (mut scan0, mut pitch): (*mut u8, i32) = (std::ptr::null_mut(), 0);
                    b.Lock2D(&mut scan0, &mut pitch).map_err(|e| failed("Lock2D", e))?;
                    let pitch = pitch.unsigned_abs() as usize;
                    // The planes as laid out at this pitch: the decoder's frame height rounded up
                    // to whole macroblocks (562 → 576), which `GetContiguousLength` shows (it
                    // counts the rounded width, 1008, without the pitch's padding).
                    let contiguous = b.GetContiguousLength().unwrap_or(0) as usize;
                    let width16 = (self.frame.0 as usize).next_multiple_of(16);
                    let rows = (contiguous * 2 / 3 / width16).max(self.frame.1 as usize);
                    (scan0, pitch, pitch * rows * 3 / 2)
                }
                None => {
                    let (mut data, mut length): (*mut u8, u32) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut data, None, Some(&mut length)).map_err(|e| failed("Lock", e))?;
                    (data, self.frame.0 as usize, length as usize)
                }
            };
            // The luma plane's rows, as the buffer holds them (at least the frame's own height).
            let rows = (length * 2 / 3 / pitch.max(1)).max(self.frame.1 as usize);
            let fits = pitch >= (cx + w) as usize && rows >= (cy + h) as usize && length >= pitch * rows + pitch * rows.div_ceil(2);
            if fits {
                let luma = std::slice::from_raw_parts(base, pitch * rows);
                let chroma = std::slice::from_raw_parts(base.add(pitch * rows), pitch * rows.div_ceil(2));
                let (ys, cs) = if self.full_range { (1.0, 1.0) } else { (255.0 / 219.0, 255.0 / 224.0) };
                let y0 = if self.full_range { 0.0 } else { 16.0 };
                let (rv, gu, gv, bu) = if self.bt601 { (1.402, 0.344_136, 0.714_136, 1.772) } else { (1.5748, 0.1873, 0.4681, 1.8556) };
                for y in 0..h as usize {
                    let (sy, cyy) = (cy as usize + y, (cy as usize + y) / 2);
                    for x in 0..w as usize {
                        let sx = cx as usize + x;
                        let l = (f64::from(luma[sy * pitch + sx]) - y0) * ys;
                        let c = cyy * pitch + (sx & !1);
                        let u = (f64::from(chroma[c]) - 128.0) * cs;
                        let v = (f64::from(chroma[c + 1]) - 128.0) * cs;
                        let clamp = |f: f64| f.round().clamp(0.0, 255.0) as u8;
                        let o = (y * w as usize + x) * 4;
                        out[o] = clamp(l + bu * u);
                        out[o + 1] = clamp(l - gu * u - gv * v);
                        out[o + 2] = clamp(l + rv * v);
                    }
                }
            }
            match &two_d {
                Some(b) => b.Unlock2D().map_err(|e| failed("Unlock2D", e))?,
                None => buffer.Unlock().map_err(|e| failed("Unlock", e))?,
            }
            if !fits {
                return Err(MediaError::Failed(format!(
                    "The decoded picture is smaller than its size: {self:?}, pitch {pitch}, {length} bytes"
                )));
            }
        }
        Ok(BgraFrame::packed(w, h, out))
    }
}

/// An RGB32 sample's pixels as packed opaque BGRA, top row first, whichever way its rows run.
pub(super) unsafe fn sample_bgra(sample: &IMFSample, w: u32, h: u32, default_stride: Option<i32>) -> Result<BgraFrame, MediaError> {
    let row = w as usize * 4;
    let mut out = vec![0u8; row * h as usize];
    // SAFETY: (caller) a valid RGB32 sample of `w` × `h`; buffers are read only while locked,
    // row by row within the pitch Media Foundation reports.
    unsafe {
        // The sample's own buffer when it has one: it knows its row pitch (`IMF2DBuffer`), which
        // for a width the decoder rounds up (1000 → 1008) is longer than a row. A contiguous copy
        // forgets it, and reading that copy row by row shears the picture.
        let own = if sample.GetBufferCount().is_ok_and(|n| n == 1) { sample.GetBufferByIndex(0).ok() } else { None };
        let buffer = match own {
            Some(b) => b,
            None => sample.ConvertToContiguousBuffer().map_err(|e| failed("ConvertToContiguousBuffer", e))?,
        };
        if let Ok(two_d) = buffer.cast::<IMF2DBuffer>() {
            let (mut scan0, mut pitch): (*mut u8, i32) = (std::ptr::null_mut(), 0);
            two_d.Lock2D(&mut scan0, &mut pitch).map_err(|e| failed("Lock2D", e))?;
            for y in 0..h as isize {
                std::ptr::copy_nonoverlapping(scan0.offset(y * pitch as isize), out.as_mut_ptr().add(y as usize * row), row);
            }
            two_d.Unlock2D().map_err(|e| failed("Unlock2D", e))?;
        } else {
            let (mut data, mut length): (*mut u8, u32) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length)).map_err(|e| failed("Lock", e))?;
            if (length as usize) < row * h as usize {
                let _ = buffer.Unlock();
                return Err(MediaError::Failed("The picture is smaller than its size".into()));
            }
            // The stride the type gives, else what the buffer holds per row (rows may be padded).
            let stored = (length as usize).is_multiple_of(h as usize).then(|| length as usize / h as usize).filter(|r| *r >= row);
            let stride = match (default_stride, stored) {
                (Some(d), Some(r)) if r > d.unsigned_abs() as usize => d.signum() * r as i32,
                (Some(d), _) => d,
                (None, Some(r)) => r as i32,
                (None, None) => row as i32,
            };
            let base = if stride < 0 { data.add((h as usize - 1) * stride.unsigned_abs() as usize) } else { data };
            for y in 0..h as isize {
                std::ptr::copy_nonoverlapping(base.offset(y * stride as isize), out.as_mut_ptr().add(y as usize * row), row);
            }
            buffer.Unlock().map_err(|e| failed("Unlock", e))?;
        }
    }
    // RGB32 leaves the fourth byte undefined; pictures are opaque.
    for px in out.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    Ok(BgraFrame::packed(w, h, out))
}

/// How one attempt at opening the sink writer is set up.
#[derive(Clone, Copy, Debug)]
struct Setup {
    fragmented: bool,
    gpu: bool,
    /// A hardware encoder may be picked. A hardware encoder can refuse a size or a setting the
    /// software one takes (W4: an export larger than the GPU encodes), so the last try is software.
    hardware: bool,
}

/// An open sink writer.
struct Sink {
    writer: IMFSinkWriter,
    stream: u32,
    setup: Setup,
    /// Kept alive with the writer that uses it.
    _manager: Option<IMFDXGIDeviceManager>,
}

unsafe fn open(path: &Path, s: &VideoSettings, setup: Setup) -> Result<Sink, MediaError> {
    // SAFETY: (caller) Media Foundation started; Media Foundation calls with valid interfaces
    // and attribute keys.
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 3).map_err(|e| failed("MFCreateAttributes", e))?;
        let attributes = attributes.ok_or(MediaError::Unsupported)?;
        // A hardware encoder when there is one; Media Foundation falls back to its software encoder.
        if setup.hardware {
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(|e| failed("attributes", e))?;
        }
        if setup.fragmented {
            attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_FMPEG4).map_err(|e| failed("container", e))?;
        }
        let manager = if setup.gpu {
            let gpu = super::gpu::shared().ok_or(MediaError::Unsupported)?;
            let (mut token, mut manager) = (0u32, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager).map_err(|e| failed("MFCreateDXGIDeviceManager", e))?;
            let manager = manager.ok_or(MediaError::Unsupported)?;
            manager.ResetDevice(&gpu.device, token).map_err(|e| failed("ResetDevice", e))?;
            attributes.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager).map_err(|e| failed("device manager", e))?;
            Some(manager)
        } else {
            None
        };
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attributes)
            .map_err(|e| failed("MFCreateSinkWriterFromURL", e))?;
        let out = video_type(&MFVideoFormat_H264, s).map_err(|e| failed("output type", e))?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, s.bit_rate.min(u64::from(u32::MAX)) as u32).map_err(|e| failed("bit rate", e))?;
        out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).map_err(|e| failed("profile", e))?;
        // Swift: a key frame at least every two seconds. A fragmented file starts a fragment at
        // a key frame, so it gets one as often as it closes a fragment.
        let spacing = match (setup.fragmented, s.fragment_seconds) {
            (true, Some(seconds)) => ((f64::from(s.fps) * seconds).round() as u32).max(1),
            _ => s.fps * 2,
        };
        let _ = out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, spacing);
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
        Ok(Sink { writer, stream, setup, _manager: manager })
    }
}

pub struct Writer {
    sink: Option<Sink>,
    path: std::path::PathBuf,
    settings: VideoSettings,
    /// The latest picture, not written yet: its length is known only once the next picture
    /// (or the end) comes. With its time in 100 ns units.
    pending: Option<(IMFSample, i64)>,
    /// A picture has gone to the sink.
    wrote: bool,
}

// SAFETY: the sink writer is free-threaded; `Mp4Writer` uses it from one thread at a time.
unsafe impl Send for Writer {}

impl Writer {
    /// Checks the file can be written; the sink writer itself opens at the first picture, when it
    /// is known whether pictures come on the GPU.
    pub fn create(path: &Path, s: &VideoSettings) -> Result<Writer, MediaError> {
        start()?;
        let _ = std::fs::remove_file(path);
        std::fs::File::create(path).map_err(|e| MediaError::Failed(format!("{}: {e}", path.display())))?;
        Ok(Writer { sink: None, path: path.to_path_buf(), settings: s.clone(), pending: None, wrote: false })
    }

    /// The sink writer holds back a caller it cannot keep up with, so it always takes the next picture.
    pub fn is_ready(&self) -> bool {
        true
    }

    /// Opens the sink writer the best way this system allows: fragmented when asked, fed from
    /// the GPU when pictures come there; each missing piece falls back to the plainer way.
    fn sink(&mut self, gpu_frames: bool) -> Result<&mut Sink, MediaError> {
        if self.sink.is_none() {
            let fragmented = self.settings.fragment_seconds.is_some();
            let gpu = gpu_frames && super::gpu::shared().is_some_and(|g| g.has_video());
            let mut tries = vec![Setup { fragmented, gpu, hardware: true }];
            if gpu {
                tries.push(Setup { fragmented, gpu: false, hardware: true });
            }
            if fragmented {
                tries.push(Setup { fragmented, gpu: false, hardware: false });
                tries.push(Setup { fragmented: false, gpu: false, hardware: true });
            }
            tries.push(Setup { fragmented: false, gpu: false, hardware: false });
            let mut last = MediaError::Unsupported;
            for setup in tries {
                // SAFETY: Media Foundation started in `create`.
                match unsafe { open(&self.path, &self.settings, setup) } {
                    Ok(sink) => {
                        self.sink = Some(sink);
                        break;
                    }
                    Err(e) => {
                        eprintln!("cornermark: video writer {setup:?}: {e}");
                        last = e;
                    }
                }
            }
            if self.sink.is_none() {
                return Err(last);
            }
        }
        Ok(self.sink.as_mut().expect("opened above"))
    }

    pub fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), MediaError> {
        let (w, h) = (self.settings.width, self.settings.height);
        let native = match pixels {
            Pixels::Native(n) if n.size() == (w, h) => Some(n.0.texture().clone()),
            _ => None,
        };
        let sink = self.sink(native.is_some())?;
        let (writer, stream, gpu) = (sink.writer.clone(), sink.stream, sink.setup.gpu);
        // SAFETY: Media Foundation calls on a writer that began writing.
        unsafe {
            let buffer = match native {
                Some(texture) if gpu => surface(&texture).or_else(|_| memory(pixels, w, h))?,
                _ => memory(pixels, w, h)?,
            };
            let sample = MFCreateSample().map_err(|e| failed("MFCreateSample", e))?;
            sample.AddBuffer(&buffer).map_err(|e| failed("AddBuffer", e))?;
            // To the nearest 100 ns, not down: the MP4 sink turns these into its own time scale
            // (30000 for 30 fps), and times cut down lose a unit there, so a one-second film of
            // 30 frames would last 0.99997 s.
            let time = (time_ns + 50).div_euclid(100);
            sample.SetSampleTime(time).map_err(|e| failed("SetSampleTime", e))?;
            // The picture before this one lasts until this one: the MP4 sink takes the last
            // picture's length from the sample, and `finish` gives it the end Swift gives it.
            if let Some((before, at)) = self.pending.take() {
                put(&writer, stream, &before, time - at)?;
            }
            if self.wrote {
                self.pending = Some((sample, time));
            } else {
                // The first picture goes at once, one frame long (only the last one's length
                // counts): a sink that gets its only sample just before `Finalize` reports that it
                // processed none.
                let fps = i64::from(self.settings.fps.max(1));
                put(&writer, stream, &sample, (10_000_000 + fps - 1) / fps)?;
                self.wrote = true;
            }
        }
        Ok(())
    }

    pub fn finish(mut self, end_ns: i64) -> Result<(), MediaError> {
        let Some(sink) = self.sink.take() else {
            self.cancel();
            return Err(MediaError::Failed("No frames".into()));
        };
        if let Some((last, at)) = self.pending.take() {
            // The file ends at `end_ns` (Swift `endSession(atSourceTime:)`), else a frame later.
            let fps = i64::from(self.settings.fps.max(1));
            let end = (end_ns + 50).div_euclid(100);
            let length = if end > at { end - at } else { (10_000_000 + fps - 1) / fps };
            // SAFETY: a writer that began writing and one of its samples.
            unsafe { put(&sink.writer, sink.stream, &last, length) }?;
        }
        // SAFETY: finishing a writer that began writing.
        unsafe { sink.writer.Finalize() }.map_err(|e| failed("Finalize", e))?;
        let fragmented = sink.setup.fragmented;
        drop(sink);
        if fragmented && stated_duration(&self.path) <= 0 {
            // Readers would see no length: rewrite it as a plain file (the pictures are copied as
            // they are). A failure keeps the fragmented file, which still plays.
            if let Err(e) = super::audio::plain(&self.path) {
                eprintln!("cornermark: fragmented recording kept as it is: {e}");
            }
        }
        Ok(())
    }

    pub fn cancel(mut self) {
        drop(self.sink.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Writes `sample` lasting `length` (100 ns units). One unit more: the MP4 sink cuts lengths down
/// in its own time scale (333333 → 999 of 30000), which would shorten the file by a unit.
unsafe fn put(writer: &IMFSinkWriter, stream: u32, sample: &IMFSample, length: i64) -> Result<(), MediaError> {
    // SAFETY: (caller) a writer that began writing and a sample for its stream.
    unsafe {
        sample.SetSampleDuration(length.max(1) + 1).map_err(|e| failed("SetSampleDuration", e))?;
        writer.WriteSample(stream, sample).map_err(|e| failed("WriteSample", e))
    }
}

/// A DXGI surface buffer over a texture on the recording device.
unsafe fn surface(texture: &ID3D11Texture2D) -> Result<windows::Win32::Media::MediaFoundation::IMFMediaBuffer, MediaError> {
    // SAFETY: (caller) a texture on the device the writer's device manager holds.
    unsafe {
        let buffer =
            MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false).map_err(|e| failed("MFCreateDXGISurfaceBuffer", e))?;
        let length = buffer.cast::<IMF2DBuffer>().and_then(|b| b.GetContiguousLength()).map_err(|e| failed("GetContiguousLength", e))?;
        buffer.SetCurrentLength(length).map_err(|e| failed("SetCurrentLength", e))?;
        Ok(buffer)
    }
}

/// The picture's rows copied into a memory buffer of `w` × `h` (a smaller picture is padded, a
/// larger one cut).
unsafe fn memory(pixels: &Pixels, w: u32, h: u32) -> Result<windows::Win32::Media::MediaFoundation::IMFMediaBuffer, MediaError> {
    let frame = pixels.to_bgra();
    let (w, h) = (w as usize, h as usize);
    let row = w * 4;
    // SAFETY: the buffer is locked while its `w × h × 4` bytes are written; each copied row
    // lies inside both pictures.
    unsafe {
        let buffer = MFCreateMemoryBuffer((row * h) as u32).map_err(|e| failed("MFCreateMemoryBuffer", e))?;
        let mut data: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None).map_err(|e| failed("Lock", e))?;
        std::ptr::write_bytes(data, 0, row * h);
        let copy = row.min(frame.width as usize * 4);
        for y in 0..h.min(frame.height as usize) {
            std::ptr::copy_nonoverlapping(frame.data.as_ptr().add(y * frame.stride), data.add(y * row), copy);
        }
        buffer.Unlock().map_err(|e| failed("Unlock", e))?;
        buffer.SetCurrentLength((row * h) as u32).map_err(|e| failed("SetCurrentLength", e))?;
        Ok(buffer)
    }
}

/// The length the source states, in nanoseconds (0 when it states none).
unsafe fn duration_of(reader: &windows::Win32::Media::MediaFoundation::IMFSourceReader) -> i64 {
    // SAFETY: (caller) a live reader; a plain attribute read.
    unsafe {
        reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .map(|v| v.Anonymous.Anonymous.Anonymous.uhVal as i64 * 100)
            .unwrap_or(0)
    }
}

/// The length `path` states, without decoding anything.
fn stated_duration(path: &Path) -> i64 {
    // SAFETY: Media Foundation calls on a reader made here.
    unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).map_or(0, |r| duration_of(&r)) }
}

/// The end of the last video sample, reading the compressed samples without decoding them; a
/// file cut off mid-sample ends at the last one that reads.
fn scanned_duration(path: &Path) -> Option<i64> {
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: Media Foundation calls on a reader made here; samples are only asked for times.
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).ok()?;
        let mut end = 0i64;
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            if reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).is_err()
                || flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0
            {
                break;
            }
            if let Some(sample) = sample {
                end = end.max(time + sample.GetSampleDuration().unwrap_or(0));
            }
        }
        (end > 0).then_some(end * 100)
    }
}

/// Decodes pictures from the last key frame at or before `start_ns` on, handing each to `each` until
/// it answers false.
pub fn read_video(path: &Path, start_ns: i64, each: &mut dyn FnMut(i64, &BgraFrame) -> bool) -> Result<VideoInfo, MediaError> {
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
        // The decoder's own NV12, converted here: Media Foundation's converter reads a width the
        // decoder rounds up (1000 → 1008) at the wrong pitch and shears the picture. Where the
        // decoder gives no NV12, its converter makes RGB32 as before.
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| failed("attributes", e))?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attributes)
            .map_err(|e| failed("MFCreateSourceReaderFromURL", e))?;
        let wanted = MFCreateMediaType().map_err(|e| failed("MFCreateMediaType", e))?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| failed("type", e))?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(|e| failed("type", e))?;
        let nv12 = reader.SetCurrentMediaType(stream, None, &wanted).is_ok();
        if !nv12 {
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| failed("type", e))?;
            reader.SetCurrentMediaType(stream, None, &wanted).map_err(|e| failed("SetCurrentMediaType", e))?;
        }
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
        let layout = if nv12 { Some(Nv12::of(&current).map_err(|e| failed("NV12 layout", e))?) } else { None };
        let (w, h) = layout.map_or(((size >> 32) as u32, size as u32), |l| (l.crop.2, l.crop.3));
        let duration = duration_of(&reader);
        let nominal_fps = reader
            .GetNativeMediaType(stream, 0)
            .and_then(|t| t.GetUINT64(&MF_MT_FRAME_RATE))
            .map(|r| if r as u32 == 0 { 0.0 } else { f64::from((r >> 32) as u32) / f64::from(r as u32) })
            .unwrap_or(0.0);
        if start_ns > 0 {
            // A VT_I8 of 100 ns units (`GUID_NULL` time format).
            let mut at = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
            let value = &mut *at.Anonymous.Anonymous;
            value.vt = windows::Win32::System::Variant::VT_I8;
            value.Anonymous.hVal = start_ns / 100;
            reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &at).map_err(|e| failed("SetCurrentPosition", e))?;
        }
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
            let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|s| s as i32);
            let frame = match &layout {
                Some(l) => l.bgra(&sample)?,
                None => sample_bgra(&sample, w, h, stride)?,
            };
            let ns = time * 100;
            times.push(ns);
            if !each(ns, &frame) {
                break;
            }
        }
        // A fragmented file may state no length (one cut off by a crash never does): its samples
        // tell it, read without decoding.
        let duration = if duration > 0 { duration } else { scanned_duration(path).unwrap_or(0) };
        Ok(VideoInfo { width: w, height: h, frame_times_ns: times, duration_ns: duration, nominal_fps })
    }
}
