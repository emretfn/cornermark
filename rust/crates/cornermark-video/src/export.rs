//! The export pipeline (Swift `VideoExporter`): every frame of the finished video drawn by the
//! [`Compositor`] and encoded by the system's H.264 encoder (VideoToolbox through AVFoundation
//! on macOS, Media Foundation on Windows: hardware where there is one, else the system's software
//! encoder), with the recording's sound tracks mixed into one track, cut by the same clips.
//!
//! Three threads, each bounded so a slow stage holds the others up instead of filling memory:
//!
//! ```text
//! decode (frames::FrameReader) ──picture──▶ this thread: compositor draw + read back ──BGRA──▶ encode (Mp4Writer)
//! ```
//!
//! Frames come back to the CPU once, as BGRA, for the encoder. A zero-copy path (an IOSurface or
//! D3D11 texture the encoder reads) would replace [`Compositor::read_into`] and the encoder's
//! copy; the stages around it stay.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cornermark_core::frame_state::frame_state;
use cornermark_core::motion_blur::frame_samples;
use cornermark_core::project::RecordingProject;
use cornermark_core::video_export::{ExportPlan, ExportSettings};
use cornermark_platform::audio as platform_audio;
use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_render::Image;

use crate::compositor::{Compositor, PendingRead, PixelOrder, READS_IN_FLIGHT};
use crate::frames::{CameraFeed, FrameReader};
use crate::gpu::Gpu;

#[derive(Clone, Debug, PartialEq)]
pub enum ExportError {
    /// The project's video is missing.
    NoVideo,
    /// The source could not be decoded.
    Decoder(String),
    /// The encoder or the file writer failed.
    Writer(String),
    Cancelled,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::NoVideo => f.write_str("noVideo"),
            ExportError::Decoder(m) => write!(f, "decoder({m})"),
            ExportError::Writer(m) => write!(f, "writer({m})"),
            ExportError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for ExportError {}

/// What an export wrote (Swift `ExportReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportReport {
    pub path: PathBuf,
    pub plan: ExportPlan,
    pub frames_written: i64,
    /// Read back from the finished file.
    pub duration: f64,
    pub bytes: u64,
    /// Wall time of the whole export.
    pub render_seconds: f64,
    /// The recording's sound, mixed into the file's one sound track.
    pub has_audio: bool,
    /// The GPU that drew the frames.
    pub gpu: String,
    /// Frames motion blur averaged from several drawings (Swift `blurredFrames`).
    pub blurred_frames: i64,
}

/// The added background picture of an image fill, read from the project folder.
pub fn background_picture(project: &RecordingProject, folder: &Path) -> Option<Image> {
    let name = project.edits.background.image.as_deref()?;
    if name.contains('/') || name.contains('\\') {
        return None;
    }
    let bytes = std::fs::read(folder.join(name)).ok()?;
    let decoded = cornermark_platform::decode_image(&bytes)?;
    Some(Image::new(decoded.width, decoded.height, decoded.rgba))
}

/// Exports `project` (whose files are in `folder`) to `output`, replacing nothing: the file is
/// written in a scratch folder beside `output` and moved there at the end. `progress` hears the
/// share of frames written (0…1); setting `cancel` stops the export and leaves no file.
pub fn export(
    gpu: &Gpu,
    project: &RecordingProject,
    folder: &Path,
    settings: ExportSettings,
    output: &Path,
    progress: &dyn Fn(f64),
    cancel: &AtomicBool,
) -> Result<ExportReport, ExportError> {
    let started = Instant::now();
    let video = folder.join(&project.source.video);
    if project.source.video.is_empty() || !video.is_file() {
        return Err(ExportError::NoVideo);
    }
    let source_bytes = std::fs::metadata(&video).ok().map(|m| m.len() as i64);
    let plan = ExportPlan::new(project, settings, source_bytes);
    let parent = output.parent().unwrap_or(Path::new("."));
    let scratch = parent.join(format!(".export-{}", cornermark_core::capture_store::new_id()));
    std::fs::create_dir_all(&scratch).map_err(|e| ExportError::Writer(e.to_string()))?;
    let result = run(gpu, project, folder, &video, &plan, &scratch, output, progress, cancel);
    let _ = std::fs::remove_dir_all(&scratch);
    let (has_audio, bytes, blurred_frames) = result?;
    let duration = media::video_info(output).map(|i| i.duration_ns as f64 / 1e9).unwrap_or(plan.duration());
    Ok(ExportReport {
        path: output.to_path_buf(),
        plan,
        frames_written: plan.frame_count,
        duration,
        bytes,
        render_seconds: started.elapsed().as_secs_f64(),
        has_audio,
        gpu: gpu.name.to_string(),
        blurred_frames,
    })
}

