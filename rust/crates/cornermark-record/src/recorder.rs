//! One recording, from the first frame to the finished file (Swift `Recorder`): the video, and the
//! Microphone track and System audio track beside it, each in its own file on the video's
//! timeline, and the camera drawn into the pictures (R4). Clicks and keys (R5) are kept beside
//! it and, for a video, drawn into its frames after the camera (Swift's order). A project (R7)
//! records the pointer as a track ([`Recorder::with_pointer`]) and the camera into its own file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark_core::geometry::Rect;

use crate::RecordingError;
use crate::audio::{AudioChunk, AudioSource, AudioUnavailable};
use crate::camera::{CameraDesk, CameraFile, CameraRecording, CameraTrackReport, CameraUnavailable, Downstream};
use crate::encoder::Encoders;
use crate::input::{InputCompositor, InputLog, InputMarks, InputSource, InputUnavailable};
use crate::options::FrameFormat;
use crate::pointer::PointerSource;
use crate::source::{FailureSink, FrameSink, FrameSource, VideoFrame};
use crate::track::{AudioTrackReport, AudioTrackWriter, TrackKind};
use crate::writer::{RecordingWriter, WriterReport};
use cornermark_core::project::{PointerSample, PointerTrackBuilder};

/// A finished recording (Swift `RecordingReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingReport {
    pub video: WriterReport,
    /// What the pictures show, in global points.
    pub area: Rect,
    /// The sound tracks written beside the video, each as long as it.
    pub audio: Vec<AudioTrackReport>,
    /// The clicks and keys seen while filming, on the video's timeline (Swift `report.clicks`,
    /// `report.keys`).
    pub clicks: Vec<cornermark_core::input::ClickEvent>,
    pub keys: Vec<cornermark_core::input::KeyEvent>,
    /// The camera, when one was recorded.
    pub camera: Option<CameraTrackReport>,
    /// The pointer on the video's timeline, so `t == 0` is the first frame. Empty when nothing
    /// watched the pointer (Swift `report.pointer`).
    pub pointer: Vec<PointerSample>,
}

impl RecordingReport {
    pub fn track(&self, kind: TrackKind) -> Option<&AudioTrackReport> {
        self.audio.iter().find(|t| t.kind == kind)
    }
}

/// Hears every chunk of a sound as it arrives, on the source's thread.
pub type OnChunk = Arc<dyn Fn(&AudioChunk) + Send + Sync>;

/// A sound recorded beside the video into its own file (Swift `AudioRecording`).
pub struct AudioRecording {
    pub source: Box<dyn AudioSource>,
    pub output: PathBuf,
    /// Mixes every channel into one.
    pub mono: bool,
    /// Every chunk as it arrives, on the source's thread (the level meter, the log).
    pub on_chunk: Option<OnChunk>,
}

impl AudioRecording {
    pub fn new(source: Box<dyn AudioSource>, output: &Path) -> AudioRecording {
        AudioRecording { source, output: output.to_path_buf(), mono: false, on_chunk: None }
    }

    pub fn mono(mut self, mono: bool) -> AudioRecording {
        self.mono = mono;
        self
    }

    pub fn on_chunk(mut self, f: OnChunk) -> AudioRecording {
        self.on_chunk = Some(f);
        self
    }
}

/// Something to do with every frame before it is written (the compositor, click marks, the
/// camera: R4/R5). It may hand back more than one frame, or none.
pub type FrameStage = Arc<dyn Fn(VideoFrame) -> Vec<VideoFrame> + Send + Sync>;

pub struct Recorder {
    source: Box<dyn FrameSource>,
    encoders: Arc<dyn Encoders>,
    output: PathBuf,
    bits_per_pixel: f64,
    stage: Option<FrameStage>,
    writer: Mutex<Option<Arc<RecordingWriter>>>,
    format: Option<FrameFormat>,
    audio: Vec<(TrackKind, AudioRecording)>,
    tracks: Vec<(TrackKind, Arc<AudioTrackWriter>)>,
    audio_failures: BTreeMap<TrackKind, AudioUnavailable>,
    input: Option<Box<dyn InputSource>>,
    input_started: bool,
    input_failure: Option<InputUnavailable>,
    marks: Option<InputMarks>,
    input_log: InputLog,
    compositor: Option<Arc<Mutex<InputCompositor>>>,
    camera: Option<CameraRecording>,
    desk: Option<Arc<CameraDesk>>,
    camera_failure: Option<CameraUnavailable>,
    pointer: Option<Box<dyn PointerSource>>,
    pointer_started: bool,
    track: Arc<Mutex<PointerTrackBuilder>>,
}

