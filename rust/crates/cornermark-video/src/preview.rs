//! The editor's preview (Swift `PreviewView` + `PlayerFrames`): a thread of its own decodes the
//! recording, draws each frame with the same [`Compositor`] export uses at the preview's size,
//! and hands the newest frame over ([`Preview::latest`]), calling `on_frame` so the window can
//! show it. Paused, it draws the frame at the playhead once, motion-blurred as export draws it;
//! playing, it draws one sharp frame per frame of the project's rate at the wall clock's pace,
//! skipping frames it would show late.
//!
//! The window owns the playhead (`transport::Transport`); the preview only follows what it is told.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark_core::frame_state::frame_state;
use cornermark_core::motion_blur::frame_samples;
use cornermark_core::project::RecordingProject;
use cornermark_render::Image;

use crate::compositor::{Compositor, PixelOrder};
use crate::frames::{CameraFeed, FrameReader};
use crate::gpu::Gpu;

/// A drawn frame: straight RGBA rows, `width × 4` bytes each.
#[derive(Clone, Debug)]
pub struct PreviewFrame {
    /// Seconds into the finished video.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Motion blur averaged several drawings: only while paused (Swift's preview shows the sharp
    /// frame while playing, the export's blurred drawing once paused).
    pub blurred: bool,
}

enum Command {
    Project(Box<RecordingProject>, Option<Image>),
    Size(u32, u32),
    Pause(f64),
    Play { from: f64, since: Instant },
}

/// Hears that a new frame is ready (any thread).
pub type OnFrame = Arc<dyn Fn() + Send + Sync>;

pub struct Preview {
    commands: mpsc::Sender<Command>,
    latest: Arc<Mutex<Option<PreviewFrame>>>,
}

impl Preview {
    /// Starts the preview of `project`, whose video is `video`, at `width` × `height` pixels,
    /// paused at the start.
    pub fn new(
        gpu: Gpu,
        video: PathBuf,
        project: RecordingProject,
        picture: Option<Image>,
        size: (u32, u32),
        on_frame: OnFrame,
    ) -> Preview {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let camera = CameraFeed::new(&project, video.parent().unwrap_or(std::path::Path::new(".")));
        let worker = Worker {
            gpu,
            video,
            project,
            picture,
            size: (size.0.max(2), size.1.max(2)),
            compositor: None,
            camera,
            reader: None,
            shown: None,
            latest: latest.clone(),
            on_frame,
        };
        std::thread::Builder::new().name("video.preview".into()).spawn(move || worker.run(rx)).expect("a preview thread");
        Preview { commands: tx, latest }
    }