#[allow(clippy::too_many_arguments)]
fn run(
    gpu: &Gpu,
    project: &RecordingProject,
    folder: &Path,
    video: &Path,
    plan: &ExportPlan,
    scratch: &Path,
    output: &Path,
    progress: &dyn Fn(f64),
    cancel: &AtomicBool,
) -> Result<(bool, u64, i64), ExportError> {
    let name = output.file_name().map_or_else(|| "export.mp4".into(), |n| n.to_owned());
    let pictures = scratch.join("pictures.mp4");
    let (w, h) = (plan.width as u32, plan.height as u32);
    let settings = VideoSettings {
        width: w,
        height: h,
        fps: plan.fps as u32,
        bit_rate: plan.bit_rate as u64,
        real_time: false,
        fragment_seconds: None,
    };
    let writer = Mp4Writer::create(&pictures, &settings).map_err(|e| ExportError::Writer(e.to_string()))?;

    // The encoder's thread takes frames in order; spent buffers come back for the next frames.
    let (to_encoder, frames) = mpsc::sync_channel::<Arc<[u8]>>(3);
    let (spent_tx, spent) = mpsc::channel::<Arc<[u8]>>();
    let fps = plan.fps;
    let frame_ns = move |k: i64| k * 1_000_000_000 / fps;
    let count = plan.frame_count;
    let encoder = std::thread::Builder::new()
        .name("export.encode".into())
        .spawn(move || -> Result<Mp4Writer, ExportError> {
            let mut writer = writer;
            for (k, bgra) in (0i64..).zip(frames) {
                let waited = Instant::now();
                while !writer.is_ready() {
                    if waited.elapsed() > Duration::from_secs(10) {
                        return Err(ExportError::Writer("the encoder took no frame for 10 s".into()));
                    }
                    std::thread::sleep(Duration::from_micros(200));
                }
                let frame = Pixels::Bgra(BgraFrame { width: w, height: h, stride: w as usize * 4, data: bgra });
                writer.append(&frame, frame_ns(k)).map_err(|e| ExportError::Writer(e.to_string()))?;
                if let Pixels::Bgra(frame) = frame {
                    let _ = spent_tx.send(frame.data);
                }
            }
            Ok(writer)
        })
        .map_err(|e| ExportError::Writer(e.to_string()))?;

    let drawn = draw_frames(gpu, project, folder, video, plan, &to_encoder, &spent, progress, cancel);
    drop(to_encoder);
    let writer = encoder.join().map_err(|_| ExportError::Writer("the encoder stopped".into()))?;
    let (writer, blurred) = match (drawn, writer) {
        (Ok(blurred), Ok(writer)) => (writer, blurred),
        (Err(e), Ok(writer)) => {
            writer.cancel();
            return Err(e);
        }
        (_, Err(e)) => return Err(e),
    };
    writer.finish(frame_ns(count)).map_err(|e| ExportError::Writer(e.to_string()))?;
    if cancel.load(Ordering::Relaxed) {
        return Err(ExportError::Cancelled);
    }

    let finished = scratch.join(&name);
    let sound = mix(project, folder, video, plan.duration());
    let has_audio = match &sound {
        Some(stereo) => {
            platform_audio::mux(&pictures, stereo, &finished).map_err(|e| ExportError::Writer(e.to_string()))?;
            true
        }
        None => {
            std::fs::rename(&pictures, &finished).map_err(|e| ExportError::Writer(e.to_string()))?;
            false
        }
    };
    let bytes = std::fs::metadata(&finished).map(|m| m.len()).unwrap_or(0);
    std::fs::rename(&finished, output).map_err(|e| ExportError::Writer(e.to_string()))?;
    Ok((has_audio, bytes, blurred))
}

