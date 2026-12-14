//! The camera beside the screen (Swift `CameraSource.swift`, the camera half of `Recorder`): a
//! [`CameraSource`] hands pictures to the recorder, which draws the latest one into every frame
//! as a bubble ([`cornermark_render::camera::paint_camera`]) where [`CameraLook`] says.
//!
//! ```text
//!   CameraSource ──CameraPicture──▶ CameraDesk ◀──VideoFrame── FrameSource
//!   (live, synthetic)                  │ (latest picture, the look, quiet-screen fills)
//!                                      ▼
//!                             frame with the bubble ──▶ [FrameStage] ──▶ RecordingWriter
//! ```
//!
//! Tests and isolated instances use [`SyntheticCameraSource`]: it never opens a camera and never
//! asks for access. A live source must not ask either; Settings asks (Swift `CameraAccess`).
//! A project writes the camera to its own file instead ([`CameraRecording::output`], Swift
//! `camera.mp4`), on the video's timeline, with a blank picture before the camera's first.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cornermark_core::camera::{CameraBubble, CameraSpan, layout};
use cornermark_core::geometry::{Rect, Size};
use cornermark_render::camera::{CameraPicture as Painted, Frame, paint_camera};

use crate::source::{BgraFrame, Pixels, VideoFrame};
use crate::synthetic::clock_ns;
use crate::writer::RecordingPause;

/// One camera picture, stamped on the clock the screen pictures use.
#[derive(Clone, Debug)]
pub struct CameraPicture {
    pub pixels: BgraFrame,
    pub time_ns: i64,
}

/// Why the camera did not start (Swift `CameraUnavailable`; `Display` = its description).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CameraUnavailable {
    NotPermitted,
    NoDevice,
    Failed(String),
}

impl std::fmt::Display for CameraUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CameraUnavailable::NotPermitted => f.write_str("notPermitted"),
            CameraUnavailable::NoDevice => f.write_str("noDevice"),
            CameraUnavailable::Failed(m) => write!(f, "failed({m})"),
        }
    }
}

/// Hears every camera picture as it arrives, on the camera's thread (the bubble on screen).
pub type Preview = Arc<dyn Fn(&BgraFrame) + Send + Sync>;

/// Where a camera hands its pictures, on a thread of its choosing.
pub type CameraSink = Arc<dyn Fn(CameraPicture) + Send + Sync>;

/// Where camera pictures come from: the real camera, or a synthetic one in tests and isolated
/// instances (Swift `CameraSource`).
pub trait CameraSource: Send {
    /// The size of every picture, known before `start`.
    fn pixel_size(&self) -> (u32, u32);
    /// Pictures reach `deliver` until `stop`. Fails when the camera cannot start, and then
    /// delivers nothing. Never asks for access.
    fn start(&mut self, deliver: CameraSink) -> Result<(), CameraUnavailable>;
    /// After it returns, no picture reaches `deliver`.
    fn stop(&mut self);
    /// `"live"` or `"scripted"`, for the log.
    fn kind(&self) -> &'static str;
}

/// How a [`SyntheticCameraSource`] delivers (Swift `ScriptedCameraSource.Pacing`).
#[derive(Clone, Debug)]
pub enum CameraPacing {
    /// [`SYNTHETIC_FPS`] pictures a second until `stop`, stamped with [`clock_ns`].
    Realtime,
    /// Only when [`CameraManual::advance`] is called, `1/fps` apart from `origin_ns`.
    Manual { origin_ns: i64, handle: CameraManual },
}

/// The handle a test advances a manual camera with.
#[derive(Clone, Default)]
pub struct CameraManual(Arc<Mutex<Option<ManualState>>>);

/// A started manual camera: where it delivers, its size, its origin and pictures so far.
type ManualState = (CameraSink, (u32, u32), i64, u32);

impl std::fmt::Debug for CameraManual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CameraManual")
    }
}

impl CameraManual {
    /// Delivers the next `count` pictures, on this thread.
    pub fn advance(&self, count: u32) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some((deliver, size, origin, n)) = guard.as_mut() else { return };
        for _ in 0..count {
            let t = f64::from(*n) / f64::from(SYNTHETIC_FPS);
            *n += 1;
            deliver(CameraPicture { pixels: synthetic_picture(size.0, size.1, t), time_ns: *origin + (t * 1e9).round() as i64 });
        }
    }
}

