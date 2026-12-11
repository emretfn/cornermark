//! What a capture does to the desktop around its overlay (Swift `CaptureSession.start` and
//! `tearDown`): it brings the app to the front and gives the focus back to the app that had it
//! when the capture is cancelled, and it watches Escape in every app while it runs. Also where
//! the overlays learn the displays at launch, so they are made before the first capture.

use std::sync::{Arc, Mutex};

use cornermark_core::geometry::Rect;
use cornermark_core::selection::DisplayGeometry;

/// Called when Escape is pressed anywhere.
pub type EscapeHandler = Arc<dyn Fn() + Send + Sync>;

/// A running Escape watch; dropping it stops watching.
pub struct EscapeWatch(#[allow(dead_code)] Box<dyn Send>);

impl EscapeWatch {
    pub fn new(inner: impl Send + 'static) -> EscapeWatch {
        EscapeWatch(Box::new(inner))
    }
}

impl std::fmt::Debug for EscapeWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EscapeWatch")
    }
}

/// The desktop a capture runs on. Every method runs on the UI thread.
pub trait Desktop: Send + Sync {
    /// The connected displays, read without picturing them or asking for anything.
    fn displays(&self) -> Vec<DisplayGeometry>;
    /// Brings the app to the front; answers the app that was in front, if another one was.
    fn activate(&self) -> Option<i32>;
    /// Gives the focus back to `app`, an answer of [`Desktop::activate`].
    fn reactivate(&self, app: i32);
    /// Starts calling `on_escape` for Escape pressed in any app. `None` when it cannot watch.
    fn watch_escape(&self, on_escape: EscapeHandler) -> Option<EscapeWatch>;
}

/// The system's desktop.
pub struct LiveDesktop;

impl Desktop for LiveDesktop {
    fn displays(&self) -> Vec<DisplayGeometry> {
        cornermark_platform::screen::displays()
            .unwrap_or_default()
            .into_iter()
            .map(|d| DisplayGeometry { id: d.id, frame: Rect::new(d.frame[0], d.frame[1], d.frame[2], d.frame[3]), scale: d.scale })
            .collect()
    }
    fn activate(&self) -> Option<i32> {
        cornermark_platform::activate_app()
    }
    fn reactivate(&self, app: i32) {
        cornermark_platform::reactivate_app(app);
    }
    fn watch_escape(&self, on_escape: EscapeHandler) -> Option<EscapeWatch> {
        cornermark_platform::watch_escape(move || on_escape()).map(EscapeWatch::new)
    }
}

/// A desktop that does nothing, knows no display, and records what it was asked (tests, and a
/// scripted instance, which must never take the focus: Swift's `.offscreen` presentation).
#[derive(Default)]
pub struct FakeDesktop {
    pub geometry: Vec<DisplayGeometry>,
    /// What the app in front is, by process id, when the capture activates the app.
    pub front: Option<i32>,
    log: Mutex<Vec<String>>,
    escape: Mutex<Option<EscapeHandler>>,
}

impl FakeDesktop {
    pub fn new(geometry: Vec<DisplayGeometry>) -> FakeDesktop {
        FakeDesktop { geometry, ..FakeDesktop::default() }
    }

    /// The app in front is `app` when the capture activates ours.
    pub fn with_front(mut self, app: i32) -> FakeDesktop {
        self.front = Some(app);
        self
    }

    /// `activate`, `reactivate 42`, `watch escape`, `stop watching escape`, in order.
    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether an Escape watch runs now.
    pub fn watching(&self) -> bool {
        self.escape.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Escape pressed in another app: what the watch hears. False when nothing watches.
    pub fn press_escape(&self) -> bool {
        let handler = self.escape.lock().unwrap_or_else(|e| e.into_inner()).clone();
        handler.map(|f| f()).is_some()
    }

    fn note(&self, line: String) {
        self.log.lock().unwrap_or_else(|e| e.into_inner()).push(line);
    }
}

impl Desktop for Arc<FakeDesktop> {
    fn displays(&self) -> Vec<DisplayGeometry> {
        self.geometry.clone()
    }
    fn activate(&self) -> Option<i32> {
        self.note("activate".into());
        self.front
    }
    fn reactivate(&self, app: i32) {
        self.note(format!("reactivate {app}"));
    }
    fn watch_escape(&self, on_escape: EscapeHandler) -> Option<EscapeWatch> {
        self.note("watch escape".into());
        *self.escape.lock().unwrap_or_else(|e| e.into_inner()) = Some(on_escape);
        Some(EscapeWatch::new(Unwatch(Arc::downgrade(self))))
    }
}

/// Clears the fake's handler when the watch is dropped.
struct Unwatch(std::sync::Weak<FakeDesktop>);

impl Drop for Unwatch {
    fn drop(&mut self) {
        if let Some(desktop) = self.0.upgrade() {
            desktop.escape.lock().unwrap_or_else(|e| e.into_inner()).take();
            desktop.note("stop watching escape".into());
        }
    }
}
