//! The live source: the screen through the platform's stream (Swift `StreamFrameSource`).
//!
//! The pointer is in the picture only when the options ask for it. A display recording leaves out
//! every window of this process (and the exclusion plan's other applications), so the control bar,
//! the countdown and every other Cornermark window never appear in the video. The plan is looked at
//! again every second while it can go stale (Notification Center may have had no window yet).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use cornermark_core::geometry::Rect;
use cornermark_platform::screen::{self, ScreenError};
use cornermark_platform::stream::{self, Filter, Stream, StreamConfig, StreamTarget};

use crate::RecordingError;
use crate::audio::{LoopbackAudio, StreamAudio};
use crate::exclusion::{App, ExclusionTracker, Plan, Window};
use crate::options::{FrameFormat, RecordingOptions, frame_format, global_area, source_rect};
use crate::source::{FailureSink, FrameSink, FrameSource, Link, VideoFrame};

/// What a recording films. Areas are in global points (y up), like every capture rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecordingTarget {
    Window(u32),
    /// `None` display: the one holding most of the area, else the main display. `None` area: all of it.
    Display {
        display: Option<u32>,
        area: Option<Rect>,
    },
}

fn map(e: ScreenError) -> RecordingError {
    match e {
        ScreenError::PermissionDenied => RecordingError::PermissionDenied,
        ScreenError::NoDisplay => RecordingError::DisplayNotFound,
        ScreenError::Unsupported => RecordingError::Source("Recording the screen is not available on this system yet".into()),
        ScreenError::Other(m) => RecordingError::Source(m),
    }
}

/// The display `target` films: the one named, else the one most of `area` lies on, else the main
/// one (the display at the global origin), else the first (Swift `StreamFrameSource.display`).
pub fn pick_display(displays: &[screen::Display], id: Option<u32>, area: Option<&Rect>) -> Option<screen::Display> {
    let frame = |d: &screen::Display| Rect::new(d.frame[0], d.frame[1], d.frame[2], d.frame[3]);
    if let Some(id) = id {
        return displays.iter().find(|d| d.id == id).cloned();
    }
    if let Some(area) = area {
        let overlap = |d: &screen::Display| {
            let i = area.intersection(&frame(d));
            if i.is_null() { 0.0 } else { i.width() * i.height() }
        };
        // `max_by` keeps the last of equals; Swift's `max(by:)` the first. Reverse to match.
        if let Some(best) = displays.iter().rev().max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
            && overlap(best) > 0.0
        {
            return Some(best.clone());
        }
    }
    displays.iter().find(|d| d.frame[0] == 0.0 && d.frame[1] == 0.0).or(displays.first()).cloned()
}

fn plan_filter(plan: &Plan) -> Filter {
    Filter {
        excluded_pids: plan.excluded_apps.iter().copied().collect(),
        excepted_windows: plan.excepted_windows.iter().copied().collect(),
    }
}

fn snapshot() -> Option<(Vec<App>, Vec<Window>)> {
    let (apps, windows) = stream::content().ok()?;
    Some((
        apps.into_iter().map(|a| App { pid: a.pid, bundle_id: a.bundle_id }).collect(),
        windows.into_iter().map(|w| Window { id: w.id, owner_pid: w.owner_pid, layer: w.layer }).collect(),
    ))
}

struct Prepared {
    target: StreamTarget,
    config: StreamConfig,
    tracker: Option<ExclusionTracker>,
}

pub struct ScreenFrameSource {
    target: RecordingTarget,
    options: RecordingOptions,
    prepared: Option<Prepared>,
    point_area: Rect,
    link: Arc<Link<Arc<Stream>>>,
    refresh: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    /// The stream's sound, once asked for.
    audio: Option<StreamAudio>,
}

impl ScreenFrameSource {
    pub fn new(target: RecordingTarget, options: RecordingOptions) -> ScreenFrameSource {
        ScreenFrameSource {
            target,
            options,
            prepared: None,
            point_area: Rect::ZERO,
            link: Arc::default(),
            refresh: None,
            audio: None,
        }
    }
}

impl FrameSource for ScreenFrameSource {
    fn delivers_in_real_time(&self) -> bool {
        true
    }

