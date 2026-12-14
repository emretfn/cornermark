//! Sound through Media Foundation and WASAPI: AAC M4A tracks through the sink writer (Microsoft's
//! AAC encoder takes 16-bit PCM), decoding through the source reader, the microphone and the
//! system's sound (loopback) through WASAPI shared-mode capture. Desktop apps have no microphone
//! prompt on Windows: the privacy switch is read first (`crate::audio::open_microphone`).
//!
//! The system's sound is a process loopback that leaves out Cornermark's own process tree
//! (Windows 10 2004+, `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`), so Cornermark's own
//! sounds stay out, as on macOS. Deviation (docs/windows-deviations.md): sound tracks are written
//! without fragments.

use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync, DEVICE_STATE_ACTIVE, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture, eConsole, eRender,
};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSinkWriter, IMFSourceReader, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ANY_STREAM, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_TRANSCODE_CONTAINERTYPE, MFAudioFormat_AAC, MFAudioFormat_Float, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL,
    MFMediaType_Audio, MFTranscodeContainerType_MPEG4,
};
use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IAgileObject, STGM_READ,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::Interface;
use windows::core::{HSTRING, PCWSTR};

use super::media::start;
use crate::audio::{AudioSettings, CaptureError, DecodedAudio, Device, MediaError, OnPacket, PcmPacket};
use crate::windows_record::{PcmFormat, fragments, planar, readable};

fn failed(what: &str, e: windows::core::Error) -> MediaError {
    MediaError::Failed(format!("{what}: {e}"))
}

/// A PCM or AAC audio media type.
unsafe fn audio_type(subtype: &windows::core::GUID, rate: u32, channels: u32, bits: u32) -> windows::core::Result<IMFMediaType> {
    // SAFETY: (caller) Media Foundation started; attribute writes.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
        Ok(t)
    }
}

unsafe fn pcm_type(rate: u32, channels: u32) -> windows::core::Result<IMFMediaType> {
    // SAFETY: as in `audio_type`.
    unsafe {
        let t = audio_type(&MFAudioFormat_PCM, rate, channels, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2 * channels)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 2 * channels * rate)?;
        Ok(t)
    }
}

unsafe fn aac_type(rate: u32, channels: u32, bit_rate: u32) -> windows::core::Result<IMFMediaType> {
    // SAFETY: as in `audio_type`. The encoder takes 12 000, 16 000, 20 000 or 24 000 bytes a second.
    unsafe {
        let t = audio_type(&MFAudioFormat_AAC, rate, channels, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bit_rate / 8)?;
        Ok(t)
    }
}

unsafe fn mp4_writer(path: &Path) -> Result<IMFSinkWriter, MediaError> {
    // SAFETY: (caller) Media Foundation started.
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 1).map_err(|e| failed("MFCreateAttributes", e))?;
        let attributes = attributes.ok_or(MediaError::Unsupported)?;
        attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4).map_err(|e| failed("container", e))?;
        MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attributes).map_err(|e| failed("MFCreateSinkWriterFromURL", e))
    }
}

/// Interleaved floats as 16-bit PCM bytes.
fn pcm16(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect()
}

/// Writes 16-bit PCM bytes as one sample at `time` (100 ns units) lasting `duration`.
unsafe fn write_pcm(writer: &IMFSinkWriter, stream: u32, bytes: &[u8], time: i64, duration: i64) -> Result<(), MediaError> {
    // SAFETY: (caller) a writer that began writing; the buffer is locked while it is filled.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32).map_err(|e| failed("MFCreateMemoryBuffer", e))?;
        let mut data: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None).map_err(|e| failed("Lock", e))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unlock().map_err(|e| failed("Unlock", e))?;
        buffer.SetCurrentLength(bytes.len() as u32).map_err(|e| failed("SetCurrentLength", e))?;
        let sample = MFCreateSample().map_err(|e| failed("MFCreateSample", e))?;
        sample.AddBuffer(&buffer).map_err(|e| failed("AddBuffer", e))?;
        sample.SetSampleTime(time).map_err(|e| failed("SetSampleTime", e))?;
        sample.SetSampleDuration(duration).map_err(|e| failed("SetSampleDuration", e))?;
        writer.WriteSample(stream, &sample).map_err(|e| failed("WriteSample", e))
    }
}