impl Recorder {
    pub fn new(source: Box<dyn FrameSource>, encoders: Arc<dyn Encoders>, output: &Path, bits_per_pixel: f64) -> Recorder {
        Recorder {
            source,
            encoders,
            output: output.to_path_buf(),
            bits_per_pixel,
            stage: None,
            writer: Mutex::new(None),
            format: None,
            audio: Vec::new(),
            tracks: Vec::new(),
            audio_failures: BTreeMap::new(),
            input: None,
            input_started: false,
            input_failure: None,
            marks: None,
            input_log: InputLog::default(),
            compositor: None,
            camera: None,
            desk: None,
            camera_failure: None,
            pointer: None,
            pointer_started: false,
            track: Arc::default(),
        }
    }

    /// Records where the pointer is as a track beside the video (Swift `Recorder(pointer:)`). Only
    /// a project does: a video and a GIF have the pointer in the picture.
    pub fn with_pointer(mut self, source: Box<dyn PointerSource>) -> Recorder {
        self.pointer = Some(source);
        self
    }

    /// `"live"`, `"scripted"` or `"none"`, for the log.
    pub fn pointer_kind(&self) -> &'static str {
        self.pointer.as_ref().map_or("none", |p| p.kind())
    }

    /// Runs every frame through `stage` before it is written.
    pub fn with_stage(mut self, stage: FrameStage) -> Recorder {
        self.stage = Some(stage);
        self
    }

    /// Records the Microphone track beside the video.
    pub fn with_microphone(mut self, recording: AudioRecording) -> Recorder {
        self.audio.push((TrackKind::Microphone, recording));
        self
    }

    /// Records the System audio track beside the video.
    pub fn with_system_audio(mut self, recording: AudioRecording) -> Recorder {
        self.audio.push((TrackKind::System, recording));
        self
    }

    /// Watches clicks and keys while filming, kept as tracks in the report (Swift `Recorder(input:)`).
    pub fn with_input(mut self, source: Box<dyn InputSource>) -> Recorder {
        self.input = Some(source);
        self
    }

    /// Draws click rings and the keystroke badge into the frames (Swift `Recorder(marks:)`);
    /// marks that show nothing draw nothing.
    pub fn with_marks(mut self, marks: InputMarks) -> Recorder {
        self.marks = marks.is_visible().then_some(marks);
        self
    }

    /// `"live"`, `"scripted"` or `"none"`, for the log.
    pub fn input_kind(&self) -> &'static str {
        self.input.as_ref().map_or("none", |i| i.kind())
    }

    /// Why clicks and keys are not watched, when an input source was given and could not start.
    pub fn input_failure(&self) -> Option<&InputUnavailable> {
        self.input_failure.as_ref()
    }

    /// Whether marks are drawn into the frames.
    pub fn marks_in_picture(&self) -> bool {
        self.marks.is_some()
    }

    /// Pictures that carry marks, and how many of them filled a gap in the stream.
    pub fn marked_frames(&self) -> (u32, u32) {
        self.compositor.as_ref().map_or((0, 0), |c| c.lock().unwrap_or_else(|e| e.into_inner()).counts())
    }

    /// Whether a sound of `kind` was asked for.
    pub fn records(&self, kind: TrackKind) -> bool {
        self.audio.iter().any(|(k, _)| *k == kind)
    }

    /// Why a sound source is not recorded, when it could not start (or its file failed).
    pub fn audio_failures(&self) -> &BTreeMap<TrackKind, AudioUnavailable> {
        &self.audio_failures
    }

    /// Draws `camera` into every frame (Swift `Recorder(camera:)` without an output file).
    pub fn with_camera(mut self, camera: CameraRecording) -> Recorder {
        self.camera = Some(camera);
        self
    }

    /// Why the camera is not recorded, when one was asked for and could not start.
    pub fn camera_failure(&self) -> Option<&CameraUnavailable> {
        self.camera_failure.as_ref()
    }

    /// Whether the camera is being drawn into the frames.
    pub fn camera_in_picture(&self) -> bool {
        self.desk.as_ref().is_some_and(|d| d.file().is_none())
    }

    /// `"live"`, `"scripted"` or `"none"`, for the log.
    pub fn camera_kind(&self) -> &'static str {
        self.camera.as_ref().map_or("none", |c| c.source.kind())
    }

    /// Frames that carry the camera so far.
    pub fn camera_frames(&self) -> u32 {
        self.desk.as_ref().map_or(0, |d| d.drawn())
    }

    pub fn output(&self) -> &Path {
        &self.output
    }

    pub fn format(&self) -> Option<FrameFormat> {
        self.format
    }

    /// What the pictures show, in global points. Valid once `start` returns.
    pub fn point_area(&self) -> Rect {
        self.source.point_area()
    }

    /// The file being written, once `start` returned: its length so far, pause and resume.
    pub fn writer(&self) -> Option<Arc<RecordingWriter>> {
        self.writer.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Decides the frame size and what the pictures show, before `start` (a countdown shows over
    /// the area meanwhile). `start` prepares when this was not called.
    pub fn prepare(&mut self) -> Result<FrameFormat, RecordingError> {
        let format = self.source.prepare()?;
        self.format = Some(format);
        Ok(format)
    }

    /// Prepares the source, opens the file and starts the frames. `failed` hears a source that ends by itself.
    pub fn start(&mut self, failed: FailureSink) -> Result<(), RecordingError> {
        let format = match self.format {
            Some(f) => f,
            None => self.source.prepare()?,
        };
        let writer = Arc::new(RecordingWriter::create(
            self.encoders.as_ref(),
            &self.output,
            format,
            self.source.delivers_in_real_time(),
            self.bits_per_pixel,
        )?);
        self.format = Some(format);
        *self.writer.lock().unwrap_or_else(|e| e.into_inner()) = Some(writer.clone());
        self.start_audio(&writer);
        self.start_pointer();
        self.start_input(format.fps);
        let stage = self.stage.clone();
        // Swift's order: the camera into the screen's picture (R4), then the stage, then the click
        // and key marks (R5), then the file.
        let (compositor, log) = (self.compositor.clone(), self.input_log.clone());
        let write = move |frame: VideoFrame| match &compositor {
            Some(c) => {
                let (clicks, keys) = log.recent();
                let pictures = c.lock().unwrap_or_else(|e| e.into_inner()).pictures(frame, &clicks, &keys);
                pictures.iter().for_each(|f| writer.append(f));
            }
            None => writer.append(&frame),
        };
        let downstream: Downstream = Arc::new(move |frame: VideoFrame| match &stage {
            Some(stage) => stage(frame).into_iter().for_each(&write),
            None => write(frame),
        });
        let sink: FrameSink = match self.start_camera(format, downstream.clone()) {
            Some(desk) => Arc::new(move |frame: VideoFrame| desk.screen(frame)),
            None => Arc::new(move |frame: VideoFrame| downstream(frame)),
        };
        if let Err(e) = self.source.start(sink, failed) {
            self.stop_camera();
            self.cancel_camera_file();
            self.stop_pointer();
            self.stop_input();
            self.stop_audio();
            for (_, track) in self.tracks.drain(..) {
                track.cancel();
            }
            if let Some(writer) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
                writer.cancel();
            }
            return Err(e);
        }
        Ok(())
    }

    /// The camera starts before the pictures, so the first frame already has the camera's picture.
    fn start_camera(&mut self, format: FrameFormat, downstream: Downstream) -> Option<Arc<CameraDesk>> {
        let camera = self.camera.as_mut()?;
        let area = self.source.point_area().size;
        let file = match &camera.output {
            Some(path) => {
                let (w, h) = camera.source.pixel_size();
                let size = FrameFormat::new(i64::from(w), i64::from(h), i64::from(format.fps));
                let real_time = self.source.delivers_in_real_time();
                match RecordingWriter::create(self.encoders.as_ref(), path, size, real_time, self.bits_per_pixel) {
                    Ok(writer) => Some(CameraFile {
                        writer: Arc::new(writer),
                        blank: crate::source::BgraFrame::packed(
                            size.width,
                            size.height,
                            vec![0u8; size.width as usize * size.height as usize * 4],
                        ),
                    }),
                    Err(e) => {
                        self.camera_failure = Some(CameraUnavailable::Failed(e.to_string()));
                        return None;
                    }
                }
            }
            None => None,
        };
        let desk = Arc::new(CameraDesk::new(camera.look.clone(), area, format.fps, downstream, camera.preview.clone(), file));
        let d = desk.clone();
        match camera.source.start(Arc::new(move |picture| d.camera(picture))) {
            Ok(()) => {
                self.desk = Some(desk.clone());
                Some(desk)
            }
            Err(e) => {
                if let Some(w) = desk.file() {
                    w.cancel();
                }
                self.camera_failure = Some(e);
                None
            }
        }
    }

    fn cancel_camera_file(&mut self) {
        if let Some(w) = self.desk.as_ref().and_then(|d| d.file()) {
            w.cancel();
        }
    }

    /// The pointer is watched before the pictures start, on the pictures' clock.
    fn start_pointer(&mut self) {
        let area = self.source.point_area();
        let Some(pointer) = self.pointer.as_mut() else { return };
        let track = self.track.clone();
        pointer.start(area, Arc::new(move |r| track.lock().unwrap_or_else(|e| e.into_inner()).add(r.time, r.x, r.y)));
        self.pointer_started = true;
    }

    fn stop_pointer(&mut self) {
        if self.pointer_started
            && let Some(pointer) = self.pointer.as_mut()
        {
            pointer.stop();
        }
        self.pointer_started = false;
    }

    fn stop_camera(&mut self) {
        if let Some(camera) = &mut self.camera
            && self.desk.is_some()
        {
            camera.source.stop();
        }
    }

    /// Sound starts before the pictures, so the first frame already has sound under it.
    fn start_audio(&mut self, writer: &Arc<RecordingWriter>) {
        let real_time = self.source.delivers_in_real_time();
        for (kind, recording) in &mut self.audio {
            let w = writer.clone();
            let track = Arc::new(AudioTrackWriter::new(
                *kind,
                &recording.output,
                recording.mono,
                real_time,
                self.encoders.clone(),
                Arc::new(move || w.mapping()),
            ));
            let (t, on_chunk) = (track.clone(), recording.on_chunk.clone());
            let sink = Arc::new(move |chunk: AudioChunk| {
                if let Some(f) = &on_chunk {
                    f(&chunk);
                }
                t.append(chunk);
            });
            match recording.source.start(sink) {
                Ok(()) => self.tracks.push((*kind, track)),
                Err(e) => {
                    self.audio_failures.insert(*kind, e);
                }
            }
        }
    }

    /// Clicks and keys are watched before the pictures start, so the first frame can show them.
    fn start_input(&mut self, fps: u32) {
        let area = self.source.point_area();
        if let Some(marks) = self.marks {
            self.compositor = Some(Arc::new(Mutex::new(InputCompositor::new(marks, fps, area.size))));
        }
        let Some(input) = self.input.as_mut() else { return };
        let log = self.input_log.clone();
        match input.start(area, Arc::new(move |r| log.add(r))) {
            Ok(()) => self.input_started = true,
            Err(e) => self.input_failure = Some(e),
        }
    }

    fn stop_input(&mut self) {
        if self.input_started
            && let Some(input) = self.input.as_mut()
        {
            input.stop();
        }
        self.input_started = false;
    }

    fn stop_audio(&mut self) {
        for (kind, recording) in &mut self.audio {
            if self.tracks.iter().any(|(k, _)| k == kind) {
                recording.source.stop();
            }
        }
    }

    pub fn pause(&self) {
        if let Some(w) = self.writer() {
            w.pause();
        }
        if let Some(w) = self.desk.as_ref().and_then(|d| d.file()) {
            w.pause();
        }
        if let Some(c) = &self.compositor {
            c.lock().unwrap_or_else(|e| e.into_inner()).forget();
        }
    }

    pub fn resume(&self) {
        if let Some(w) = self.writer() {
            w.resume();
        }
        if let Some(w) = self.desk.as_ref().and_then(|d| d.file()) {
            w.resume();
        }
    }

    /// The length of the video so far. A pause does not grow it.
    pub fn seconds(&self) -> f64 {
        self.writer().map_or(0.0, |w| w.seconds())
    }

    /// Stops the source and finishes the file.
    pub fn stop(&mut self) -> Result<RecordingReport, RecordingError> {
        self.source.stop();
        self.stop_pointer();
        self.stop_camera();
        self.stop_input();
        self.stop_audio();
        let tracks = std::mem::take(&mut self.tracks);
        let Some(writer) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            tracks.iter().for_each(|(_, t)| t.cancel());
            self.cancel_camera_file();
            return Err(RecordingError::NoFrames);
        };
        let video = match writer.finish() {
            Ok(v) => v,
            Err(e) => {
                tracks.iter().for_each(|(_, t)| t.cancel());
                self.cancel_camera_file();
                return Err(e);
            }
        };
        let video_end = video.duration + 1.0 / f64::from(video.format.fps);
        let mut audio = Vec::new();
        for (kind, track) in tracks {
            match track.finish(video_end) {
                Ok(Some(made)) => audio.push(made),
                Ok(None) => {}
                Err(e) => {
                    self.audio_failures.insert(kind, AudioUnavailable::Failed(e.to_string()));
                    track.cancel();
                }
            }
        }
        let paused: f64 = video.pauses.iter().map(|p| p.to - p.from).sum();
        let pointer = pointer_on_video(
            &self.track.lock().unwrap_or_else(|e| e.into_inner()),
            video.first_frame_time,
            video.duration + paused,
            &video.pauses,
        );
        let (clicks, keys) = self.input_events(&video);
        let camera = match self.desk.clone() {
            Some(desk) => {
                let file = match desk.file() {
                    Some(w) => match w.finish() {
                        Ok(made) => Some(Some(made.path)),
                        Err(e) => {
                            self.camera_failure = Some(CameraUnavailable::Failed(e.to_string()));
                            None
                        }
                    },
                    None => Some(None),
                };
                file.map(|file| desk.report(video.first_frame_time, video.duration + paused, &video.pauses, file))
            }
            None => None,
        };
        Ok(RecordingReport { video, area: self.source.point_area(), audio, camera, clicks, keys, pointer })
    }

    /// The clicks and keys on the video's timeline: measured from the first frame, a pause's time
    /// left out, anything before the first frame, after the last or inside a pause dropped.
    fn input_events(
        &self,
        video: &crate::writer::WriterReport,
    ) -> (Vec<cornermark_core::input::ClickEvent>, Vec<cornermark_core::input::KeyEvent>) {
        use crate::writer::RecordingPause;
        let paused: f64 = video.pauses.iter().map(|p| p.to - p.from).sum();
        let end = video.duration + paused;
        let video_time = |t: f64| {
            let since = t - video.first_frame_time;
            if !(0.0..=end).contains(&since) {
                return None;
            }
            RecordingPause::video_time(since, &video.pauses)
        };
        let (clicks, keys) = self.input_log.all();
        let clicks = clicks.into_iter().filter_map(|c| video_time(c.t).map(|t| cornermark_core::input::ClickEvent { t, ..c })).collect();
        let keys = keys.into_iter().filter_map(|k| video_time(k.t).map(|t| cornermark_core::input::KeyEvent { t, ..k })).collect();
        (clicks, keys)
    }

    /// Ends the recording and deletes its file.
    pub fn cancel(&mut self) {
        self.source.stop();
        self.stop_pointer();
        self.stop_camera();
        self.cancel_camera_file();
        self.stop_input();
        self.stop_audio();
        for (_, track) in self.tracks.drain(..) {
            track.cancel();
        }
        if let Some(writer) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            writer.cancel();
        }
    }
}

