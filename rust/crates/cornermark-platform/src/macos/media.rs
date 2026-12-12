//! H.264 MP4 through AVAssetWriter (VideoToolbox encodes underneath) and AVAssetReader, with the
//! Swift `RecordingWriter`'s settings. No permission is involved.

use std::path::Path;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetWriter, AVAssetWriterInput,
    AVAssetWriterInputPixelBufferAdaptor, AVAssetWriterStatus, AVFileTypeMPEG4, AVMediaTypeVideo, AVURLAsset,
    AVVideoAllowFrameReorderingKey, AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeH264, AVVideoColorPrimaries_ITU_R_709_2,
    AVVideoColorPrimariesKey, AVVideoColorPropertiesKey, AVVideoCompressionPropertiesKey, AVVideoExpectedSourceFrameRateKey,
    AVVideoHeightKey, AVVideoMaxKeyFrameIntervalKey, AVVideoProfileLevelH264HighAutoLevel, AVVideoProfileLevelKey,
    AVVideoTransferFunction_ITU_R_709_2, AVVideoTransferFunctionKey, AVVideoWidthKey, AVVideoYCbCrMatrix_ITU_R_709_2,
    AVVideoYCbCrMatrixKey,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMTime, CMTimeRange};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferPool, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSString, NSURL};

use crate::media::{BgraFrame, MediaError, Pixels, VideoSettings};

/// How long finishing a file may take.
const FINISH_TIMEOUT: Duration = Duration::from_secs(60);
/// Nanoseconds: every time handed to AVFoundation uses this timescale.
const NANOS: i32 = 1_000_000_000;

/// A retained `CVPixelBuffer`.
#[derive(Clone)]
pub struct Native(CFRetained<CVPixelBuffer>);

// SAFETY: a CVPixelBuffer is a reference-counted CF object; retain and release are thread-safe,
// and its pixels are only read here, under a read-only lock.
unsafe impl Send for Native {}
// SAFETY: as above; nothing mutates the buffer through a shared reference.
unsafe impl Sync for Native {}

impl Native {
    /// Takes over a pixel buffer from a sample buffer or a pool.
    pub(crate) fn new(buffer: CFRetained<CVPixelBuffer>) -> Native {
        Native(buffer)
    }

    pub(crate) fn buffer(&self) -> &CVPixelBuffer {
        &self.0
    }

    pub fn size(&self) -> (u32, u32) {
        (CVPixelBufferGetWidth(&self.0) as u32, CVPixelBufferGetHeight(&self.0) as u32)
    }

    pub fn to_bgra(&self) -> BgraFrame {
        read_bgra(&self.0)
    }
}

/// The pixels of a BGRA pixel buffer, packed.
fn read_bgra(buffer: &CVPixelBuffer) -> BgraFrame {
    let (w, h) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer));
    let mut out = vec![0u8; w * h * 4];
    // SAFETY: the base address is valid for `rows × bytesPerRow` bytes while the buffer is locked.
    unsafe {
        if CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) == 0 {
            let base = CVPixelBufferGetBaseAddress(buffer) as *const u8;
            let row = CVPixelBufferGetBytesPerRow(buffer);
            if !base.is_null() {
                for y in 0..h {
                    std::ptr::copy_nonoverlapping(base.add(y * row), out.as_mut_ptr().add(y * w * 4), w * 4);
                }
            }
            CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly);
        }
    }
    BgraFrame::packed(w as u32, h as u32, out)
}

