//! Platforms the app doesn't ship on (Linux CI helpers, docs builds): no claim.

pub fn claim_instance(app_id: &str) -> bool {
    let _ = app_id;
    true
}

pub fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_NUMERIC", "LANG"]
        .into_iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .map(|v| v.split('.').next().unwrap_or_default().to_owned())
}

pub fn screen_capture_allowed() -> bool {
    true
}

pub fn input_monitoring_allowed() -> bool {
    true
}

pub fn microphone_access() -> super::DeviceAccess {
    super::DeviceAccess::Allowed
}

pub fn camera_access() -> super::DeviceAccess {
    super::DeviceAccess::Allowed
}

pub fn open_settings_link(url: &str) -> bool {
    let _ = url;
    false
}

pub fn pick_folder(prompt: &str) -> Option<std::path::PathBuf> {
    let _ = prompt;
    None
}

pub fn save_image_file(name: &str) -> Option<std::path::PathBuf> {
    let _ = name;
    None
}

pub fn save_project_file(name: &str) -> Option<std::path::PathBuf> {
    let _ = name;
    None
}

pub fn save_video_project_file(name: &str) -> Option<std::path::PathBuf> {
    let _ = name;
    None
}

pub fn decode_image(bytes: &[u8]) -> Option<super::DecodedImage> {
    let _ = bytes;
    None
}

pub fn open_image_file() -> Option<std::path::PathBuf> {
    None
}

pub fn pick_color(rgba: [f64; 4]) -> Option<[f64; 4]> {
    let _ = rgba;
    None
}

pub fn long_date(seconds: f64, locale: &str, utc: bool) -> String {
    let _ = (locale, utc);
    super::iso_date(seconds)
}

pub fn format_date(seconds: f64, template: &str, locale: &str, user_calendar: bool, utc: bool) -> String {
    let _ = (template, locale, user_calendar, utc);
    let [_, _, _, h, m, s] = super::civil(seconds.floor() as i64);
    format!("{} {h:02}:{m:02}:{s:02}", super::iso_date(seconds))
}

pub fn local_time(seconds: i64) -> ([i32; 6], i64) {
    (super::civil(seconds), 0)
}

pub fn tray_is_light() -> bool {
    false
}

pub fn watch_tray_theme(on_change: impl Fn(bool) + Send + 'static) {
    let _ = on_change;
}

pub fn local_now() -> [i32; 6] {
    super::utc_now()
}

pub fn play_capture_sound() {}

pub fn pointer_location() -> Option<(f64, f64)> {
    None
}

/// No screen capture on systems the app does not ship on.
pub mod screen {
    use crate::screen::{Display, Image, ScreenError, Window};

    pub fn displays() -> Result<Vec<Display>, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn capture_display(_id: u32, _width: u32, _height: u32) -> Result<Image, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn windows() -> Result<Vec<Window>, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn shared_display_count() -> Result<usize, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn capture_window(_id: u32, _include_shadow: bool) -> Result<Image, ScreenError> {
        Err(ScreenError::Unsupported)
    }
}

