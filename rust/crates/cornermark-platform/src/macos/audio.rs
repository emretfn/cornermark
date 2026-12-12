//! Sound through AVFoundation (Swift `AudioTrackWriter`, `LiveMicrophoneSource`, `AudioMux`):
//! AAC M4A tracks through AVAssetWriter, decoding through AVAssetReader, the microphone through an
//! `AVCaptureSession`. The microphone is opened only after `AVCaptureDevice.authorizationStatus`
//! says allowed (`crate::audio::open_microphone` checks), so creating its input never prompts.
#![allow(deprecated)]

use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetWriter, AVAssetWriterInput,
    AVAssetWriterStatus, AVCaptureAudioDataOutput, AVCaptureAudioDataOutputSampleBufferDelegate, AVCaptureConnection, AVCaptureDevice,
    AVCaptureDeviceDiscoverySession, AVCaptureDeviceInput, AVCaptureDevicePosition, AVCaptureDeviceTypeExternal,
    AVCaptureDeviceTypeMicrophone, AVCaptureOutput, AVCaptureSession, AVFileTypeAppleM4A, AVFileTypeMPEG4, AVMediaTypeAudio,
    AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_audio_types::{
    AudioBufferList, AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved, kAudioFormatFlagIsPacked,
    kAudioFormatFlagIsSignedInteger, kAudioFormatLinearPCM, kAudioFormatMPEG4AAC,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionCreate, CMAudioFormatDescriptionGetStreamBasicDescription,
    CMAudioSampleBufferCreateReadyWithPacketDescriptions, CMBlockBuffer, CMBlockBufferCreateWithMemoryBlock, CMBlockBufferReplaceDataBytes,
    CMClock, CMClockGetHostTimeClock, CMClockGetTime, CMFormatDescription, CMSampleBuffer,
    CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer, CMSyncConvertTime, CMTime, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};

use crate::audio::{AudioSettings, CaptureError, DecodedAudio, Device, MediaError, OnPacket, PcmPacket};

const FINISH_TIMEOUT: Duration = Duration::from_secs(60);

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn describe(error: Option<Retained<NSError>>, fallback: &str) -> String {
    error.map_or_else(|| fallback.to_string(), |e| e.localizedDescription().to_string())
}

