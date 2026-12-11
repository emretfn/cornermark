//! Canned displays and windows, with no system and no permission involved (Swift
//! `FixtureScreenSource`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cornermark_core::geometry::Point;

use crate::{Bitmap, CaptureFailure, DisplaySnapshot, ScreenSource, WindowCaptureOptions, WindowSnapshot, area};

/// A live frame for `display(id)`: the display id and how many fresh captures came before.
pub type LiveFrame = Box<dyn Fn(u32, usize) -> Option<Bitmap> + Send + Sync>;

/// Serves the displays and windows it was given. `fail` makes every call answer that failure.
#[derive(Default)]
pub struct FakeScreenSource {
    pub snapshots: Vec<DisplaySnapshot>,
    pub windows: Vec<WindowSnapshot>,
    /// A window's own picture; without one, the window is cut from the display under its centre.
    pub window_images: HashMap<u32, Bitmap>,
    failure: Mutex<Option<CaptureFailure>>,
    live: Option<LiveFrame>,
    fresh: AtomicUsize,
    calls: Mutex<Vec<String>>,
}

impl std::fmt::Debug for FakeScreenSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeScreenSource").field("snapshots", &self.snapshots).field("windows", &self.windows).finish_non_exhaustive()
    }
}

impl FakeScreenSource {
    pub fn new(snapshots: Vec<DisplaySnapshot>) -> FakeScreenSource {
        FakeScreenSource { snapshots, ..FakeScreenSource::default() }
    }

    pub fn with_windows(mut self, windows: Vec<WindowSnapshot>) -> FakeScreenSource {
        self.windows = windows;
        self
    }

    /// Makes the screen change between fresh `display(id)` captures (Swift `liveFrame`).
    pub fn with_live_frames(mut self, live: LiveFrame) -> FakeScreenSource {
        self.live = Some(live);
        self
    }

    /// From now on every call fails with `failure` (`None` heals it).
    pub fn fail(&self, failure: Option<CaptureFailure>) {
        *self.failure.lock().unwrap_or_else(|e| e.into_inner()) = failure;
    }

    /// The calls made so far, by name, in order: `displays`, `windows`, `window_image 7`, `display 2`.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn enter(&self, call: String) -> Result<(), CaptureFailure> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(call);
        match self.failure.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(f) => Err(f),
            None => Ok(()),
        }
    }
}

impl ScreenSource for FakeScreenSource {
    fn displays(&self) -> Result<Vec<DisplaySnapshot>, CaptureFailure> {
        self.enter("displays".into())?;
        Ok(self.snapshots.clone())
    }

    fn windows(&self) -> Result<Vec<WindowSnapshot>, CaptureFailure> {
        self.enter("windows".into())?;
        Ok(self.windows.clone())
    }

    fn window_image(&self, window: &WindowSnapshot, _options: WindowCaptureOptions) -> Result<Bitmap, CaptureFailure> {
        self.enter(format!("window_image {}", window.id))?;
        if let Some(image) = self.window_images.get(&window.id) {
            return Ok(image.clone());
        }
        let center = Point::new(window.frame.mid_x(), window.frame.mid_y());
        let display = self
            .snapshots
            .iter()
            .find(|d| d.geometry.frame.contains(center))
            .or(self.snapshots.first())
            .ok_or(CaptureFailure::NoDisplay)?;
        area::crop(display, &window.frame).ok_or_else(|| CaptureFailure::Other("Fixture window is outside every display".into()))
    }

    fn display(&self, id: u32) -> Result<DisplaySnapshot, CaptureFailure> {
        self.enter(format!("display {id}"))?;
        let mut snap = self.snapshots.iter().find(|d| d.geometry.id == id).cloned().ok_or(CaptureFailure::NoDisplay)?;
        let call = self.fresh.fetch_add(1, Ordering::SeqCst);
        if let Some(frame) = self.live.as_ref().and_then(|live| live(id, call)) {
            snap.image = frame;
        }
        Ok(snap)
    }
}