/// Walks the frames in order: reads the source picture each shows, draws it, and hands it on.
/// Two frames are on their way back from the GPU while the next is drawn.
#[allow(clippy::too_many_arguments)]
fn draw_frames(
    gpu: &Gpu,
    project: &RecordingProject,
    folder: &Path,
    video: &Path,
    plan: &ExportPlan,
    to_encoder: &mpsc::SyncSender<Arc<[u8]>>,
    spent: &mpsc::Receiver<Arc<[u8]>>,
    progress: &dyn Fn(f64),
    cancel: &AtomicBool,
) -> Result<i64, ExportError> {
    let picture = background_picture(project, folder);
    let mut compositor = Compositor::new(gpu, project, plan.width as u32, plan.height as u32, picture.as_ref(), PixelOrder::Bgra);
    let size = plan.width as usize * plan.height as usize * 4;
    let timeline = project.timeline();
    let mut reader: Option<(usize, FrameReader)> = None;
    let mut camera = CameraFeed::new(project, folder);
    // The picture on the GPU: (clip, its time), so a still stretch uploads it once.
    let mut shown: Option<(usize, f64)> = None;
    let mut reads: VecDeque<PendingRead> = VecDeque::new();
    let mut written = 0i64;
    let mut blurred = 0i64;
    let mut reported = -1;
    // Movement is measured in pixels of the recording as drawn (Swift `frameRect.width`).
    let pixels_across = compositor.placement().frame().width();
    let mut send = |compositor: &mut Compositor, pending: PendingRead| -> bool {
        // A buffer the encoder gave back, or a new one while the first frames fill the pipeline.
        let mut buffer: Arc<[u8]> = spent.try_recv().ok().filter(|b| b.len() == size).unwrap_or_else(|| vec![0u8; size].into());
        match Arc::get_mut(&mut buffer) {
            Some(bytes) => compositor.finish_read(pending, bytes),
            None => {
                let mut bytes = vec![0u8; size];
                compositor.finish_read(pending, &mut bytes);
                buffer = bytes.into();
            }
        }
        written += 1;
        let percent = written * 100 / plan.frame_count;
        if percent != reported {
            reported = percent;
            progress(written as f64 / plan.frame_count as f64);
        }
        // A closed channel means the encoder stopped; its error is the one to report.
        to_encoder.send(buffer).is_ok()
    };
    for k in 0..plan.frame_count {
        if cancel.load(Ordering::Relaxed) {
            return Err(ExportError::Cancelled);
        }
        let t = plan.time_of_frame(k);
        let samples = frame_samples(project, t, plan.fps, pixels_across);
        let state = samples[0].clone();
        let clip = timeline.clip_index(t);
        if reader.as_ref().is_none_or(|(c, _)| *c != clip) {
            reader = Some((clip, FrameReader::new(video, timeline.clips[clip].start)));
        }
        let (_, frames) = reader.as_mut().expect("a reader");
        if let Some(p) = frames.picture_at(state.source_time) {
            if shown != Some((clip, p.time)) {
                shown = Some((clip, p.time));
                compositor.set_source(p.source());
            }
        } else if let Some(e) = frames.failure() {
            return Err(ExportError::Decoder(e.to_string()));
        } else if shown.is_none() {
            return Err(ExportError::Decoder("the video holds no picture".into()));
        }
        camera.feed(&mut compositor, &state, clip, timeline.clips[clip].start);
        if samples.len() > 1 {
            blurred += 1;
        }
        compositor.draw_samples(&samples);
        reads.push_back(compositor.queue_read());
        if reads.len() >= READS_IN_FLIGHT - 1 && !send(&mut compositor, reads.pop_front().expect("a read")) {
            return Ok(blurred);
        }
    }
    while let Some(pending) = reads.pop_front() {
        if !send(&mut compositor, pending) {
            return Ok(blurred);
        }
    }
    Ok(blurred)
}