fn dictionary(entries: &[(&str, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<Retained<NSString>> = entries.iter().map(|e| NSString::from_str(e.0)).collect();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let values: Vec<&AnyObject> = entries.iter().map(|e| e.1).collect();
    NSDictionary::from_slices(&keys, &values)
}

/// `AVFormatIDKey` … (AVAudioSettings.h): each key's value is its own name.
fn aac_settings(rate: u32, channels: u32, bit_rate: u32) -> Retained<NSDictionary<NSString, AnyObject>> {
    let (format, rate, channels, bits) = (
        NSNumber::new_u32(kAudioFormatMPEG4AAC),
        NSNumber::new_f64(f64::from(rate)),
        NSNumber::new_u32(channels),
        NSNumber::new_u32(bit_rate),
    );
    dictionary(&[
        ("AVFormatIDKey", &format),
        ("AVSampleRateKey", &rate),
        ("AVNumberOfChannelsKey", &channels),
        ("AVEncoderBitRateKey", &bits),
    ])
}

/// 32-bit float linear PCM; `interleaved` or one buffer per channel.
fn float_settings(interleaved: bool, rate_channels: Option<(f64, u32)>) -> Retained<NSDictionary<NSString, AnyObject>> {
    let format = NSNumber::new_u32(kAudioFormatLinearPCM);
    let bits = NSNumber::new_u32(32);
    let yes = NSNumber::new_bool(true);
    let (no, planar) = (NSNumber::new_bool(false), NSNumber::new_bool(!interleaved));
    match rate_channels {
        Some((rate, channels)) => {
            let (rate, channels) = (NSNumber::new_f64(rate), NSNumber::new_u32(channels));
            dictionary(&[
                ("AVFormatIDKey", &format),
                ("AVLinearPCMBitDepthKey", &bits),
                ("AVLinearPCMIsFloatKey", &yes),
                ("AVLinearPCMIsNonInterleaved", &planar),
                ("AVLinearPCMIsBigEndianKey", &no),
                ("AVSampleRateKey", &rate),
                ("AVNumberOfChannelsKey", &channels),
            ])
        }
        None => dictionary(&[
            ("AVFormatIDKey", &format),
            ("AVLinearPCMBitDepthKey", &bits),
            ("AVLinearPCMIsFloatKey", &yes),
            ("AVLinearPCMIsNonInterleaved", &planar),
            ("AVLinearPCMIsBigEndianKey", &no),
        ]),
    }
}

/// The format description of interleaved float samples.
fn float_format(rate: f64, channels: u32) -> Result<CFRetained<CMFormatDescription>, MediaError> {
    let asbd = AudioStreamBasicDescription {
        mSampleRate: rate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 4 * channels,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4 * channels,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let mut out: *const CMFormatDescription = std::ptr::null();
    // SAFETY: a valid description and a place for the result, which comes back +1.
    let status = unsafe {
        CMAudioFormatDescriptionCreate(None, NonNull::from(&asbd), 0, std::ptr::null(), 0, std::ptr::null(), None, NonNull::from(&mut out))
    };
    let out = NonNull::new(out as *mut CMFormatDescription)
        .filter(|_| status == 0)
        .ok_or_else(|| MediaError::Failed(format!("No sound format ({status})")))?;
    // SAFETY: created above with a +1 retain count.
    Ok(unsafe { CFRetained::from_raw(out) })
}

/// A sample buffer of interleaved floats at `pts` (in samples at `rate`).
fn float_sample(
    format: &CMFormatDescription,
    samples: &[f32],
    channels: u32,
    pts: i64,
    rate: i32,
) -> Result<CFRetained<CMSampleBuffer>, MediaError> {
    let bytes = std::mem::size_of_val(samples);
    let frames = samples.len() / channels.max(1) as usize;
    let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
    // SAFETY: the default allocator makes a block of `bytes`; the samples are copied into it.
    unsafe {
        let status = CMBlockBufferCreateWithMemoryBlock(
            None,
            std::ptr::null_mut(),
            bytes,
            None,
            std::ptr::null(),
            0,
            bytes,
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        );
        let block = NonNull::new(block).filter(|_| status == 0).ok_or_else(|| MediaError::Failed(format!("No block ({status})")))?;
        let block = CFRetained::from_raw(block);
        if bytes > 0 {
            CMBlockBufferReplaceDataBytes(NonNull::new_unchecked(samples.as_ptr() as *mut c_void), &block, 0, bytes);
        }
        let mut sample: *mut CMSampleBuffer = std::ptr::null_mut();
        let status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            None,
            &block,
            format,
            frames as isize,
            CMTime::new(pts, rate),
            std::ptr::null(),
            NonNull::from(&mut sample),
        );
        let sample =
            NonNull::new(sample).filter(|_| status == 0).ok_or_else(|| MediaError::Failed(format!("No sound buffer ({status})")))?;
        Ok(CFRetained::from_raw(sample))
    }
}

pub struct Writer {
    writer: Retained<AVAssetWriter>,
    input: Retained<AVAssetWriterInput>,
    format: CFRetained<CMFormatDescription>,
    channels: u32,
    rate: u32,
    written: i64,
    path: std::path::PathBuf,
}

// SAFETY: AVAssetWriter may be used from any thread, one at a time; `AacWriter` takes `&mut self`.
unsafe impl Send for Writer {}

impl Writer {
    pub fn create(path: &Path, s: &AudioSettings) -> Result<Writer, MediaError> {
        let _ = std::fs::remove_file(path);
        // SAFETY: AVFoundation calls with valid, retained arguments.
        unsafe {
            let file_type = AVFileTypeAppleM4A.ok_or(MediaError::Unsupported)?;
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&file_url(path), file_type)
                .map_err(|e| MediaError::Failed(describe(Some(e), "Could not create the sound writer")))?;
            if let Some(seconds) = s.fragment_seconds {
                writer.setMovieFragmentInterval(CMTime::new((seconds * 600.0).round() as i64, 600));
            }
            let media = AVMediaTypeAudio.ok_or(MediaError::Unsupported)?;
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(
                media,
                Some(&aac_settings(s.rate, s.channels, s.bit_rate)),
            );
            input.setExpectsMediaDataInRealTime(s.real_time);
            if !writer.canAddInput(&input) {
                return Err(MediaError::Failed("the sound encoder rejected these settings".into()));
            }
            writer.addInput(&input);
            if !writer.startWriting() {
                return Err(MediaError::Failed(describe(writer.error(), "could not start the sound")));
            }
            writer.startSessionAtSourceTime(CMTime::new(0, s.rate as i32));
            let format = float_format(f64::from(s.rate), s.channels)?;
            Ok(Writer { writer, input, format, channels: s.channels, rate: s.rate, written: 0, path: path.to_path_buf() })
        }
    }

    pub fn append(&mut self, interleaved: &[f32]) -> Result<(), MediaError> {
        let frames = interleaved.len() / self.channels.max(1) as usize;
        if frames == 0 {
            return Ok(());
        }
        let sample = float_sample(&self.format, interleaved, self.channels, self.written, self.rate as i32)?;
        // SAFETY: property reads and an append of a valid buffer.
        unsafe {
            let waited = Instant::now();
            while !self.input.isReadyForMoreMediaData() && waited.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_micros(500));
            }
            if self.input.appendSampleBuffer(&sample) {
                self.written += frames as i64;
                Ok(())
            } else {
                Err(MediaError::Failed(describe(self.writer.error(), "a sound buffer was refused")))
            }
        }
    }

    pub fn finish(self) -> Result<(), MediaError> {
        let (tx, rx) = mpsc::channel::<()>();
        let done = RcBlock::new(move || {
            let _ = tx.send(());
        });
        // SAFETY: AVFoundation calls; the block only sends on a channel.
        unsafe {
            self.input.markAsFinished();
            self.writer.finishWritingWithCompletionHandler(&done);
        }
        rx.recv_timeout(FINISH_TIMEOUT).map_err(|_| MediaError::Failed("the sound was not finished in time".into()))?;
        // SAFETY: property reads.
        unsafe {
            if self.writer.status() == AVAssetWriterStatus::Completed {
                Ok(())
            } else {
                Err(MediaError::Failed(describe(self.writer.error(), "the sound was not finished")))
            }
        }
    }

    pub fn cancel(self) {
        // SAFETY: cancelling is allowed in any state.
        unsafe { self.writer.cancelWriting() };
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The stream description of a sample buffer's format, if it is audio.
unsafe fn stream_description(sample: &CMSampleBuffer) -> Option<AudioStreamBasicDescription> {
    // SAFETY: (caller) a valid sample buffer; the description pointer lives as long as the format.
    unsafe {
        let format = sample.format_description()?;
        let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(&format);
        (!asbd.is_null()).then(|| *asbd)
    }
}

/// The samples of a linear PCM sample buffer, one array per channel: float or integer,
/// interleaved or planar (Swift `AudioChunk.init(_:clock:)`).
pub(crate) unsafe fn planar_samples(sample: &CMSampleBuffer) -> Option<(f64, Vec<Vec<f32>>)> {
    // SAFETY: (caller) a valid sample buffer. The buffer list is sized as CoreMedia asks and read
    // only within each buffer's byte size while the retained block buffer keeps the data alive.
    unsafe {
        let asbd = stream_description(sample)?;
        if asbd.mFormatID != kAudioFormatLinearPCM || asbd.mChannelsPerFrame == 0 {
            return None;
        }
        let channels = asbd.mChannelsPerFrame as usize;
        let planar = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0;
        let float = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0;
        let signed = asbd.mFormatFlags & kAudioFormatFlagIsSignedInteger != 0;
        let bits = asbd.mBitsPerChannel;
        let mut needed = 0usize;
        CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sample,
            &mut needed,
            std::ptr::null_mut(),
            0,
            None,
            None,
            0,
            std::ptr::null_mut(),
        );
        if needed == 0 {
            return None;
        }
        // u64 words keep the list aligned for its pointers.
        let mut storage = vec![0u64; needed.div_ceil(8)];
        let list = storage.as_mut_ptr() as *mut AudioBufferList;
        let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
        // kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment
        let status =
            CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample, std::ptr::null_mut(), list, needed, None, None, 1, &mut block);
        if status != 0 || block.is_null() {
            return None;
        }
        let _block = CFRetained::from_raw(NonNull::new_unchecked(block));
        let count = (*list).mNumberBuffers as usize;
        let buffers = std::slice::from_raw_parts((*list).mBuffers.as_ptr(), count);
        let read = |data: *const u8, index: usize| -> f32 {
            match (float, bits) {
                (true, 32) => *(data as *const f32).add(index),
                (true, 64) => *(data as *const f64).add(index) as f32,
                (false, 16) if signed => f32::from(*(data as *const i16).add(index)) / 32768.0,
                (false, 32) if signed => *(data as *const i32).add(index) as f32 / 2_147_483_648.0,
                _ => 0.0,
            }
        };
        let width = (bits / 8).max(1) as usize;
        let supported = matches!((float, bits), (true, 32) | (true, 64)) || (!float && signed && matches!(bits, 16 | 32));
        if !supported {
            return None;
        }
        let mut out = vec![Vec::new(); channels];
        if planar {
            for (c, channel) in out.iter_mut().enumerate() {
                let b = buffers.get(c)?;
                let n = b.mDataByteSize as usize / width;
                let data = b.mData as *const u8;
                if data.is_null() {
                    return None;
                }
                *channel = (0..n).map(|i| read(data, i)).collect();
            }
        } else {
            let b = buffers.first()?;
            let n = b.mDataByteSize as usize / width / channels;
            let data = b.mData as *const u8;
            if data.is_null() {
                return None;
            }
            for (c, channel) in out.iter_mut().enumerate() {
                *channel = (0..n).map(|i| read(data, i * channels + c)).collect();
            }
        }
        Some((asbd.mSampleRate, out))
    }
}