pub struct Writer {
    writer: IMFSinkWriter,
    stream: u32,
    rate: u32,
    channels: u32,
    written: i64,
    path: std::path::PathBuf,
}

// SAFETY: the sink writer is free-threaded; `AacWriter` uses it from one thread at a time.
unsafe impl Send for Writer {}

impl Writer {
    pub fn create(path: &Path, s: &AudioSettings) -> Result<Writer, MediaError> {
        start()?;
        let _ = std::fs::remove_file(path);
        // SAFETY: Media Foundation calls with valid types.
        unsafe {
            let writer = mp4_writer(path)?;
            let out = aac_type(s.rate, s.channels, s.bit_rate).map_err(|e| failed("output type", e))?;
            let stream = writer.AddStream(&out).map_err(|e| failed("AddStream", e))?;
            let input = pcm_type(s.rate, s.channels).map_err(|e| failed("input type", e))?;
            writer.SetInputMediaType(stream, &input, None).map_err(|e| failed("SetInputMediaType", e))?;
            writer.BeginWriting().map_err(|e| failed("BeginWriting", e))?;
            Ok(Writer { writer, stream, rate: s.rate, channels: s.channels, written: 0, path: path.to_path_buf() })
        }
    }

    pub fn append(&mut self, interleaved: &[f32]) -> Result<(), MediaError> {
        let frames = (interleaved.len() / self.channels.max(1) as usize) as i64;
        if frames == 0 {
            return Ok(());
        }
        let rate = i64::from(self.rate);
        let (time, end) = (self.written * 10_000_000 / rate, (self.written + frames) * 10_000_000 / rate);
        // SAFETY: a writer that began writing.
        unsafe { write_pcm(&self.writer, self.stream, &pcm16(interleaved), time, end - time)? };
        self.written += frames;
        Ok(())
    }

    pub fn finish(self) -> Result<(), MediaError> {
        // SAFETY: finishing a writer that began writing.
        unsafe { self.writer.Finalize() }.map_err(|e| failed("Finalize", e))
    }

    pub fn cancel(self) {
        let path = self.path.clone();
        drop(self);
        let _ = std::fs::remove_file(path);
    }
}

unsafe fn reader(path: &Path) -> Result<IMFSourceReader, MediaError> {
    // SAFETY: (caller) Media Foundation started.
    unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).map_err(|e| failed("MFCreateSourceReaderFromURL", e)) }
}

/// The bytes of a sample, contiguous.
unsafe fn sample_bytes(sample: &windows::Win32::Media::MediaFoundation::IMFSample) -> Result<Vec<u8>, MediaError> {
    // SAFETY: (caller) a valid sample; the buffer is read while locked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().map_err(|e| failed("ConvertToContiguousBuffer", e))?;
        let (mut data, mut length): (*mut u8, u32) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut length)).map_err(|e| failed("Lock", e))?;
        let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
        buffer.Unlock().map_err(|e| failed("Unlock", e))?;
        Ok(bytes)
    }
}