/// The finished video's frame at `output_time` as one picture at the export's original size
/// (Swift `VideoExporter.frame`): the same drawing, and the recording and camera read the same way,
/// as the frame an export writes at that moment. The sharp frame, since a still has no shutter.
/// Straight RGBA (the frame is opaque).
pub fn frame(gpu: &Gpu, project: &RecordingProject, folder: &Path, output_time: f64) -> Result<Image, ExportError> {
    let video = folder.join(&project.source.video);
    if project.source.video.is_empty() || !video.is_file() {
        return Err(ExportError::NoVideo);
    }
    let plan = ExportPlan::new(project, ExportSettings::default(), None);
    let t = output_time.clamp(0.0, project.output_duration().max(0.0));
    let state = frame_state(project, t);
    let timeline = project.timeline();
    let clip = timeline.clip_index(t);
    // The reader starts shortly before the moment rather than at the clip's start, so a late
    // frame does not decode the whole clip.
    let start = timeline.clips[clip].start.max(state.source_time - 1.0);
    let picture = background_picture(project, folder);
    let (w, h) = (plan.width as u32, plan.height as u32);
    let mut compositor = Compositor::new(gpu, project, w, h, picture.as_ref(), PixelOrder::Rgba);
    let mut frames = FrameReader::new(&video, start);
    match frames.picture_at(state.source_time) {
        Some(p) => compositor.set_source(p.source()),
        None => {
            return Err(ExportError::Decoder(frames.failure().map_or_else(|| "the video holds no picture".into(), |e| e.to_string())));
        }
    }
    CameraFeed::new(project, folder).feed(&mut compositor, &state, clip, start);
    compositor.draw(&state);
    let mut rgba = Vec::new();
    compositor.read_into(&mut rgba);
    Ok(Image::new(w, h, rgba))
}

/// The recording's sound (Swift `AudioMixReader`): the video file's own sound (a video opened
/// from a file has some) and each recorded track at its Track level, a track that is off left
/// out, cut by the clips and laid back to back, 48 kHz stereo, `seconds` long. `None` without
/// any sound. Voice cleanup on the Microphone track is V5/V6's.
pub fn mix(project: &RecordingProject, folder: &Path, video: &Path, seconds: f64) -> Option<Vec<f32>> {
    let audio = &project.edits.audio;
    let mut files: Vec<(PathBuf, f64)> = vec![(video.to_path_buf(), 1.0)];
    if let Some(m) = &project.source.microphone {
        files.push((folder.join(m), audio.microphone.gain()));
    }
    if let Some(s) = &project.source.system_audio {
        files.push((folder.join(s), audio.system_audio.gain()));
    }
    const RATE: f64 = cornermark_record::mix::RATE;
    let frames = (seconds * RATE).round().max(0.0) as usize;
    let mut out = vec![0.0f32; frames * 2];
    let mut any = false;
    for (file, gain) in files {
        let Ok(track) = platform_audio::read_audio(&file) else { continue };
        if track.channels.is_empty() || track.frames() == 0 {
            continue;
        }
        any = true;
        if gain <= 0.0 {
            continue;
        }
        let length = track.frames() as f64 / track.rate;
        let whole = cornermark_record::mix::mix(std::slice::from_ref(&track), length);
        let mut at = 0usize;
        for clip in &project.timeline().clips {
            let (a, b) = ((clip.start * RATE).round() as usize, (clip.end * RATE).round() as usize);
            for i in a..b {
                if at >= frames {
                    break;
                }
                if let Some(s) = whole.get(2 * i..2 * i + 2) {
                    out[2 * at] += s[0] * gain as f32;
                    out[2 * at + 1] += s[1] * gain as f32;
                }
                at += 1;
            }
        }
    }
    any.then_some(out)
}
