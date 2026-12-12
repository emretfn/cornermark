//! The recording's pictures by source time (Swift `ClipReader`, `SourceFrames`): the system's
//! decoder runs on a thread of its own from a start moment on and hands pictures over in order;
//! [`FrameReader::picture_at`] answers with the last picture at or before a moment, the one a
//! player shows then. Dropping the reader stops its decoder.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use cornermark_platform::media::{self, BgraFrame, MediaError};

/// A decoded picture and its moment in seconds.
#[derive(Clone, Debug)]
pub struct Picture {
    pub time: f64,
    pub frame: BgraFrame,
}

impl Picture {
    pub fn source(&self) -> crate::SourcePicture<'_> {
        crate::SourcePicture { width: self.frame.width, height: self.frame.height, stride: self.frame.stride, bgra: &self.frame.data }
    }
}

/// Pictures decoded ahead of the one asked for.
const AHEAD: usize = 3;

pub struct FrameReader {
    start: f64,
    pictures: mpsc::Receiver<Result<Picture, MediaError>>,
    pending: Option<Picture>,
    current: Option<Picture>,
    ended: bool,
    failure: Option<MediaError>,
}

impl FrameReader {
    /// Starts decoding `video` at `start` seconds (from the key frame before it).
    pub fn new(video: &Path, start: f64) -> FrameReader {
        let (tx, rx) = mpsc::sync_channel(AHEAD);
        let path: PathBuf = video.to_path_buf();
        let start_ns = (start.max(0.0) * 1e9) as i64;
        std::thread::Builder::new()
            .name("video.decode".into())
            .spawn(move || {
                let sent = media::read_video_from(&path, start_ns, &mut |t, frame| {
                    tx.send(Ok(Picture { time: t as f64 / 1e9, frame: frame.clone() })).is_ok()
                });
                if let Err(e) = sent {
                    let _ = tx.send(Err(e));
                }
            })
            .expect("a decoding thread");
        FrameReader { start, pictures: rx, pending: None, current: None, ended: false, failure: None }
    }

    /// Where the reader started.
    pub fn start(&self) -> f64 {
        self.start
    }

    fn next(&mut self) -> Option<Picture> {
        if self.ended {
            return None;
        }
        match self.pictures.recv() {
            Ok(Ok(p)) => Some(p),
            Ok(Err(e)) => {
                self.failure = Some(e);
                self.ended = true;
                None
            }
            Err(_) => {
                self.ended = true;
                None
            }
        }
    }

    /// The last picture at or before `time` (seconds), or the first one after it when there is
    /// none before. Moments must not go back; make a new reader to go back.
    pub fn picture_at(&mut self, time: f64) -> Option<&Picture> {
        if self.pending.is_none() && self.current.is_none() {
            self.pending = self.next();
        }
        while self.pending.as_ref().is_some_and(|p| p.time <= time + 1e-6) {
            self.current = self.pending.take();
            self.pending = self.next();
        }
        self.current.as_ref().or(self.pending.as_ref())
    }

    /// What stopped the decoder, if it failed.
    pub fn failure(&self) -> Option<&MediaError> {
        self.failure.as_ref()
    }
}

/// The camera file's pictures for the frames that show the camera (Swift's camera `ClipReader`):
/// the file shares the recording's timeline, so it is read like the recording, clip by clip. A
/// project without a camera file, or whose file is gone, draws no bubble.
pub struct CameraFeed {
    file: Option<PathBuf>,
    /// The decoder, its clip, and the last moment asked for.
    reader: Option<(usize, FrameReader, f64)>,
    /// The picture handed over: (clip, its time).
    shown: Option<(usize, f64)>,
}

impl CameraFeed {
    /// The camera of `project`, whose files are in `folder`.
    pub fn new(project: &cornermark_core::project::RecordingProject, folder: &Path) -> CameraFeed {
        let file = project.source.camera.as_ref().map(|name| folder.join(name)).filter(|f| f.is_file());
        CameraFeed { file, reader: None, shown: None }
    }

    /// Gives `compositor` the camera picture at `state.source_time` in clip `clip` (starting at
    /// `clip_start` seconds) when the frame shows the camera.
    pub fn feed(
        &mut self,
        compositor: &mut crate::Compositor,
        state: &cornermark_core::frame_state::FrameState,
        clip: usize,
        clip_start: f64,
    ) {
        let Some(file) = &self.file else { return };
        if state.camera.is_none() {
            return;
        }
        let t = state.source_time;
        let fresh = match &self.reader {
            Some((c, _, asked)) => *c != clip || t < *asked - 1e-6 || t > *asked + 2.0,
            None => true,
        };
        if fresh {
            self.reader = Some((clip, FrameReader::new(file, clip_start.max(t - 1.0)), t));
            self.shown = None;
        }
        let Some((_, reader, asked)) = &mut self.reader else { return };
        *asked = t;
        if let Some(p) = reader.picture_at(t)
            && self.shown != Some((clip, p.time))
        {
            self.shown = Some((clip, p.time));
            compositor.set_camera(Some(p.source()));
        }
    }
}