pub fn read_audio(path: &Path) -> Result<DecodedAudio, MediaError> {
    start()?;
    let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    // SAFETY: Media Foundation calls; sample bytes are copied out while locked.
    unsafe {
        let reader = reader(path)?;
        let native = reader.GetNativeMediaType(stream, 0).map_err(|e| failed("no sound track", e))?;
        let is_aac = native.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|g| g == MFAudioFormat_AAC);
        let wanted = MFCreateMediaType().map_err(|e| failed("MFCreateMediaType", e))?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(|e| failed("type", e))?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float).map_err(|e| failed("type", e))?;
        reader.SetCurrentMediaType(stream, None, &wanted).map_err(|e| failed("SetCurrentMediaType", e))?;
        let current = reader.GetCurrentMediaType(stream).map_err(|e| failed("GetCurrentMediaType", e))?;
        let rate = current.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48_000);
        let count = current.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1) as usize;
        let mut channels = vec![Vec::new(); count];
        loop {
            let (mut flags, mut sample) = (0u32, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(|e| failed("ReadSample", e))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let bytes = sample_bytes(&sample)?;
            for (i, v) in bytes.as_chunks::<4>().0.iter().enumerate() {
                channels[i % count].push(f32::from_le_bytes(*v));
            }
        }
        Ok(DecodedAudio { rate: f64::from(rate), channels, is_aac })
    }
}

/// Copies every track of `input` as it is (no re-encoding) into a new plain MP4 at `output`:
/// the counterpart of AVFoundation's passthrough export.
pub(super) fn passthrough(input: &Path, output: &Path) -> Result<(), MediaError> {
    start()?;
    // SAFETY: Media Foundation calls with valid interfaces; samples are passed on as read.
    unsafe {
        let reader = reader(input)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(|e| failed("SetStreamSelection", e))?;
        let writer = mp4_writer(output)?;
        let mut tracks: Vec<Option<u32>> = Vec::new();
        for i in 0u32.. {
            let Ok(native) = reader.GetNativeMediaType(i, 0) else { break };
            let added = reader.SetStreamSelection(i, true).and_then(|()| reader.SetCurrentMediaType(i, None, &native)).and_then(|()| {
                let out = writer.AddStream(&native)?;
                writer.SetInputMediaType(out, &native, None).map(|()| out)
            });
            if added.is_err() {
                let _ = reader.SetStreamSelection(i, false);
            }
            tracks.push(added.ok());
        }
        let open = tracks.iter().filter(|t| t.is_some()).count();
        if open == 0 {
            drop(writer);
            let _ = std::fs::remove_file(output);
            return Err(MediaError::Failed("No track can be copied".into()));
        }
        writer.BeginWriting().map_err(|e| failed("BeginWriting", e))?;
        let mut ended = 0;
        while ended < open {
            let (mut index, mut flags, mut sample) = (0u32, 0u32, None);
            reader
                .ReadSample(MF_SOURCE_READER_ANY_STREAM.0 as u32, 0, Some(&mut index), Some(&mut flags), None, Some(&mut sample))
                .map_err(|e| failed("ReadSample", e))?;
            if let (Some(sample), Some(Some(out))) = (sample, tracks.get(index as usize)) {
                undo_truncation(&sample);
                writer.WriteSample(*out, &sample).map_err(|e| failed("WriteSample", e))?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                ended += 1;
            }
        }
        writer.Finalize().map_err(|e| failed("Finalize", e))
    }
}

/// A sibling of `path` hidden by its leading dot, for a file being rewritten.
fn beside(path: &Path, what: &str) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{what}.mp4"))
}