fn nanos(t: CMTime) -> i64 {
    if t.timescale <= 0 {
        return 0;
    }
    (i128::from(t.value) * 1_000_000_000 / i128::from(t.timescale)) as i64
}

/// A live sample buffer as a packet on the host clock; `clock` is the clock it is stamped on
/// (`None` = the host clock already, as the screen stream's sound is).
pub(crate) unsafe fn packet(sample: &CMSampleBuffer, clock: Option<&CMClock>) -> Option<PcmPacket> {
    // SAFETY: (caller) a valid sample buffer; clocks are retained CoreMedia objects.
    unsafe {
        if !sample.is_valid() {
            return None;
        }
        let (rate, channels) = planar_samples(sample)?;
        if channels.first().is_none_or(Vec::is_empty) {
            return None;
        }
        let pts = sample.presentation_time_stamp();
        let time = match clock {
            Some(clock) => {
                let host = CMClockGetHostTimeClock();
                CMSyncConvertTime(pts, clock, &host)
            }
            None => pts,
        };
        Some(PcmPacket { time_ns: nanos(time), rate, channels })
    }
}

pub fn read_audio(path: &Path) -> Result<DecodedAudio, MediaError> {
    // SAFETY: AVFoundation calls with retained arguments; sample data is read within its size.
    unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(&file_url(path), None);
        let media = AVMediaTypeAudio.ok_or(MediaError::Unsupported)?;
        #[allow(deprecated)]
        let tracks = asset.tracksWithMediaType(media);
        let track = tracks.firstObject().ok_or_else(|| MediaError::Failed("No sound track".into()))?;
        let formats = track.formatDescriptions();
        let mut is_aac = false;
        let mut source_rate = 48_000.0;
        let mut source_channels = 2;
        if let Some(first) = formats.firstObject() {
            let format = &*(Retained::as_ptr(&first) as *const CMFormatDescription);
            let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format);
            if !asbd.is_null() {
                is_aac = (*asbd).mFormatID == kAudioFormatMPEG4AAC;
                source_rate = (*asbd).mSampleRate;
                source_channels = (*asbd).mChannelsPerFrame;
            }
        }
        let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|e| MediaError::Failed(describe(Some(e), "No reader")))?;
        let settings = float_settings(false, Some((source_rate, source_channels)));
        let output = AVAssetReaderTrackOutput::initWithTrack_outputSettings(AVAssetReaderTrackOutput::alloc(), &track, Some(&settings));
        let output: &AVAssetReaderOutput = &output;
        if !reader.canAddOutput(output) {
            return Err(MediaError::Failed("The reader refused its output".into()));
        }
        reader.addOutput(output);
        if !reader.startReading() {
            return Err(MediaError::Failed(describe(reader.error(), "Could not start reading")));
        }
        let mut channels: Vec<Vec<f32>> = vec![Vec::new(); source_channels as usize];
        let mut rate = source_rate;
        while let Some(sample) = output.copyNextSampleBuffer() {
            let Some((r, got)) = planar_samples(&sample) else { continue };
            rate = r;
            if channels.len() != got.len() {
                channels = vec![Vec::new(); got.len()];
            }
            for (all, part) in channels.iter_mut().zip(got) {
                all.extend(part);
            }
        }
        if reader.status() == AVAssetReaderStatus::Failed {
            return Err(MediaError::Failed(describe(reader.error(), "Reading failed")));
        }
        Ok(DecodedAudio { rate, channels, is_aac })
    }
}