    fn prepare(&mut self) -> Result<FrameFormat, RecordingError> {
        let o = &self.options;
        let (target, format, tracker) = match self.target {
            RecordingTarget::Window(id) => {
                let g = stream::window_geometry(id).map_err(|e| match e {
                    ScreenError::Other(_) => RecordingError::WindowNotFound(id),
                    e => map(e),
                })?;
                let rect = Rect::new(0.0, 0.0, g.frame[2], g.frame[3]);
                self.point_area = Rect::new(g.frame[0], g.frame[1], g.frame[2], g.frame[3]);
                (StreamTarget::Window(id), frame_format(&rect, g.scale, o), None)
            }
            RecordingTarget::Display { display, area } => {
                let displays = screen::displays().map_err(map)?;
                let d = pick_display(&displays, display, area.as_ref()).ok_or(RecordingError::DisplayNotFound)?;
                let frame = Rect::new(d.frame[0], d.frame[1], d.frame[2], d.frame[3]);
                let rect = source_rect(&area.unwrap_or(frame), &frame).ok_or(RecordingError::DisplayNotFound)?;
                self.point_area = global_area(&rect, &frame);
                let own = std::process::id() as i32;
                let (apps, windows) = snapshot().unwrap_or_default();
                let plan = o.exclusion.plan(&apps, &windows, own);
                let tracker = ExclusionTracker { exclusion: o.exclusion, own_pid: own, plan };
                let source = area.map(|_| [rect.min_x(), rect.min_y(), rect.width(), rect.height()]);
                (StreamTarget::Display { id: d.id, source_rect: source }, frame_format(&rect, d.scale, o), Some(tracker))
            }
        };
        let config = StreamConfig { width: format.width, height: format.height, fps: format.fps, shows_cursor: o.shows_cursor };
        self.prepared = Some(Prepared { target, config, tracker });
        Ok(format)
    }

    fn point_area(&self) -> Rect {
        self.point_area
    }

    fn start(&mut self, deliver: FrameSink, failed: FailureSink) -> Result<(), RecordingError> {
        if self.prepared.is_none() {
            self.prepare()?;
        }
        let p = self.prepared.as_ref().expect("prepared");
        let filter = p.tracker.as_ref().map(|t| plan_filter(&t.plan)).unwrap_or_default();
        self.link.open(deliver);
        let (frames, ended) = (Arc::downgrade(&self.link), Arc::downgrade(&self.link));
        let on_frame = Box::new(move |pixels, time_ns| {
            if let Some(link) = frames.upgrade() {
                link.send(VideoFrame { pixels, time_ns });
            }
        });
        let on_stop = Box::new(move |reason: String| {
            if let Some(link) = ended.upgrade()
                && link.fail().is_some()
            {
                failed(RecordingError::Source(reason));
            }
        });
        let started = match self.audio.clone() {
            Some(audio) => Stream::start_with_audio(p.target, p.config, &filter, on_frame, Box::new(move |packet| audio.receive(packet)), on_stop),
            None => Stream::start(p.target, p.config, &filter, on_frame, on_stop),
        };
        let stream = match started {
            Ok(s) => Arc::new(s),
            Err(e) => {
                self.link.close();
                return Err(map(e));
            }
        };
        self.link.attach(stream.clone());
        if let Some(mut tracker) = p.tracker.clone()
            && tracker.exclusion.needs_refresh()
        {
            let running = Arc::new(AtomicBool::new(true));
            let (keep, weak) = (running.clone(), Arc::downgrade(&stream));
            let handle = std::thread::spawn(move || {
                while keep.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_secs(1));
                    let Some(stream) = weak.upgrade() else { break };
                    let Some((apps, windows)) = snapshot() else { continue };
                    let before = tracker.clone();
                    if keep.load(Ordering::SeqCst)
                        && let Some(plan) = tracker.observe(&apps, &windows)
                        && stream.update_filter(&plan_filter(&plan)).is_err()
                    {
                        // Tried again at the next look.
                        tracker = before;
                    }
                }
            });
            self.refresh = Some((running, handle));
        }
        drop(stream);
        Ok(())
    }

    /// macOS: the stream's own sound, without this app's sounds. Windows: WASAPI loopback of the
    /// default output (docs/windows-deviations.md).
    fn system_audio(&mut self) -> Option<Box<dyn crate::audio::AudioSource>> {
        if cfg!(target_os = "macos") {
            let audio = self.audio.get_or_insert_with(StreamAudio::default).clone();
            Some(Box::new(audio))
        } else {
            Some(Box::new(LoopbackAudio::default()))
        }
    }

    fn stop(&mut self) {
        if let Some((running, handle)) = self.refresh.take() {
            running.store(false, Ordering::SeqCst);
            let _ = handle.join();
        }
        if let Some(stream) = self.link.close()
            && let Ok(stream) = Arc::try_unwrap(stream)
        {
            stream.stop();
        }
    }
}

impl Drop for ScreenFrameSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Recording a window or display needs Screen Recording; this reads it without ever asking.
pub fn allowed() -> bool {
    cornermark_platform::screen_capture_allowed()
}