/// Rewrites a fragmented MP4 in place as a plain one.
pub(super) fn plain(path: &Path) -> Result<(), MediaError> {
    let temp = beside(path, "plain");
    let done = passthrough(path, &temp).and_then(|()| std::fs::rename(&temp, path).map_err(|e| MediaError::Failed(e.to_string())));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// A recording cut off by a crash: its whole fragments ([`fragments`]) are copied into a plain
/// `output`. A file without fragments is complete when it opens, and is copied as it is.
/// A sample read back has its time and length cut down to 100 ns (a frame of 1000/30000 s reads
/// as 333333); written again as they are, the MP4 sink cuts them down once more in its own time
/// scale and the copy comes out a unit short (a one-second film lasts 0.99997 s). One more
/// 100 ns puts each back on its own unit there, which the sink then keeps.
fn undo_truncation(sample: &windows::Win32::Media::MediaFoundation::IMFSample) {
    // SAFETY: plain reads and writes of a live sample's time and length.
    unsafe {
        if let Ok(t) = sample.GetSampleTime()
            && t >= 0
        {
            let _ = sample.SetSampleTime(t + 1);
        }
        if let Ok(d) = sample.GetSampleDuration()
            && d > 0
        {
            let _ = sample.SetSampleDuration(d + 1);
        }
    }
}

pub fn remux(input: &Path, output: &Path) -> Result<(), MediaError> {
    let io = |e: std::io::Error| MediaError::Failed(e.to_string());
    let mut file = std::fs::File::open(input).map_err(io)?;
    let found = fragments(&mut file).map_err(io)?;
    if found.fragments == 0 {
        drop(file);
        crate::media::video_info(input)?;
        return std::fs::copy(input, output).map(|_| ()).map_err(io);
    }
    if !found.has_moov {
        return Err(MediaError::Failed("The file has no movie header".into()));
    }
    let whole = beside(input, "whole");
    let copied = file
        .seek(std::io::SeekFrom::Start(0))
        .and_then(|_| std::fs::File::create(&whole))
        .and_then(|mut out| std::io::copy(&mut (&mut file).take(found.complete), &mut out));
    drop(file);
    let done = copied.map_err(io).and_then(|_| passthrough(&whole, output));
    let _ = std::fs::remove_file(&whole);
    done
}

pub fn mux(video: &Path, stereo: &[f32], output: &Path) -> Result<(), MediaError> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 4800;
    start()?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // SAFETY: Media Foundation calls with valid interfaces; the pictures are passed through as read.
    unsafe {
        let reader = reader(video)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(|e| failed("SetStreamSelection", e))?;
        reader.SetStreamSelection(stream, true).map_err(|e| failed("SetStreamSelection", e))?;
        let native = reader.GetNativeMediaType(stream, 0).map_err(|e| failed("the video has no pictures", e))?;
        reader.SetCurrentMediaType(stream, None, &native).map_err(|e| failed("SetCurrentMediaType", e))?;
        let writer = mp4_writer(output)?;
        let pictures = writer.AddStream(&native).map_err(|e| failed("AddStream video", e))?;
        writer.SetInputMediaType(pictures, &native, None).map_err(|e| failed("SetInputMediaType video", e))?;
        let sound =
            writer.AddStream(&aac_type(RATE, 2, 160_000).map_err(|e| failed("aac", e))?).map_err(|e| failed("AddStream audio", e))?;
        writer
            .SetInputMediaType(sound, &pcm_type(RATE, 2).map_err(|e| failed("pcm", e))?, None)
            .map_err(|e| failed("SetInputMediaType audio", e))?;
        writer.BeginWriting().map_err(|e| failed("BeginWriting", e))?;
        let frames = stereo.len() / 2;
        let mut at = 0usize;
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            reader
                .ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))
                .map_err(|e| failed("ReadSample", e))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            // Sound up to this picture's time goes in first, so the two tracks interleave.
            let until = ((time.max(0) as u128 * u128::from(RATE) / 10_000_000) as usize).min(frames);
            while at < until {
                let end = (at + BLOCK).min(frames);
                let (t, e) = (at as i64 * 10_000_000 / i64::from(RATE), end as i64 * 10_000_000 / i64::from(RATE));
                write_pcm(&writer, sound, &pcm16(&stereo[at * 2..end * 2]), t, e - t)?;
                at = end;
            }
            undo_truncation(&sample);
            writer.WriteSample(pictures, &sample).map_err(|e| failed("WriteSample video", e))?;
        }
        while at < frames {
            let end = (at + BLOCK).min(frames);
            let (t, e) = (at as i64 * 10_000_000 / i64::from(RATE), end as i64 * 10_000_000 / i64::from(RATE));
            write_pcm(&writer, sound, &pcm16(&stereo[at * 2..end * 2]), t, e - t)?;
            at = end;
        }
        writer.Finalize().map_err(|e| failed("Finalize", e))
    }
}

pub fn host_clock_ns() -> i64 {
    let (mut count, mut frequency) = (0i64, 1i64);
    // SAFETY: plain reads of the performance counter.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    (i128::from(count) * 1_000_000_000 / i128::from(frequency.max(1))) as i64
}