pub fn mux(video: &Path, stereo: &[f32], output: &Path) -> Result<(), MediaError> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 4096;
    // SAFETY: AVFoundation calls with retained arguments; the two inputs are fed from this thread.
    unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(&file_url(video), None);
        let media = AVMediaTypeVideo.ok_or(MediaError::Unsupported)?;
        #[allow(deprecated)]
        let tracks = asset.tracksWithMediaType(media);
        let track = tracks.firstObject().ok_or_else(|| MediaError::Failed("the video has no pictures".into()))?;
        let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|e| MediaError::Failed(describe(Some(e), "No reader")))?;
        let pictures = AVAssetReaderTrackOutput::initWithTrack_outputSettings(AVAssetReaderTrackOutput::alloc(), &track, None);
        let pictures_out: &AVAssetReaderOutput = &pictures;
        reader.addOutput(pictures_out);
        let file_type = AVFileTypeMPEG4.ok_or(MediaError::Unsupported)?;
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&file_url(output), file_type)
            .map_err(|e| MediaError::Failed(describe(Some(e), "Could not create the writer")))?;
        let formats = track.formatDescriptions();
        let hint = formats.firstObject().map(|f| Retained::cast_unchecked::<CMFormatDescription>(f));
        let video_input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings_sourceFormatHint(media, None, hint.as_deref());
        video_input.setExpectsMediaDataInRealTime(false);
        let audio_media = AVMediaTypeAudio.ok_or(MediaError::Unsupported)?;
        let audio_input =
            AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(audio_media, Some(&aac_settings(RATE, 2, 160_000)));
        audio_input.setExpectsMediaDataInRealTime(false);
        if !writer.canAddInput(&video_input) || !writer.canAddInput(&audio_input) {
            return Err(MediaError::Failed("the tracks could not be added".into()));
        }
        writer.addInput(&video_input);
        writer.addInput(&audio_input);
        if !reader.startReading() || !writer.startWriting() {
            let why = describe(writer.error().or_else(|| reader.error()), "the file could not be started");
            return Err(MediaError::Failed(why));
        }
        writer.startSessionAtSourceTime(CMTime::new(0, RATE as i32));
        let format = float_format(f64::from(RATE), 2)?;
        let (mut video_done, mut audio_done) = (false, false);
        let mut at = 0usize;
        let started = Instant::now();
        while !(video_done && audio_done) {
            let mut moved = false;
            if !video_done && video_input.isReadyForMoreMediaData() {
                match pictures_out.copyNextSampleBuffer() {
                    Some(sample) if video_input.appendSampleBuffer(&sample) => {}
                    _ => {
                        video_input.markAsFinished();
                        video_done = true;
                    }
                }
                moved = true;
            }
            if !audio_done && audio_input.isReadyForMoreMediaData() {
                let end = (at + BLOCK * 2).min(stereo.len() & !1);
                if end > at {
                    let sample = float_sample(&format, &stereo[at..end], 2, (at / 2) as i64, RATE as i32)?;
                    if !audio_input.appendSampleBuffer(&sample) {
                        audio_input.markAsFinished();
                        audio_done = true;
                    }
                    at = end;
                } else {
                    audio_input.markAsFinished();
                    audio_done = true;
                }
                moved = true;
            }
            if !moved {
                if started.elapsed() > FINISH_TIMEOUT {
                    writer.cancelWriting();
                    return Err(MediaError::Failed("the sound could not be added in time".into()));
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        if reader.status() == AVAssetReaderStatus::Failed {
            writer.cancelWriting();
            return Err(MediaError::Failed(describe(reader.error(), "the pictures could not be read")));
        }
        let (tx, rx) = mpsc::channel::<()>();
        let done = RcBlock::new(move || {
            let _ = tx.send(());
        });
        writer.finishWritingWithCompletionHandler(&done);
        rx.recv_timeout(FINISH_TIMEOUT).map_err(|_| MediaError::Failed("the file was not finished in time".into()))?;
        if writer.status() == AVAssetWriterStatus::Completed {
            Ok(())
        } else {
            Err(MediaError::Failed(describe(writer.error(), "the file could not be finished")))
        }
    }
}

/// Copies every video sample of `input` into `output` without decoding (the passthrough export
/// Swift's `RecordingRecovery` runs): a fragmented file cut off by a crash becomes a plain one.
pub fn remux(input: &Path, output: &Path) -> Result<(), MediaError> {
    // SAFETY: AVFoundation calls with retained arguments; the input is fed from this thread.
    unsafe {
        let asset = AVURLAsset::URLAssetWithURL_options(&file_url(input), None);
        let media = AVMediaTypeVideo.ok_or(MediaError::Unsupported)?;
        #[allow(deprecated)]
        let tracks = asset.tracksWithMediaType(media);
        let track = tracks.firstObject().ok_or_else(|| MediaError::Failed("the video has no pictures".into()))?;
        let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(|e| MediaError::Failed(describe(Some(e), "No reader")))?;
        let pictures = AVAssetReaderTrackOutput::initWithTrack_outputSettings(AVAssetReaderTrackOutput::alloc(), &track, None);
        let pictures_out: &AVAssetReaderOutput = &pictures;
        reader.addOutput(pictures_out);
        let file_type = AVFileTypeMPEG4.ok_or(MediaError::Unsupported)?;
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&file_url(output), file_type)
            .map_err(|e| MediaError::Failed(describe(Some(e), "Could not create the writer")))?;
        let formats = track.formatDescriptions();
        let hint = formats.firstObject().map(|f| Retained::cast_unchecked::<CMFormatDescription>(f));
        let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings_sourceFormatHint(media, None, hint.as_deref());
        input.setExpectsMediaDataInRealTime(false);
        input.setTransform(track.preferredTransform());
        if !writer.canAddInput(&input) {
            return Err(MediaError::Failed("the track could not be added".into()));
        }
        writer.addInput(&input);
        if !reader.startReading() || !writer.startWriting() {
            let why = describe(writer.error().or_else(|| reader.error()), "the file could not be started");
            return Err(MediaError::Failed(why));
        }
        writer.startSessionAtSourceTime(track.timeRange().start);
        let started = Instant::now();
        loop {
            if !input.isReadyForMoreMediaData() {
                if started.elapsed() > FINISH_TIMEOUT {
                    writer.cancelWriting();
                    return Err(MediaError::Failed("the pictures could not be copied in time".into()));
                }
                std::thread::sleep(Duration::from_micros(200));
                continue;
            }
            match pictures_out.copyNextSampleBuffer() {
                Some(sample) if input.appendSampleBuffer(&sample) => {}
                _ => break,
            }
        }
        input.markAsFinished();
        if reader.status() == AVAssetReaderStatus::Failed {
            writer.cancelWriting();
            return Err(MediaError::Failed(describe(reader.error(), "the pictures could not be read")));
        }
        let range = track.timeRange();
        writer.endSessionAtSourceTime(objc2_core_media::CMTimeAdd(range.start, range.duration));
        let (tx, rx) = mpsc::channel::<()>();
        let done = RcBlock::new(move || {
            let _ = tx.send(());
        });
        writer.finishWritingWithCompletionHandler(&done);
        rx.recv_timeout(FINISH_TIMEOUT).map_err(|_| MediaError::Failed("the file was not finished in time".into()))?;
        if writer.status() == AVAssetWriterStatus::Completed {
            Ok(())
        } else {
            Err(MediaError::Failed(describe(writer.error(), "the file could not be finished")))
        }
    }
}