    /// Takes the newest frame drawn since the last call.
    pub fn latest(&self) -> Option<PreviewFrame> {
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Edits changed the look or the clips: draws again with `project`.
    pub fn set_project(&self, project: &RecordingProject, picture: Option<Image>) {
        let _ = self.commands.send(Command::Project(Box::new(project.clone()), picture));
    }

    /// The preview's size in pixels changed.
    pub fn set_size(&self, width: u32, height: u32) {
        let _ = self.commands.send(Command::Size(width.max(2), height.max(2)));
    }

    /// Shows the frame at `t` seconds and stays there.
    pub fn pause(&self, t: f64) {
        let _ = self.commands.send(Command::Pause(t));
    }

    /// Plays from `from` seconds, which the playhead was at at `since`.
    pub fn play(&self, from: f64, since: Instant) {
        let _ = self.commands.send(Command::Play { from, since });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Paused(f64),
    Playing { from: f64, since: Instant },
}

struct Worker {
    gpu: Gpu,
    video: PathBuf,
    project: RecordingProject,
    picture: Option<Image>,
    size: (u32, u32),
    compositor: Option<Compositor>,
    camera: CameraFeed,
    /// The decoder and the clip it reads.
    reader: Option<(usize, FrameReader, f64)>,
    /// The picture on the GPU: (clip, its time).
    shown: Option<(usize, f64)>,
    latest: Arc<Mutex<Option<PreviewFrame>>>,
    on_frame: OnFrame,
}

impl Worker {
    fn run(mut self, commands: mpsc::Receiver<Command>) {
        let mut mode = Mode::Paused(0.0);
        let mut dirty = true;
        let mut last_frame: Option<i64> = None;
        loop {
            match mode {
                Mode::Paused(t) => {
                    if dirty {
                        self.draw(t, true);
                        dirty = false;
                    }
                    match commands.recv() {
                        Ok(c) => self.apply(c, &mut mode, &mut dirty, &mut last_frame),
                        Err(_) => return,
                    }
                }
                Mode::Playing { from, since } => {
                    let duration = self.project.output_duration();
                    let fps = self.project.source.fps.max(1) as f64;
                    let t = (from + since.elapsed().as_secs_f64()).min(duration);
                    let k = (t * fps).floor() as i64;
                    if dirty || last_frame != Some(k) {
                        self.draw(k as f64 / fps, false);
                        last_frame = Some(k);
                        dirty = false;
                    }
                    if t >= duration {
                        mode = Mode::Paused(duration);
                        continue;
                    }
                    // Until the next frame is due, or a command comes.
                    let next = from + since.elapsed().as_secs_f64();
                    let wait = (((k + 1) as f64 / fps) - next).max(0.0);
                    match commands.recv_timeout(Duration::from_secs_f64(wait)) {
                        Ok(c) => self.apply(c, &mut mode, &mut dirty, &mut last_frame),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
    }

    fn apply(&mut self, command: Command, mode: &mut Mode, dirty: &mut bool, last_frame: &mut Option<i64>) {
        match command {
            Command::Project(project, picture) => {
                if project.edits.clips != self.project.edits.clips {
                    self.reader = None;
                    self.shown = None;
                }
                self.project = *project;
                self.picture = picture;
                if let Some(c) = &mut self.compositor {
                    c.set_project(&self.project, self.picture.as_ref());
                }
            }
            Command::Size(w, h) => {
                if (w, h) != self.size {
                    self.size = (w, h);
                    self.compositor = None;
                    self.shown = None;
                    self.camera = CameraFeed::new(&self.project, self.video.parent().unwrap_or(std::path::Path::new(".")));
                }
            }
            Command::Pause(t) => *mode = Mode::Paused(t),
            Command::Play { from, since } => {
                *mode = Mode::Playing { from, since };
                *last_frame = None;
            }
        }
        *dirty = true;
    }

    fn draw(&mut self, t: f64, paused: bool) {
        let state = frame_state(&self.project, t);
        let timeline = self.project.timeline();
        let clip = timeline.clip_index(t);
        // A decoder only goes forward: going back, or far ahead, starts another at the clip or
        // just before the moment.
        let fresh = match &self.reader {
            Some((c, _, asked)) => *c != clip || state.source_time < *asked - 1e-6 || state.source_time > *asked + 2.0,
            None => true,
        };
        if fresh {
            let start = timeline.clips[clip].start.max(state.source_time - 1.0);
            self.reader = Some((clip, FrameReader::new(&self.video, start), state.source_time));
        }
        let compositor = self.compositor.get_or_insert_with(|| {
            Compositor::new(&self.gpu, &self.project, self.size.0, self.size.1, self.picture.as_ref(), PixelOrder::Rgba)
        });
        if let Some((_, reader, asked)) = &mut self.reader {
            *asked = state.source_time;
            if let Some(p) = reader.picture_at(state.source_time)
                && self.shown != Some((clip, p.time))
            {
                self.shown = Some((clip, p.time));
                compositor.set_source(p.source());
            }
        }
        self.camera.feed(compositor, &state, clip, timeline.clips[clip].start);
        let samples = if paused {
            let fps = self.project.source.fps.max(1);
            frame_samples(&self.project, t, fps, compositor.placement().frame().width())
        } else {
            vec![state]
        };
        compositor.draw_samples(&samples);
        let mut rgba = Vec::new();
        compositor.read_into(&mut rgba);
        let blurred = samples.len() > 1;
        let frame = PreviewFrame { time: t, width: compositor.width(), height: compositor.height(), rgba, blurred };
        *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
        (self.on_frame)();
    }
}