/// Copies `frame` into `buffer`, row by row; the buffer has `frame`'s size.
fn write_bgra(buffer: &CVPixelBuffer, frame: &BgraFrame) -> bool {
    let (w, h) = (CVPixelBufferGetWidth(buffer).min(frame.width as usize), CVPixelBufferGetHeight(buffer).min(frame.height as usize));
    // SAFETY: as in `read_bgra`, for writing; each row copied is inside both buffers.
    unsafe {
        if CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::empty()) != 0 {
            return false;
        }
        let base = CVPixelBufferGetBaseAddress(buffer) as *mut u8;
        let row = CVPixelBufferGetBytesPerRow(buffer);
        if !base.is_null() {
            for y in 0..h {
                std::ptr::copy_nonoverlapping(frame.data.as_ptr().add(y * frame.stride), base.add(y * row), w * 4);
            }
        }
        CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::empty());
        !base.is_null()
    }
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn describe(error: Option<Retained<NSError>>, fallback: &str) -> String {
    error.map_or_else(|| fallback.to_string(), |e| e.localizedDescription().to_string())
}

/// `[key: value]` with string keys.
fn dictionary(entries: &[(&NSString, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<&NSString> = entries.iter().map(|e| e.0).collect();
    let values: Vec<&AnyObject> = entries.iter().map(|e| e.1).collect();
    NSDictionary::from_slices(&keys, &values)
}

/// A key or value AVFoundation declares; all of them exist on macOS 14.
fn constant(value: Option<&'static NSString>) -> &'static NSString {
    value.expect("an AVFoundation constant is missing")
}

/// `kCVPixelBufferPixelFormatTypeKey`, `…WidthKey`, `…HeightKey`.
fn bgra_attributes(width: u32, height: u32) -> Retained<NSDictionary<NSString, AnyObject>> {
    let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
    let (w, h) = (NSNumber::new_u32(width), NSNumber::new_u32(height));
    let (fk, wk, hk) = (NSString::from_str("PixelFormatType"), NSString::from_str("Width"), NSString::from_str("Height"));
    dictionary(&[(&fk, &format), (&wk, &w), (&hk, &h)])
}

pub struct Writer {
    writer: Retained<AVAssetWriter>,
    input: Retained<AVAssetWriterInput>,
    adaptor: Retained<AVAssetWriterInputPixelBufferAdaptor>,
    path: std::path::PathBuf,
    settings: VideoSettings,
    started: bool,
}

// SAFETY: AVAssetWriter and its input may be used from any thread, one at a time (the Swift app
// appends from the stream's queue and finishes from a task). `Mp4Writer` takes `&mut self` for
// every call, so two threads never use it at once.
unsafe impl Send for Writer {}

impl Writer {
    pub fn create(path: &Path, s: &VideoSettings) -> Result<Writer, MediaError> {
        let _ = std::fs::remove_file(path);
        // SAFETY: plain AVFoundation calls with valid, retained arguments.
        unsafe {
            let file_type = AVFileTypeMPEG4.ok_or(MediaError::Unsupported)?;
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&file_url(path), file_type)
                .map_err(|e| MediaError::Failed(describe(Some(e), "Could not create the writer")))?;
            if let Some(seconds) = s.fragment_seconds {
                writer.setMovieFragmentInterval(CMTime::new((seconds * 600.0).round() as i64, 600));
            }
            let n = |v: u64| NSNumber::new_u64(v);
            let colour = dictionary(&[
                (constant(AVVideoColorPrimariesKey), constant(AVVideoColorPrimaries_ITU_R_709_2)),
                (constant(AVVideoTransferFunctionKey), constant(AVVideoTransferFunction_ITU_R_709_2)),
                (constant(AVVideoYCbCrMatrixKey), constant(AVVideoYCbCrMatrix_ITU_R_709_2)),
            ]);
            let (rate, keyframes, fps, no) = (n(s.bit_rate), n(u64::from(s.fps) * 2), n(u64::from(s.fps)), NSNumber::new_bool(false));
            let compression = dictionary(&[
                (constant(AVVideoAverageBitRateKey), &rate),
                (constant(AVVideoProfileLevelKey), constant(AVVideoProfileLevelH264HighAutoLevel)),
                (constant(AVVideoMaxKeyFrameIntervalKey), &keyframes),
                (constant(AVVideoExpectedSourceFrameRateKey), &fps),
                (constant(AVVideoAllowFrameReorderingKey), &no),
            ]);
            let (w, h) = (n(u64::from(s.width)), n(u64::from(s.height)));
            let codec: &NSString = AVVideoCodecTypeH264.ok_or(MediaError::Unsupported)?;
            let output = dictionary(&[
                (constant(AVVideoCodecKey), codec),
                (constant(AVVideoWidthKey), &w),
                (constant(AVVideoHeightKey), &h),
                (constant(AVVideoColorPropertiesKey), &colour),
                (constant(AVVideoCompressionPropertiesKey), &compression),
            ]);
            let media = AVMediaTypeVideo.ok_or(MediaError::Unsupported)?;
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(media, Some(&output));
            input.setExpectsMediaDataInRealTime(s.real_time);
            let adaptor =
                AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(
                    &input,
                    Some(&bgra_attributes(s.width, s.height)),
                );
            if !writer.canAddInput(&input) {
                return Err(MediaError::Failed("The encoder rejected these settings".into()));
            }
            writer.addInput(&input);
            if !writer.startWriting() {
                return Err(MediaError::Failed(describe(writer.error(), "Could not start writing")));
            }
            Ok(Writer { writer, input, adaptor, path: path.to_path_buf(), settings: s.clone(), started: false })
        }
    }

    pub fn is_ready(&self) -> bool {
        // SAFETY: a property read.
        unsafe { self.input.isReadyForMoreMediaData() }
    }

    /// A pool buffer of the file's size holding `frame`.
    fn buffer_for(&self, frame: &BgraFrame) -> Result<CFRetained<CVPixelBuffer>, MediaError> {
        let mut out: *mut CVPixelBuffer = std::ptr::null_mut();
        // SAFETY: `out` is a valid place for the new buffer; on success it holds a +1 reference.
        let status = unsafe {
            match self.adaptor.pixelBufferPool() {
                Some(pool) => CVPixelBufferPool::create_pixel_buffer(None, &pool, NonNull::from(&mut out)),
                None => CVPixelBufferCreate(
                    None,
                    self.settings.width as usize,
                    self.settings.height as usize,
                    kCVPixelFormatType_32BGRA,
                    None,
                    NonNull::from(&mut out),
                ),
            }
        };
        let buffer = NonNull::new(out).filter(|_| status == 0).ok_or_else(|| MediaError::Failed(format!("No pixel buffer ({status})")))?;
        // SAFETY: created above with a +1 retain count, which the CFRetained now owns.
        let buffer = unsafe { CFRetained::from_raw(buffer) };
        if !write_bgra(&buffer, frame) {
            return Err(MediaError::Failed("Could not fill a pixel buffer".into()));
        }
        Ok(buffer)
    }

    pub fn append(&mut self, pixels: &Pixels, time_ns: i64) -> Result<(), MediaError> {
        let owned;
        let buffer: &CVPixelBuffer = match pixels {
            Pixels::Native(n) => n.0.buffer(),
            Pixels::Bgra(frame) => {
                owned = self.buffer_for(frame)?;
                &owned
            }
        };
        // SAFETY: AVFoundation calls with a valid pixel buffer and time.
        unsafe {
            if !self.started {
                self.writer.startSessionAtSourceTime(CMTime::new(0, NANOS));
                self.started = true;
            }
            if self.adaptor.appendPixelBuffer_withPresentationTime(buffer, CMTime::new(time_ns, NANOS)) {
                Ok(())
            } else {
                Err(MediaError::Failed(describe(self.writer.error(), "The encoder refused a frame")))
            }
        }
    }

    pub fn finish(self, end_ns: i64) -> Result<(), MediaError> {
        let (tx, rx) = mpsc::channel::<()>();
        let done = RcBlock::new(move || {
            let _ = tx.send(());
        });
        // SAFETY: AVFoundation calls; the block is copied by AVFoundation and only sends on a channel.
        unsafe {
            if !self.started {
                self.writer.cancelWriting();
                let _ = std::fs::remove_file(&self.path);
                return Err(MediaError::Failed("No frames".into()));
            }
            self.input.markAsFinished();
            self.writer.endSessionAtSourceTime(CMTime::new(end_ns, NANOS));
            self.writer.finishWritingWithCompletionHandler(&done);
        }
        rx.recv_timeout(FINISH_TIMEOUT).map_err(|_| MediaError::Failed("The file was not finished in time".into()))?;
        // SAFETY: property reads.
        unsafe {
            if self.writer.status() == AVAssetWriterStatus::Completed {
                Ok(())
            } else {
                Err(MediaError::Failed(describe(self.writer.error(), "The file was not finished")))
            }
        }
    }

    pub fn cancel(self) {
        // SAFETY: cancelling is allowed in any state.
        unsafe { self.writer.cancelWriting() };
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Decodes the first video track to BGRA (Swift tests read recordings with AVAssetReader the same way):
/// pictures from the last key frame at or before `start_ns` on, handing each to `each` until
/// it answers false.
pub fn read_video(
    path: &Path,
    start_ns: i64,
    each: &mut dyn FnMut(i64, &BgraFrame) -> bool,
) -> Result<crate::media::VideoInfo, MediaError> {
    if !path.exists() {
        return Err(MediaError::Failed(format!("{} does not exist", path.display())));
    }
    // SAFETY: AVFoundation calls with retained arguments; pixel buffers are read under a lock.
    unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(&file_url(path), None);
        let media = AVMediaTypeVideo.ok_or(MediaError::Unsupported)?;
        #[allow(deprecated)]
        let tracks = asset.tracksWithMediaType(media);
        let track = tracks.firstObject().ok_or_else(|| MediaError::Failed("No video track".into()))?;
        let size = track.naturalSize();
        let duration = track.timeRange().duration;
        let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|e| MediaError::Failed(describe(Some(e), "No reader")))?;
        let key = NSString::from_str("PixelFormatType");
        let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        let settings = dictionary(&[(&key, &format)]);
        let output = AVAssetReaderTrackOutput::initWithTrack_outputSettings(AVAssetReaderTrackOutput::alloc(), &track, Some(&settings));
        output.setAlwaysCopiesSampleData(false);
        let output: &AVAssetReaderOutput = &output;
        if !reader.canAddOutput(output) {
            return Err(MediaError::Failed("The reader refused its output".into()));
        }
        reader.addOutput(output);
        if start_ns > 0 && duration.timescale > 0 {
            let end = i128::from(duration.value) * 1_000_000_000 / i128::from(duration.timescale);
            let length = (end as i64 - start_ns).max(1);
            reader.setTimeRange(CMTimeRange { start: CMTime::new(start_ns, NANOS), duration: CMTime::new(length, NANOS) });
        }
        if !reader.startReading() {
            return Err(MediaError::Failed(describe(reader.error(), "Could not start reading")));
        }
        let mut times = Vec::new();
        while let Some(sample) = output.copyNextSampleBuffer() {
            let Some(image) = sample.image_buffer() else { continue };
            let t = sample.presentation_time_stamp();
            let ns = if t.timescale > 0 { (i128::from(t.value) * 1_000_000_000 / i128::from(t.timescale)) as i64 } else { 0 };
            times.push(ns);
            if !each(ns, &read_bgra(&image)) {
                reader.cancelReading();
                break;
            }
        }
        if reader.status() == AVAssetReaderStatus::Failed {
            return Err(MediaError::Failed(describe(reader.error(), "Reading failed")));
        }
        let duration_ns =
            if duration.timescale > 0 { (i128::from(duration.value) * 1_000_000_000 / i128::from(duration.timescale)) as i64 } else { 0 };
        Ok(crate::media::VideoInfo {
            width: size.width as u32,
            height: size.height as u32,
            frame_times_ns: times,
            duration_ns,
            nominal_fps: f64::from(track.nominalFrameRate()),
        })
    }
}
