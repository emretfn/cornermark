//! The real screen, through `cornermark_platform::screen` (ScreenCaptureKit on macOS).

use cornermark_core::geometry::Rect;
use cornermark_platform::screen;

use crate::{Bitmap, CaptureFailure, DisplayGeometry, DisplaySnapshot, ScreenSource, WindowCaptureOptions, WindowSnapshot};

/// The system's screen. Every call first reads whether Screen Recording is granted, without
/// asking: when it is not, the call answers [`CaptureFailure::PermissionDenied`] and the
/// system's capture API is never reached, so no permission prompt can open. Display captures
/// leave out every window of this process, so the overlay, HUDs and editors never show.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemSource;

fn failure(e: screen::ScreenError) -> CaptureFailure {
    match e {
        screen::ScreenError::PermissionDenied => CaptureFailure::PermissionDenied,
        screen::ScreenError::NoDisplay => CaptureFailure::NoDisplay,
        screen::ScreenError::Unsupported => CaptureFailure::Other("Capture is not available on this system yet".into()),
        screen::ScreenError::Other(why) => CaptureFailure::Other(why),
    }
}

fn granted() -> Result<(), CaptureFailure> {
    if cornermark_platform::screen_capture_allowed() { Ok(()) } else { Err(CaptureFailure::PermissionDenied) }
}

fn bitmap(image: screen::Image) -> Bitmap {
    Bitmap::new(image.width, image.height, image.rgba)
}

fn geometry(d: &screen::Display) -> DisplayGeometry {
    DisplayGeometry { id: d.id, frame: Rect::new(d.frame[0], d.frame[1], d.frame[2], d.frame[3]), scale: d.scale }
}

impl SystemSource {
    fn snapshot(display: &screen::Display) -> Result<DisplaySnapshot, CaptureFailure> {
        let g = geometry(display);
        let width = (g.frame.width() * g.scale).round().max(1.0) as u32;
        let height = (g.frame.height() * g.scale).round().max(1.0) as u32;
        let image = screen::capture_display(display.id, width, height).map_err(failure)?;
        Ok(DisplaySnapshot { geometry: g, image: bitmap(image) })
    }
}

impl ScreenSource for SystemSource {
    fn displays(&self) -> Result<Vec<DisplaySnapshot>, CaptureFailure> {
        granted()?;
        let displays = screen::displays().map_err(failure)?;
        let shots = displays.iter().map(SystemSource::snapshot).collect::<Result<Vec<_>, _>>()?;
        if shots.is_empty() { Err(CaptureFailure::NoDisplay) } else { Ok(shots) }
    }

    fn windows(&self) -> Result<Vec<WindowSnapshot>, CaptureFailure> {
        granted()?;
        let windows = screen::windows().map_err(failure)?;
        Ok(windows
            .into_iter()
            .filter(|w| !w.own && w.layer == 0 && w.frame[2] >= 40.0 && w.frame[3] >= 40.0)
            .map(|w| WindowSnapshot {
                id: w.id,
                title: w.title,
                app_name: w.app_name,
                frame: Rect::new(w.frame[0], w.frame[1], w.frame[2], w.frame[3]),
            })
            .collect())
    }

    fn window_image(&self, window: &WindowSnapshot, options: WindowCaptureOptions) -> Result<Bitmap, CaptureFailure> {
        granted()?;
        screen::capture_window(window.id, options.include_shadow).map(bitmap).map_err(failure)
    }

    fn display(&self, id: u32) -> Result<DisplaySnapshot, CaptureFailure> {
        granted()?;
        let displays = screen::displays().map_err(failure)?;
        let display = displays.iter().find(|d| d.id == id).ok_or(CaptureFailure::NoDisplay)?;
        SystemSource::snapshot(display)
    }
}