pub fn host_clock_ns() -> i64 {
    // SAFETY: reading the host clock.
    unsafe { nanos(CMClockGetTime(&CMClockGetHostTimeClock())) }
}

pub fn microphones() -> Vec<Device> {
    // SAFETY: listing devices needs no access and shows no prompt (Swift `LiveMicrophoneSource.devices`).
    unsafe {
        let (Some(media), mic, external) = (AVMediaTypeAudio, AVCaptureDeviceTypeMicrophone, AVCaptureDeviceTypeExternal) else {
            return Vec::new();
        };
        let types = NSArray::from_slice(&[mic, external]);
        let session = AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &types,
            Some(media),
            AVCaptureDevicePosition::Unspecified,
        );
        session.devices().iter().map(|d| Device { id: d.uniqueID().to_string(), name: d.localizedName().to_string() }).collect()
    }
}

pub fn request_microphone_access(done: Box<dyn FnOnce(bool) + Send>) {
    let done = Mutex::new(Some(done));
    let block = RcBlock::new(move |granted: Bool| {
        if let Some(done) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            done(granted.as_bool());
        }
    });
    // SAFETY: shows the system prompt once; the block may run on any queue.
    unsafe {
        if let Some(media) = AVMediaTypeAudio {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &block);
        }
    }
}

