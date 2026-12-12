//! A live stream of the screen for recordings (Recording sources' system side; Swift
//! `StreamFrameSource`). macOS: an `SCStream`. Windows: Windows.Graphics.Capture arrives with W3.
//!
//! Every call here needs Screen Recording. The caller reads [`crate::screen_capture_allowed`]
//! (which never prompts) first and does not come here without it, so no path opens the prompt.

use crate::media::Pixels;
use crate::screen::ScreenError;

/// What the stream films.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StreamTarget {
    /// One window by itself, whatever covers it.
    Window(u32),
    /// A display, or the part of it at `source_rect` (display-local points, top-left origin).
    Display { id: u32, source_rect: Option<[f64; 4]> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub shows_cursor: bool,
}

/// A running application the filter can name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub pid: i32,
    pub bundle_id: String,
}

/// A window the filter can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    pub owner_pid: i32,
    pub layer: i64,
}

/// What a display stream leaves out: every window of these processes, except these windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub excluded_pids: Vec<i32>,
    pub excepted_windows: Vec<u32>,
}

/// A window target's geometry: its frame in global points (y up) and pixels per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowGeometry {
    pub frame: [f64; 4],
    pub scale: f64,
}

/// Each complete picture and its time on the host clock, in nanoseconds.
pub type OnFrame = Box<dyn Fn(Pixels, i64) + Send + Sync>;
/// What the computer plays, from a stream started with [`Stream::start_with_audio`] (macOS).
pub type OnAudio = Box<dyn Fn(crate::audio::PcmPacket) + Send + Sync>;
/// The stream ended by itself (the window closed, the system stopped it).
pub type OnStop = Box<dyn Fn(String) + Send + Sync>;

/// The applications and windows the system shares now, for the exclusion plan.
pub fn content() -> Result<(Vec<App>, Vec<Window>), ScreenError> {
    super::os::stream::content()
}

/// Where window `id` is and its pixels per point.
pub fn window_geometry(id: u32) -> Result<WindowGeometry, ScreenError> {
    super::os::stream::window_geometry(id)
}

/// A running stream. Dropping it without `stop` stops it too.
pub struct Stream(super::os::stream::Stream);

impl Stream {
    /// Starts filming `target`. `filter` applies to a display target.
    pub fn start(
        target: StreamTarget,
        config: StreamConfig,
        filter: &Filter,
        on_frame: OnFrame,
        on_stop: OnStop,
    ) -> Result<Stream, ScreenError> {
        super::os::stream::Stream::start(target, config, filter, on_frame, on_stop).map(Stream)
    }

    /// Starts filming `target` and also hands what the computer plays, without this app's own
    /// sounds, to `on_audio` (48 kHz stereo, host clock; Swift `StreamAudio`). It needs no permission
    /// beyond Screen Recording. Where the stream carries no sound (Windows: WASAPI loopback is
    /// separate), `on_audio` is never called.
    pub fn start_with_audio(
        target: StreamTarget,
        config: StreamConfig,
        filter: &Filter,
        on_frame: OnFrame,
        on_audio: OnAudio,
        on_stop: OnStop,
    ) -> Result<Stream, ScreenError> {
        #[cfg(target_os = "macos")]
        {
            super::os::stream::Stream::start_with_audio(target, config, filter, on_frame, Some(on_audio), on_stop).map(Stream)
        }
        #[cfg(not(target_os = "macos"))]
        {
            drop(on_audio);
            Self::start(target, config, filter, on_frame, on_stop)
        }
    }

    /// Replaces a display stream's filter while it runs.
    pub fn update_filter(&self, filter: &Filter) -> Result<(), ScreenError> {
        self.0.update_filter(filter)
    }

    /// Stops it and waits until no frame is on its way.
    pub fn stop(self) {
        self.0.stop()
    }
}