/// The synthetic camera's picture rate.
pub const SYNTHETIC_FPS: u32 = 30;
/// The left edge's marker, `[b, g, r]`, so a mirrored picture shows it on the right (Swift
/// `SyntheticCamera.marker`, sRGB 0.9, 0.15, 0.2).
pub const MARKER: [u8; 3] = [51, 38, 230];

/// Inside the part every bubble shape shows, left of centre (Swift `SyntheticCamera.markerRect`).
pub fn marker_rect(width: u32, height: u32) -> Rect {
    let (w, h) = (f64::from(width), f64::from(height));
    Rect::new(w * 0.25, h * 0.4, w * 0.06, h * 0.2)
}

/// A moving drawing standing in for a person in front of a camera (Swift `SyntheticCamera.draw`):
/// a teal-to-violet gradient, a head and shoulders that sway, the red marker on the left and a
/// dark pill low in the middle. Swift also writes SYNTHETIC CAMERA and a timecode in the pill;
/// the port leaves the words out (the record crate draws no text).
pub fn synthetic_picture(width: u32, height: u32, t: f64) -> BgraFrame {
    let (w, h) = (f64::from(width), f64::from(height));
    let (wu, hu) = (width as usize, height as usize);
    let mut data = vec![0u8; wu * hu * 4];
    let from = [0.36, 0.32, 0.10];
    let to = [0.40, 0.16, 0.20];
    let sway = (t * 2.0 * std::f64::consts::PI / 3.0).sin() * w * 0.06;
    let bob = (t * 2.0 * std::f64::consts::PI / 1.5).sin() * h * 0.02;
    let head_d = h * 0.36;
    let head = Rect::new(w / 2.0 + sway - head_d / 2.0, h * 0.26 + bob, head_d, head_d * 1.1);
    let body = Rect::new(w / 2.0 + sway * 0.6 - w * 0.24, h * 0.68, w * 0.48, h * 0.6);
    let marker = marker_rect(width, height);
    let font = h * 0.07;
    let pill = Rect::new(w * 0.27, h * 0.66, w * 0.46, font * 1.6);
    let inside_ellipse = |r: &Rect, x: f64, y: f64| {
        let (dx, dy) = ((x - r.mid_x()) / (r.width() / 2.0), (y - r.mid_y()) / (r.height() / 2.0));
        dx * dx + dy * dy <= 1.0
    };
    let inside_pill = |x: f64, y: f64| {
        let radius = pill.height() / 2.0;
        if !pill.contains(cornermark_core::geometry::Point::new(x, y)) {
            return false;
        }
        let cx = x.clamp(pill.min_x() + radius, pill.max_x() - radius);
        (x - cx).powi(2) + (y - pill.mid_y()).powi(2) <= radius * radius
    };
    let span = w * w + h * h;
    for y in 0..hu {
        let py = y as f64 + 0.5;
        for x in 0..wu {
            let px = x as f64 + 0.5;
            let k = ((px * w + py * h) / span).clamp(0.0, 1.0);
            let mut c = [0.0; 3];
            for i in 0..3 {
                c[i] = (from[i] + (to[i] - from[i]) * k) * 255.0;
            }
            if inside_ellipse(&body, px, py) {
                c = [0.92 * 255.0, 0.88 * 255.0, 0.85 * 255.0];
            }
            if inside_ellipse(&head, px, py) {
                c = [0.62 * 255.0, 0.80 * 255.0, 0.93 * 255.0];
            }
            if marker.contains(cornermark_core::geometry::Point::new(px, py)) {
                c = MARKER.map(f64::from);
            }
            if inside_pill(px, py) {
                c = c.map(|v| v * 0.4);
            }
            let i = (y * wu + x) * 4;
            data[i..i + 4].copy_from_slice(&[c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]);
        }
    }
    BgraFrame::packed(width, height, data)
}

/// A camera made of [`synthetic_picture`], so tests and isolated instances never open a real
/// camera (Swift `ScriptedCameraSource`).
pub struct SyntheticCameraSource {
    size: (u32, u32),
    pacing: CameraPacing,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    delivered: Arc<std::sync::atomic::AtomicU32>,
}

impl SyntheticCameraSource {
    /// Swift's default is 640 × 360.
    pub fn new(width: u32, height: u32, pacing: CameraPacing) -> SyntheticCameraSource {
        SyntheticCameraSource { size: (width, height), pacing, running: Arc::default(), thread: None, delivered: Arc::default() }
    }