fn com() {
    // SAFETY: COM on this thread; an apartment already set up answers RPC_E_CHANGED_MODE, which is fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

unsafe fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    // SAFETY: (caller) COM initialized.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

unsafe fn device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: (caller) a valid device; the string is freed after copying.
    unsafe {
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        text
    }
}

unsafe fn device_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: (caller) a valid device; property reads, the string freed after copying.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        name
    }
}

pub fn microphones() -> Vec<Device> {
    com();
    // SAFETY: listing endpoints needs no permission.
    unsafe {
        let Ok(e) = enumerator() else { return Vec::new() };
        let Ok(list) = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return Vec::new() };
        let count = list.GetCount().unwrap_or(0);
        (0..count)
            .filter_map(|i| list.Item(i).ok())
            .filter_map(|d| Some(Device { id: device_id(&d)?, name: device_name(&d).unwrap_or_default() }))
            .collect()
    }
}

pub fn request_microphone_access(done: Box<dyn FnOnce(bool) + Send>) {
    done(crate::microphone_access() == crate::DeviceAccess::Allowed)
}

pub struct Capture {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    name: String,
}

impl Capture {
    pub fn name(&self) -> String {
        self.name.clone()
    }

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

impl Drop for Capture {
    fn drop(&mut self) {
        self.halt();
    }
}

unsafe fn format_of(f: *const WAVEFORMATEX) -> PcmFormat {
    // SAFETY: (caller) the mix format WASAPI handed out; an extensible one is read as such.
    unsafe {
        let base = std::ptr::read_unaligned(f);
        let float = match base.wFormatTag {
            3 => true,
            0xFFFE => {
                let ext = std::ptr::read_unaligned(f as *const WAVEFORMATEXTENSIBLE);
                let sub = ext.SubFormat;
                sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        };
        PcmFormat { channels: usize::from(base.nChannels.max(1)), float, bits: base.wBitsPerSample }
    }
}

/// Opens the input `device` in shared mode and reads it on a thread of its own.
fn open(device: IMMDevice, on_packet: OnPacket) -> Result<Capture, CaptureError> {
    let fail = |e: windows::core::Error| CaptureError::Failed(e.to_string());
    // SAFETY: WASAPI calls on an activated client; the mix format is freed after it is read.
    let (client, format, rate, name) = unsafe {
        let name = device_name(&device).unwrap_or_default();
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(fail)?;
        let mix = client.GetMixFormat().map_err(fail)?;
        let format = format_of(mix);
        let rate = std::ptr::read_unaligned(mix).nSamplesPerSec;
        let initialized = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, mix, None);
        CoTaskMemFree(Some(mix as *const _));
        initialized.map_err(fail)?;
        (client, format, rate, name)
    };
    read_on_thread(client, format, rate, name, on_packet)
}

/// Tells the waiting thread that an asynchronous activation finished. Agile, as the API asks.
#[windows::core::implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Activated(std::sync::mpsc::SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _operation: windows::core::Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

impl windows::Win32::System::Com::IAgileObject_Impl for Activated_Impl {}

/// The format the process loopback is asked for (it has no mix format of its own): 48 kHz
/// stereo 32-bit float, which WASAPI converts to.
const LOOPBACK_RATE: u32 = 48_000;

/// Everything the default output plays except this process tree's sounds.
fn open_process_loopback(on_packet: OnPacket) -> Result<Capture, CaptureError> {
    let fail = |e: windows::core::Error| CaptureError::Failed(e.to_string());
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                // SAFETY: a plain read of this process' id.
                TargetProcessId: unsafe { GetCurrentProcessId() },
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let mut blob = PROPVARIANT::default();
    // SAFETY: the PROPVARIANT points at `params`, which outlives the activation below; it is a
    // blob, so nothing is freed when it goes.
    unsafe {
        let inner = &mut *blob.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob =
            BLOB { cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw mut params).cast::<u8>() };
    }
    let (done, finished) = std::sync::mpsc::sync_channel(1);
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
    // SAFETY: COM calls; the activation result is read once the handler said it finished.
    let client: IAudioClient = unsafe {
        let operation =
            ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&raw const blob), &handler)
                .map_err(fail)?;
        finished.recv_timeout(Duration::from_secs(5)).map_err(|_| CaptureError::Failed("process loopback did not activate".into()))?;
        let (mut result, mut activated) = (windows::core::HRESULT(0), None);
        operation.GetActivateResult(&mut result, &mut activated).map_err(fail)?;
        result.ok().map_err(fail)?;
        activated.ok_or(CaptureError::NoDevice)?.cast().map_err(fail)?
    };
    let channels = 2u16;
    let wave = WAVEFORMATEX {
        wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
        nChannels: channels,
        nSamplesPerSec: LOOPBACK_RATE,
        nAvgBytesPerSec: LOOPBACK_RATE * u32::from(channels) * 4,
        nBlockAlign: channels * 4,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    // SAFETY: WASAPI initialisation with a format that lives across the call.
    unsafe {
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                1_000_000,
                0,
                &wave,
                None,
            )
            .map_err(fail)?;
    }
    let format = PcmFormat { channels: usize::from(channels), float: true, bits: 32 };
    read_on_thread(client, format, LOOPBACK_RATE, String::new(), on_packet)
}

