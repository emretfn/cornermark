//! The Capture boundary (spec #64): still pictures of displays and windows, with Cornermark's own
//! windows left out, behind one trait.
//!
//! - [`ScreenSource`] is the boundary (Swift `ScreenSource`). Its calls block, so call them off
//!   the UI thread.
//! - [`SystemSource`] is the real one: ScreenCaptureKit on macOS (the unsafe code lives in
//!   `cornermark-platform`), Windows.Graphics.Capture on Windows (W2). It never asks for a
//!   permission: without Screen Recording it answers [`CaptureFailure::PermissionDenied`] before
//!   touching ScreenCaptureKit, so no system prompt can open.
//! - [`FakeScreenSource`] serves canned displays and windows (Swift `FixtureScreenSource`);
//!   [`synthetic`] builds the F1 golden displays from `fixtures/golden/capture`.
//! - [`area`] cuts a selection out of frozen displays (Swift `AreaCompositor`).
//!
//! Coordinates are global AppKit points: y up, origin at the bottom left of the main display,
//! as `cornermark_core::selection` uses them. A Windows source converts desktop pixels into that
//! space (top-left origin flipped around the primary display, divided by its scale).

pub mod area;
mod bitmap;
mod fake;
pub mod scroll;
pub mod stitch;
pub mod synthetic;
mod system;

pub use bitmap::Bitmap;
pub use cornermark_core::selection::{DisplayGeometry, WindowSnapshot};
pub use fake::{FakeScreenSource, LiveFrame};
pub use system::SystemSource;

/// What a display showed when it was captured (Swift `DisplaySnapshot`).
#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySnapshot {
    /// Id, frame in global points and pixels per point.
    pub geometry: DisplayGeometry,
    /// `frame.size * scale` pixels, top row first.
    pub image: Bitmap,
}

/// How a window is pictured (Swift `WindowCaptureOptions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowCaptureOptions {
    pub include_shadow: bool,
}

impl Default for WindowCaptureOptions {
    fn default() -> WindowCaptureOptions {
        WindowCaptureOptions { include_shadow: true }
    }
}

/// Why a capture did not happen (Swift `CaptureFailure`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureFailure {
    /// Screen Recording is not granted. Nothing was asked.
    PermissionDenied,
    NoDisplay,
    Other(String),
}

impl std::fmt::Display for CaptureFailure {
    /// Swift `String(describing:)`, which the "capture failed" log line writes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureFailure::PermissionDenied => f.write_str("permissionDenied"),
            CaptureFailure::NoDisplay => f.write_str("noDisplay"),
            CaptureFailure::Other(why) => write!(f, "other({why:?})"),
        }
    }
}

/// The screen, as captures see it. Every call blocks until the system answers; none of them
/// shows Cornermark's own windows (overlays, HUDs, editors) in what it returns.
pub trait ScreenSource: Send + Sync {
    /// Every display with what it shows now.
    fn displays(&self) -> Result<Vec<DisplaySnapshot>, CaptureFailure>;
    /// Other apps' normal windows on screen, front to back, without Cornermark's own.
    fn windows(&self) -> Result<Vec<WindowSnapshot>, CaptureFailure>;
    /// One window by itself, whatever covers it.
    fn window_image(&self, window: &WindowSnapshot, options: WindowCaptureOptions) -> Result<Bitmap, CaptureFailure>;
    /// One display afresh (timed and scrolling captures poll it).
    fn display(&self, id: u32) -> Result<DisplaySnapshot, CaptureFailure>;
}