    /// Pictures delivered so far (realtime pacing).
    pub fn delivered(&self) -> Arc<std::sync::atomic::AtomicU32> {
        self.delivered.clone()
    }
}

impl CameraSource for SyntheticCameraSource {
    fn pixel_size(&self) -> (u32, u32) {
        self.size
    }

    fn start(&mut self, deliver: CameraSink) -> Result<(), CameraUnavailable> {
        match &self.pacing {
            CameraPacing::Manual { origin_ns, handle } => {
                *handle.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((deliver, self.size, *origin_ns, 0));
            }
            CameraPacing::Realtime => {
                self.running.store(true, Ordering::SeqCst);
                let (running, delivered, size) = (self.running.clone(), self.delivered.clone(), self.size);
                self.thread = Some(std::thread::spawn(move || {
                    let (start, origin) = (Instant::now(), clock_ns());
                    let mut n: u64 = 0;
                    while running.load(Ordering::SeqCst) {
                        let due = start + Duration::from_nanos(n * 1_000_000_000 / u64::from(SYNTHETIC_FPS));
                        if let Some(wait) = due.checked_duration_since(Instant::now()) {
                            std::thread::sleep(wait);
                        }
                        if !running.load(Ordering::SeqCst) {
                            break;
                        }
                        let now = clock_ns();
                        deliver(CameraPicture { pixels: synthetic_picture(size.0, size.1, (now - origin) as f64 / 1e9), time_ns: now });
                        delivered.fetch_add(1, Ordering::SeqCst);
                        n += 1;
                    }
                }));
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let CameraPacing::Manual { handle, .. } = &self.pacing {
            handle.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }

    fn kind(&self) -> &'static str {
        "scripted"
    }
}

impl Drop for SyntheticCameraSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The camera's look while recording, shared by the bubble on screen and the recorder (Swift
/// `CameraLook`). Full-screen spans here are in seconds on the recording clock (the frames'
/// clock); the recorder moves them onto the video's timeline when it stops.
#[derive(Clone, Debug)]
pub struct CameraLook(Arc<Mutex<(CameraBubble, Option<f64>)>>);

impl CameraLook {
    pub fn new(bubble: CameraBubble) -> CameraLook {
        CameraLook(Arc::new(Mutex::new((CameraBubble { full_screen: Vec::new(), ..bubble }, None))))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (CameraBubble, Option<f64>)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The look with any running full-screen span open to the far future.
    pub fn current(&self) -> CameraBubble {
        let g = self.lock();
        let mut b = g.0.clone();
        if let Some(since) = g.1 {
            b.full_screen.push(CameraSpan { from: since, to: f64::INFINITY });
        }
        b
    }

    pub fn is_full_screen(&self) -> bool {
        self.lock().1.is_some()
    }

    /// Changes everything but the full-screen spans.
    pub fn update(&self, change: impl FnOnce(&mut CameraBubble)) {
        let mut g = self.lock();
        let spans = std::mem::take(&mut g.0.full_screen);
        change(&mut g.0);
        g.0.full_screen = spans;
    }

    /// Opens or closes a full-screen span at `clock` seconds.
    pub fn set_full_screen(&self, on: bool, clock: f64) {
        let mut g = self.lock();
        match (on, g.1) {
            (true, None) => g.1 = Some(clock),
            (false, Some(since)) => {
                g.0.full_screen.push(CameraSpan { from: since, to: clock });
                g.1 = None;
            }
            _ => {}
        }
    }
}

/// The camera recorded beside the screen (Swift `CameraRecording`): drawn into the picture, or
/// with an `output` written to its own file on the video's timeline (a project's `camera.mp4`).
pub struct CameraRecording {
    pub source: Box<dyn CameraSource>,
    pub look: CameraLook,
    /// Record Project writes the camera to this file. `None` draws the camera into the picture.
    pub output: Option<std::path::PathBuf>,
    /// Every camera picture as it arrives, on the camera's thread, for the bubble on screen.
    pub preview: Option<Preview>,
}

impl CameraRecording {
    pub fn new(source: Box<dyn CameraSource>, look: CameraLook) -> CameraRecording {
        CameraRecording { source, look, output: None, preview: None }
    }

    /// Writes the camera to `path` instead of drawing it into the picture.
    pub fn output(mut self, path: &std::path::Path) -> CameraRecording {
        self.output = Some(path.to_path_buf());
        self
    }

    pub fn preview(mut self, f: Preview) -> CameraRecording {
        self.preview = Some(f);
        self
    }
}

/// The camera half of a finished recording (Swift `CameraTrackReport`).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraTrackReport {
    /// The camera's own file, on the video's timeline. `None` when the camera was drawn into the picture.
    pub file: Option<std::path::PathBuf>,
    /// Pictures the camera delivered.
    pub pictures: u32,
    /// Frames made from the camera's clock because the screen sent none, so a still screen still
    /// shows a moving camera.
    pub filled: u32,
    /// The look at the end, its full-screen spans on the video's timeline.
    pub bubble: CameraBubble,
}

/// Where the recorder sends a frame once the camera is in it.
pub(crate) type Downstream = Arc<dyn Fn(VideoFrame) + Send + Sync>;

#[derive(Default)]
struct DeskState {
    latest: Option<Painted>,
    /// The latest picture as it came, for the camera's own file.
    latest_pixels: Option<BgraFrame>,
    last_screen: Option<VideoFrame>,
    last_screen_ns: Option<i64>,
    last_emitted_ns: Option<i64>,
    pictures: u32,
    fills: u32,
    drawn: u32,
}

/// The camera's meeting point with the screen pictures (the camera half of Swift `Recorder` plus
/// `CameraCompositor`). Its lock keeps the frames reaching the writer in time order.
/// The camera's own file (Swift `cameraWriter`): every frame of the screen gets the camera's latest
/// picture at the same moment, a blank one before the first.
pub(crate) struct CameraFile {
    pub(crate) writer: Arc<crate::writer::RecordingWriter>,
    pub(crate) blank: BgraFrame,
}

pub(crate) struct CameraDesk {
    look: CameraLook,
    file: Option<CameraFile>,
    area: Size,
    quiet_ns: i64,
    downstream: Downstream,
    preview: Option<Preview>,
    state: Mutex<DeskState>,
}

impl CameraDesk {
    /// `area` is the recorded area in points; `fps` the frame rate.
    /// With `file`, the camera goes to its own file and the screen's pictures pass unchanged.
    pub(crate) fn new(
        look: CameraLook,
        area: Size,
        fps: u32,
        downstream: Downstream,
        preview: Option<Preview>,
        file: Option<CameraFile>,
    ) -> CameraDesk {
        // A live stream sends nothing while the screen is still, which would freeze the camera
        // with it. A camera picture after this much quiet makes a frame of its own.
        let quiet = (3.0 / f64::from(fps.max(1))).max(0.05);
        CameraDesk { look, file, area, quiet_ns: (quiet * 1e9) as i64, downstream, preview, state: Mutex::default() }
    }

    /// The camera's own file, when it has one.
    pub(crate) fn file(&self) -> Option<&Arc<crate::writer::RecordingWriter>> {
        self.file.as_ref().map(|f| &f.writer)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, DeskState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A screen picture: the bubble goes on, then it goes downstream.
    pub(crate) fn screen(&self, frame: VideoFrame) {
        let mut s = self.lock();
        s.last_screen = Some(frame.clone());
        s.last_screen_ns = Some(frame.time_ns);
        self.emit(&mut s, frame);
    }

    /// A camera picture: kept for the next frame, and a frame of its own after a quiet screen.
    pub(crate) fn camera(&self, picture: CameraPicture) {
        if let Some(preview) = &self.preview {
            preview(&picture.pixels);
        }
        let p = &picture.pixels;
        let painted = self.file.is_none().then(|| Painted::new(p.width, p.height, p.stride, &p.data));
        let mut s = self.lock();
        s.pictures += 1;
        match painted {
            Some(painted) => s.latest = Some(painted),
            None => s.latest_pixels = Some(picture.pixels.clone()),
        }
        let (Some(last), Some(last_ns)) = (s.last_screen.clone(), s.last_screen_ns) else { return };
        if picture.time_ns - last_ns <= self.quiet_ns || s.last_emitted_ns.is_some_and(|e| picture.time_ns <= e) {
            return;
        }
        s.fills += 1;
        self.emit(&mut s, VideoFrame { pixels: last.pixels, time_ns: picture.time_ns });
    }

    fn emit(&self, s: &mut DeskState, frame: VideoFrame) {
        if s.last_emitted_ns.is_some_and(|e| frame.time_ns <= e) {
            return;
        }
        s.last_emitted_ns = Some(frame.time_ns);
        if let Some(file) = &self.file {
            let pixels = s.latest_pixels.clone().unwrap_or_else(|| file.blank.clone());
            file.writer.append(&VideoFrame { pixels: Pixels::Bgra(pixels), time_ns: frame.time_ns });
            return (self.downstream)(frame);
        }
        let out = match (&s.latest, layout::frame(&self.look.current(), self.area, frame.time_ns as f64 / 1e9)) {
            (Some(camera), Some(placed)) => {
                let bgra = frame.pixels.to_bgra();
                let mut data = bgra.data.to_vec();
                paint_camera(
                    &mut Frame { data: &mut data, width: bgra.width, height: bgra.height, stride: bgra.stride },
                    camera,
                    &placed,
                    self.area,
                );
                s.drawn += 1;
                VideoFrame { pixels: Pixels::Bgra(BgraFrame { data: data.into(), ..bgra }), time_ns: frame.time_ns }
            }
            _ => frame,
        };
        (self.downstream)(out);
    }

    /// Frames that carry the camera.
    pub(crate) fn drawn(&self) -> u32 {
        self.lock().drawn
    }

    pub(crate) fn report(
        &self,
        first_frame_s: f64,
        end_s: f64,
        pauses: &[RecordingPause],
        file: Option<std::path::PathBuf>,
    ) -> CameraTrackReport {
        let s = self.lock();
        let mut bubble = self.look.current();
        bubble.full_screen = spans_on_video(&bubble.full_screen, first_frame_s, end_s, pauses);
        CameraTrackReport { file, pictures: s.pictures, filled: s.fills, bubble }
    }
}

/// Spans on the source clock as spans of the video: an end inside a pause moves to where the
/// pause began, an end past the recording to its end, and a span left with no length is dropped
/// (Swift `CameraSpans.onVideo`).
pub fn spans_on_video(spans: &[CameraSpan], first_frame: f64, end: f64, pauses: &[RecordingPause]) -> Vec<CameraSpan> {
    let place = |t: f64| {
        let mut since = (t - first_frame).max(0.0).min(end);
        if let Some(p) = pauses.iter().find(|p| since > p.from && since < p.to) {
            since = p.from;
        }
        RecordingPause::video_time(since, pauses).unwrap_or(0.0)
    };
    spans.iter().map(|s| CameraSpan { from: place(s.from), to: place(s.to) }).filter(|s| s.to > s.from).collect()
}

/// The system's camera (Swift `LiveCameraSource`): 1280 × 720 BGRA pictures on the host clock.
/// It never asks for access: without it, `start` fails with `NotPermitted` and opens nothing.
pub struct LiveCameraSource {
    stream: Option<cornermark_platform::camera::CameraStream>,
}

impl LiveCameraSource {
    /// Swift's fixed size, steady whichever camera is used.
    pub const SIZE: (u32, u32) = (1280, 720);

    /// `None` on a system with no live camera (macOS and Windows have one).
    pub fn new() -> Option<LiveCameraSource> {
        cfg!(any(target_os = "macos", windows)).then_some(LiveCameraSource { stream: None })
    }
}

impl CameraSource for LiveCameraSource {
    fn pixel_size(&self) -> (u32, u32) {
        Self::SIZE
    }

    fn start(&mut self, deliver: CameraSink) -> Result<(), CameraUnavailable> {
        use cornermark_platform::camera::{CameraError, CameraStream};
        let (w, h) = Self::SIZE;
        let stream = CameraStream::start(w, h, Box::new(move |pixels, time_ns| deliver(CameraPicture { pixels, time_ns }))).map_err(
            |e| match e {
                CameraError::NotPermitted => CameraUnavailable::NotPermitted,
                CameraError::NoDevice => CameraUnavailable::NoDevice,
                CameraError::Failed(m) => CameraUnavailable::Failed(m),
            },
        )?;
        self.stream = Some(stream);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(stream) = self.stream.take() {
            stream.stop();
        }
    }

    fn kind(&self) -> &'static str {
        "live"
    }
}

impl Drop for LiveCameraSource {
    fn drop(&mut self) {
        self.stop();
    }
}