/// Starts `client` and hands its packets to `on_packet` from a thread of its own.
fn read_on_thread(client: IAudioClient, format: PcmFormat, rate: u32, name: String, on_packet: OnPacket) -> Result<Capture, CaptureError> {
    if !readable(format) {
        return Err(CaptureError::Failed(format!("the device's format ({} bits) cannot be read", format.bits)));
    }
    struct Moved(IAudioClient);
    // SAFETY: the client was made in the multithreaded apartment and is used by one thread at a time.
    unsafe impl Send for Moved {}
    let moved = Moved(client);
    let running = Arc::new(AtomicBool::new(true));
    let alive = running.clone();
    let thread = std::thread::spawn(move || {
        com();
        // The whole wrapper moves in, not just its field (closures capture fields apart).
        let whole = moved;
        let client = whole.0;
        // SAFETY: WASAPI calls on this thread; each buffer is read before it is released.
        unsafe {
            let Ok(capture) = client.GetService::<IAudioCaptureClient>() else { return };
            if client.Start().is_err() {
                return;
            }
            while alive.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
                while let Ok(size) = capture.GetNextPacketSize() {
                    if size == 0 {
                        break;
                    }
                    let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                    if capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc)).is_err() {
                        break;
                    }
                    let count = frames as usize;
                    let channels = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        vec![vec![0.0; count]; format.channels]
                    } else {
                        let bytes = std::slice::from_raw_parts(data, count * format.channels * usize::from(format.bits / 8));
                        planar(bytes, format, count)
                    };
                    let _ = capture.ReleaseBuffer(frames);
                    if count > 0 {
                        // The QPC position is in 100 ns units, on the host clock; a source that
                        // gives none is timed when it is read.
                        let time_ns = if qpc == 0 { host_clock_ns() } else { qpc as i64 * 100 };
                        on_packet(PcmPacket { time_ns, rate: f64::from(rate), channels });
                    }
                }
            }
            let _ = client.Stop();
        }
    });
    Ok(Capture { running, thread: Some(thread), name })
}

pub fn open_microphone(id: Option<&str>, on_packet: OnPacket) -> Result<Capture, CaptureError> {
    com();
    // SAFETY: COM calls; an unknown id falls back to the default input (Swift).
    let device = unsafe {
        let e = enumerator().map_err(|e| CaptureError::Failed(e.to_string()))?;
        let chosen = id.and_then(|id| e.GetDevice(PCWSTR(HSTRING::from(id).as_ptr())).ok());
        match chosen {
            Some(d) => d,
            None => e.GetDefaultAudioEndpoint(eCapture, eConsole).map_err(|_| CaptureError::NoDevice)?,
        }
    };
    open(device, on_packet)
}