/// The pointer track on the video's timeline (Swift `Recorder.stop`): the builder's samples from the
/// first frame to the end, then a pause's time taken out and a sample inside a pause dropped.
/// `end` is the video's duration plus the time paused.
pub fn pointer_on_video(
    track: &PointerTrackBuilder,
    first_frame: f64,
    end: f64,
    pauses: &[crate::writer::RecordingPause],
) -> Vec<PointerSample> {
    track
        .samples(first_frame, first_frame + end)
        .into_iter()
        .filter_map(|s| crate::writer::RecordingPause::video_time(s.t, pauses).map(|t| PointerSample { t, ..s }))
        .collect()
}

impl RecordingReport {
    /// The project that describes this recording (Swift `RecordingReport.project`): every edit at
    /// its default, Voice cleanup on with a Microphone track, the camera's look as it ended. File
    /// names are the last parts of the files the report names.
    pub fn project(&self) -> cornermark_core::project::RecordingProject {
        use cornermark_core::project::{ProjectEvents, ProjectSource, RecordingProject};
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let v = &self.video;
        let source = ProjectSource {
            video: name(&v.path),
            pixel_width: i64::from(v.format.width),
            pixel_height: i64::from(v.format.height),
            point_width: self.area.width(),
            point_height: self.area.height(),
            fps: i64::from(v.format.fps),
            duration: v.duration + 1.0 / f64::from(v.format.fps),
            microphone: self.track(TrackKind::Microphone).map(|t| name(&t.path)),
            system_audio: self.track(TrackKind::System).map(|t| name(&t.path)),
            camera: self.camera.as_ref().and_then(|c| c.file.as_deref()).map(name),
            ..ProjectSource::default()
        };
        let events = ProjectEvents::new(self.pointer.clone(), self.clicks.clone(), self.keys.clone());
        let mut project = RecordingProject::new_recording(source, events);
        if let Some(camera) = &self.camera {
            project.edits.camera = camera.bubble.clone();
        }
        project
    }
}