pub struct MicIvars {
    on_packet: Mutex<Option<OnPacket>>,
    clock: Mutex<Option<Retained<CMClock>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; `MicOutput` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = MicIvars]
    struct MicOutput;

    unsafe impl NSObjectProtocol for MicOutput {}

    unsafe impl AVCaptureAudioDataOutputSampleBufferDelegate for MicOutput {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            let clock = self.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(clock) = clock else { return };
            // SAFETY: a valid sample buffer stamped on the session's clock.
            let Some(packet) = (unsafe { packet(sample, Some(&clock)) }) else { return };
            if let Some(on_packet) = self.ivars().on_packet.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                on_packet(packet);
            }
        }
    }
);

impl MicOutput {
    fn new(on_packet: OnPacket) -> Retained<MicOutput> {
        let this = MicOutput::alloc().set_ivars(MicIvars { on_packet: Mutex::new(Some(on_packet)), clock: Mutex::new(None) });
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Capture {
    session: Retained<AVCaptureSession>,
    output: Retained<MicOutput>,
    _queue: DispatchRetained<DispatchQueue>,
    name: String,
    stopped: Arc<Mutex<bool>>,
}

// SAFETY: AVCaptureSession may be started and stopped from any thread (Swift does so); the
// delegate's state is behind mutexes.
unsafe impl Send for Capture {}

impl Capture {
    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn stop(self) {
        self.halt();
    }

    fn halt(&self) {
        let mut stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        if *stopped {
            return;
        }
        *stopped = true;
        // SAFETY: stopping a running session; it returns once capture has ended.
        unsafe { self.session.stopRunning() };
        // Samples on their way see no sink once this is cleared.
        self.output.ivars().on_packet.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.halt();
    }
}

pub fn open_microphone(id: Option<&str>, on_packet: OnPacket) -> Result<Capture, CaptureError> {
    // SAFETY: AVFoundation calls with retained objects; access was read as allowed before this,
    // so creating the input shows no prompt.
    unsafe {
        let media = AVMediaTypeAudio.ok_or(CaptureError::NoDevice)?;
        let chosen = id.and_then(|id| AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)));
        let device = chosen.or_else(|| AVCaptureDevice::defaultDeviceWithMediaType(media)).ok_or(CaptureError::NoDevice)?;
        let session = AVCaptureSession::new();
        let output = AVCaptureAudioDataOutput::new();
        output.setAudioSettings(Some(&float_settings(false, None)));
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|e| CaptureError::Failed(e.localizedDescription().to_string()))?;
        if !session.canAddInput(&input) || !session.canAddOutput(&output) {
            return Err(CaptureError::Failed("the device cannot be used".into()));
        }
        session.addInput(&input);
        session.addOutput(&output);
        let delegate = MicOutput::new(on_packet);
        let queue = DispatchQueue::new("cornermark.microphone", None);
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
        *delegate.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()) = session.synchronizationClock();
        let name = device.localizedName().to_string();
        eprintln!(
            "cornermark: microphone opened name={name} id={} asked={} fallback={}",
            device.uniqueID(),
            id.unwrap_or("default"),
            id.is_some() && chosen_missing(id)
        );
        session.startRunning();
        if delegate.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            *delegate.ivars().clock.lock().unwrap_or_else(|e| e.into_inner()) = session.synchronizationClock();
        }
        Ok(Capture { session, output: delegate, _queue: queue, name, stopped: Arc::new(Mutex::new(false)) })
    }
}

/// Whether no device has `id` (the recording falls back to the default input).
fn chosen_missing(id: Option<&str>) -> bool {
    id.is_some_and(|id| !microphones().iter().any(|d| d.id == id))
}

pub fn open_system_audio(_on_packet: OnPacket) -> Result<Capture, CaptureError> {
    Err(CaptureError::Failed("on macOS the screen stream delivers the system audio".into()))
}