pub fn open_system_audio(on_packet: OnPacket) -> Result<Capture, CaptureError> {
    com();
    let name = {
        // SAFETY: COM calls; the name is only for the log.
        unsafe { enumerator().ok().and_then(|e| e.GetDefaultAudioEndpoint(eRender, eConsole).ok()).and_then(|d| device_name(&d)) }
    };
    let mut capture = open_process_loopback(on_packet)?;
    capture.name = name.unwrap_or_default();
    Ok(capture)
}

// MARK: Output

/// Windows has no system voice isolation: Noise removal runs RNNoise instead
/// (`cornermark_record::rnnoise`, W4), so this is never made.
pub enum SoundIsolation {}

impl SoundIsolation {
    pub fn available() -> bool {
        false
    }
    pub fn new(_channels: usize, _rate: f64, _max_frames: usize) -> Result<SoundIsolation, MediaError> {
        Err(MediaError::Unsupported)
    }
    pub fn latency(&self) -> usize {
        match *self {}
    }
    pub fn feed(&mut self, _channels: &[&[f32]]) {
        match *self {}
    }
    pub fn render(&mut self, _frames: usize, _out: &mut [Vec<f32>]) -> bool {
        match *self {}
    }
}

/// Sound on the default output device through WASAPI shared-mode render, fed from a thread of
/// its own every 10 ms. Windows converts the stereo float stream to the device's own format.
pub struct Output {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Output {
    pub fn open(rate: u32, mut render: crate::audio::RenderSound) -> Result<Output, MediaError> {
        use windows::Win32::Media::Audio::{
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioRenderClient,
        };
        let fail = |e: windows::core::Error| MediaError::Failed(e.to_string());
        com();
        let format = WAVEFORMATEX {
            wFormatTag: windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 2,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // SAFETY: COM calls on an activated client of the default output; the format outlives
        // the call that copies it.
        let client = unsafe {
            let e = enumerator().map_err(fail)?;
            let device = e.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| MediaError::Failed("no output device".into()))?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(fail)?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // 100 ms of buffer, in 100 ns units.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &format, None).map_err(fail)?;
            client
        };
        struct Moved(IAudioClient);
        // SAFETY: the client was made in the multithreaded apartment and is used by one thread at a time.
        unsafe impl Send for Moved {}
        let moved = Moved(client);
        let running = Arc::new(AtomicBool::new(true));
        let alive = running.clone();
        let thread = std::thread::spawn(move || {
            com();
            let whole = moved;
            let client = whole.0;
            // SAFETY: WASAPI calls on this thread; each buffer is written whole before it is released.
            unsafe {
                let Ok(out) = client.GetService::<IAudioRenderClient>() else { return };
                let Ok(size) = client.GetBufferSize() else { return };
                let mut scratch = vec![0.0f32; size as usize * 2];
                // The buffer starts full of silence, so the device has something before the first fill.
                if let Ok(data) = out.GetBuffer(size)
                    && !data.is_null()
                {
                    std::ptr::write_bytes(data, 0, size as usize * 8);
                    let _ = out.ReleaseBuffer(size, 0);
                }
                if client.Start().is_err() {
                    return;
                }
                while alive.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                    let Ok(padding) = client.GetCurrentPadding() else { break };
                    let free = size.saturating_sub(padding);
                    if free == 0 {
                        continue;
                    }
                    let samples = &mut scratch[..free as usize * 2];
                    render(samples);
                    let Ok(data) = out.GetBuffer(free) else { continue };
                    if data.is_null() {
                        continue;
                    }
                    std::ptr::copy_nonoverlapping(samples.as_ptr() as *const u8, data, samples.len() * 4);
                    let _ = out.ReleaseBuffer(free, 0);
                }
                let _ = client.Stop();
            }
        });
        Ok(Output { running, thread: Some(thread) })
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