pub fn swap_paths(_: &std::path::Path, _: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// No encoder or decoder on this system.
pub mod media {
    use std::path::Path;

    use crate::media::{BgraFrame, MediaError, Pixels, VideoInfo, VideoSettings};

    #[derive(Clone)]
    pub enum Native {}

    impl Native {
        pub fn size(&self) -> (u32, u32) {
            match *self {}
        }
        pub fn to_bgra(&self) -> BgraFrame {
            match *self {}
        }
    }

    pub enum Writer {}

    impl Writer {
        pub fn create(_path: &Path, _settings: &VideoSettings) -> Result<Writer, MediaError> {
            Err(MediaError::Unsupported)
        }
        pub fn is_ready(&self) -> bool {
            match *self {}
        }
        pub fn append(&mut self, _pixels: &Pixels, _time_ns: i64) -> Result<(), MediaError> {
            match *self {}
        }
        pub fn finish(self, _end_ns: i64) -> Result<(), MediaError> {
            match self {}
        }
        pub fn cancel(self) {
            match self {}
        }
    }

    pub fn read_video(_path: &Path, _start_ns: i64, _each: &mut dyn FnMut(i64, &BgraFrame) -> bool) -> Result<VideoInfo, MediaError> {
        Err(MediaError::Unsupported)
    }
}

/// No live stream on this system yet.
pub mod stream {
    use crate::screen::ScreenError;
    use crate::stream::{App, Filter, OnFrame, OnStop, StreamConfig, StreamTarget, Window, WindowGeometry};

    pub fn content() -> Result<(Vec<App>, Vec<Window>), ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub fn window_geometry(_id: u32) -> Result<WindowGeometry, ScreenError> {
        Err(ScreenError::Unsupported)
    }

    pub enum Stream {}

    impl Stream {
        pub fn start(_: StreamTarget, _: StreamConfig, _: &Filter, _: OnFrame, _: OnStop) -> Result<Stream, ScreenError> {
            Err(ScreenError::Unsupported)
        }
        pub fn update_filter(&self, _: &Filter) -> Result<(), ScreenError> {
            match *self {}
        }
        pub fn stop(self) {
            match self {}
        }
    }
}

pub fn process_cpu_time() -> Option<std::time::Duration> {
    None
}

pub fn activate_app() -> Option<i32> {
    None
}

pub fn reactivate_app(_pid: i32) {}

pub struct KeyWatch;

pub fn watch_escape(_on_escape: impl Fn() + Send + Sync + 'static) -> Option<KeyWatch> {
    None
}

pub fn pointer_screen() -> Option<([f64; 4], [f64; 4])> {
    None
}

pub fn follow_current_desktop() {}

pub fn pointer_pixels() -> Option<(f64, f64)> {
    None
}

pub mod text {
    use crate::text::{RecognizeError, Recognized};

    /// No recognizer on this system.
    pub const AVAILABLE: bool = false;

    pub fn recognize(_width: u32, _height: u32, _rgba: &[u8]) -> Result<Recognized, RecognizeError> {
        Err(RecognizeError::Unsupported)
    }
}

/// No sound on this system.
pub mod audio {
    use std::path::Path;

    use crate::audio::{AudioSettings, CaptureError, DecodedAudio, Device, MediaError, OnPacket};

    pub enum Writer {}

    impl Writer {
        pub fn create(_path: &Path, _settings: &AudioSettings) -> Result<Writer, MediaError> {
            Err(MediaError::Unsupported)
        }
        pub fn append(&mut self, _interleaved: &[f32]) -> Result<(), MediaError> {
            match *self {}
        }
        pub fn finish(self) -> Result<(), MediaError> {
            match self {}
        }
        pub fn cancel(self) {
            match self {}
        }
    }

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

    pub enum Output {}

    impl Output {
        pub fn open(_rate: u32, _render: crate::audio::RenderSound) -> Result<Output, MediaError> {
            Err(MediaError::Unsupported)
        }
    }

    pub enum Capture {}

    impl Capture {
        pub fn name(&self) -> String {
            match *self {}
        }
        pub fn stop(self) {
            match self {}
        }
    }

    pub fn read_audio(_path: &Path) -> Result<DecodedAudio, MediaError> {
        Err(MediaError::Unsupported)
    }

    pub fn mux(_video: &Path, _stereo: &[f32], _output: &Path) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }

    pub fn remux(_input: &Path, _output: &Path) -> Result<(), MediaError> {
        Err(MediaError::Unsupported)
    }

    pub fn microphones() -> Vec<Device> {
        Vec::new()
    }

    pub fn open_microphone(_id: Option<&str>, _on_packet: OnPacket) -> Result<Capture, CaptureError> {
        Err(CaptureError::NoDevice)
    }

    pub fn open_system_audio(_on_packet: OnPacket) -> Result<Capture, CaptureError> {
        Err(CaptureError::NoDevice)
    }

    pub fn request_microphone_access(done: Box<dyn FnOnce(bool) + Send>) {
        done(false)
    }

    pub fn host_clock_ns() -> i64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
    }
}

/// No live camera on this system yet (W3 brings Windows' capture).
pub mod camera {
    use crate::camera::{CameraError, OnPicture};

    pub enum Stream {}

    impl Stream {
        pub fn start(_: u32, _: u32, _: OnPicture) -> Result<Stream, CameraError> {
            Err(CameraError::NoDevice)
        }
        pub fn stop(self) {
            match self {}
        }
    }

    pub fn sessions_opened() -> u32 {
        0
    }

    pub fn request_access(done: Box<dyn FnOnce(bool) + Send>) {
        done(crate::camera_access() == crate::DeviceAccess::Allowed);
    }

    pub fn requests() -> u32 {
        0
    }

    pub fn host_clock_ns() -> i64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
    }
}

pub mod input {
    use crate::input::{InputHandler, WatchError};

    pub struct Watch;

    pub fn watch(_clicks: bool, _keys: bool, _deliver: InputHandler) -> Result<Watch, WatchError> {
        Err(WatchError::Failed("unsupported".into()))
    }

    pub fn request_access() -> bool {
        false
    }
}

/// `~/Desktop` (the caller's fallback).
pub fn desktop_folder() -> Option<std::path::PathBuf> {
    None
}

pub fn beep() {}

pub fn system_log(subsystem: &str, category: &str, level: super::LogLevel, line: &str) {
    let _ = (subsystem, category, level, line);
}
