//! One open overlay, without windows (Swift `CaptureSession` + `CaptureController.resolve` for
//! the area and window flows): every input goes through the selection machine, and how the machine
//! ends becomes a picture cut from the displays as they were when the overlay opened.

use std::sync::Arc;

use cornermark_capture::{Bitmap, CaptureFailure, DisplaySnapshot, ScreenSource, WindowCaptureOptions, WindowSnapshot, area};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{
    DisplayGeometry, Finish, Flow, Input, Intent, MachineConfig, OverlayState, ScrollArea, SelectionMachine, SelectionSpace, Target,
};

use crate::url_action::RecordingTarget;

/// A full-display capture (Swift `.fullscreen`, which opens no overlay): the display under the
/// pointer as it is now, else the first display.
pub fn fullscreen(displays: &[DisplaySnapshot], pointer: Point) -> Outcome {
    match displays.iter().find(|d| d.geometry.frame.contains(pointer)).or(displays.first()) {
        Some(d) => {
            Outcome::Captured(CaptureOutput { image: d.image.clone(), kind: CaptureKind::Fullscreen, point_scale: d.geometry.scale })
        }
        None => Outcome::Failed(CaptureFailure::NoDisplay),
    }
}

/// A finished capture (Swift `CaptureOutput`).
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureOutput {
    pub image: Bitmap,
    pub kind: CaptureKind,
    /// Pixels per point of the picture.
    pub point_scale: f64,
}

/// How a session ended (Swift `CaptureOutcome`, without recording, which R1 adds).
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Captured(CaptureOutput),
    Cancelled,
    Failed(CaptureFailure),
}

pub struct Session {
    machine: SelectionMachine,
    frozen: Vec<DisplaySnapshot>,
    ended: bool,
    last_selection: Option<Rect>,
    /// Pictures a picked window; without one, window targets fail.
    source: Option<Arc<dyn ScreenSource>>,
    /// The "Include window shadow" setting; Option at the click flips it.
    window_shadow: bool,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("state", &self.machine.state).finish_non_exhaustive()
    }
}

impl Session {
    /// An area capture over `displays` (Swift `.area` → `present(flow: .immediate)`): releasing a
    /// drag captures. `cursor` is the pointer in global points.
    pub fn area(displays: Vec<DisplaySnapshot>, cursor: Point) -> Session {
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        Session::start(MachineConfig::new(Flow::Immediate, geometry), displays, cursor)
    }

    /// A window capture (Swift `.window` → `present(flow: .window)`): the window under the pointer
    /// is highlighted, and pressing on it captures it. `windows` front to back.
    pub fn window(displays: Vec<DisplaySnapshot>, windows: Vec<WindowSnapshot>, cursor: Point) -> Session {
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        let config = MachineConfig { windows, ..MachineConfig::new(Flow::Window, geometry) };
        Session::start(config, displays, cursor)
    }

    fn start(config: MachineConfig, displays: Vec<DisplaySnapshot>, cursor: Point) -> Session {
        let mut machine = SelectionMachine::new(config);
        machine.send(Input::Begin { cursor });
        Session { machine, frozen: displays, ended: false, last_selection: None, source: None, window_shadow: true }
    }

    /// Where a picked window is pictured from, and whether its shadow is included by default.
    pub fn with_source(mut self, source: Arc<dyn ScreenSource>, window_shadow: bool) -> Session {
        self.source = Some(source);
        self.window_shadow = window_shadow;
        self
    }

    /// A scrolling capture over `displays` (Swift `.scrolling` → `present(flow: .immediate,
    /// intent: .scrolling)`): releasing a drag starts polling the area under it.
    pub fn scrolling(displays: Vec<DisplaySnapshot>, cursor: Point) -> Session {
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        let mut config = MachineConfig::new(Flow::Immediate, geometry);
        config.intent = Intent::Scrolling;
        Session::start(config, displays, cursor)
    }

    /// The area a scrolling capture polls, once the machine scrolls.
    pub fn scroll_area(&self) -> Option<&ScrollArea> {
        match &self.machine.state {
            OverlayState::ScrollingCapture(area, _) => Some(area),
            _ => None,
        }
    }

    /// The recording overlay over `displays` (Swift `.recording` → `present(flow: .adjustable,
    /// intent: .record, wantsWindows: true, remembered:)`): a released drag stays adjustable and
    /// Return (or a start button) says how to record it.
    pub fn recording(displays: Vec<DisplaySnapshot>, windows: Vec<WindowSnapshot>, cursor: Point, remembered: Option<Rect>) -> Session {
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        let mut config = MachineConfig::new(Flow::Adjustable, geometry);
        config.intent = Intent::Record;
        config.windows = windows;
        config.remembered = remembered;
        Session::start(config, displays, cursor)
    }

    /// What a finished recording overlay films (Swift `resolveRecording`): an area on the display
    /// holding most of it, a whole display, or a window. Remembers an area or display as the last
    /// selection.
    pub fn recording_target(&mut self, target: &Target) -> RecordingTarget {
        match target {
            Target::Area(sel) => {
                self.last_selection = Some(sel.rect);
                let display = SelectionSpace::new(self.geometry()).dominant(&sel.rect, None).map(|d| d.id);
                RecordingTarget::Display { display, area: Some(sel.rect) }
            }
            Target::Fullscreen(d) => {
                self.last_selection = Some(d.frame);
                RecordingTarget::Display { display: Some(d.id), area: None }
            }
            Target::Window(w, _) => RecordingTarget::Window(w.id),
        }
    }

    pub fn machine(&self) -> &SelectionMachine {
        &self.machine
    }

    /// The displays as they were when the overlay opened.
    pub fn displays(&self) -> &[DisplaySnapshot] {
        &self.frozen
    }

    pub fn display(&self, id: u32) -> Option<&DisplaySnapshot> {
        self.frozen.iter().find(|d| d.geometry.id == id)
    }

    /// Whether the machine has ended; inputs after that do nothing.
    pub fn is_over(&self) -> bool {
        self.ended
    }

    /// Feeds one input. Returns how the session ended, once, when this input ended it.
    pub fn send(&mut self, input: Input) -> Option<Finish> {
        if self.ended {
            return None;
        }
        self.machine.send(input);
        match &self.machine.state {
            OverlayState::Finished(finish) => {
                self.ended = true;
                Some(finish.clone())
            }
            _ => None,
        }
    }

    /// The area last captured, for Capture Previous Area (C3).
    pub fn last_selection(&self) -> Option<Rect> {
        self.last_selection
    }

    /// Turns how the session ended into its outcome (Swift `resolve`): areas and displays from the
    /// frozen pictures, a window by itself from the source. Blocks on the source; call it off the
    /// UI thread.
    pub fn resolve(&mut self, finish: &Finish) -> Outcome {
        match finish {
            Finish::Cancelled | Finish::Scrolled => Outcome::Cancelled,
            Finish::Capture(Target::Area(selection), kind) => {
                let mut touched: Vec<DisplaySnapshot> =
                    self.frozen.iter().filter(|d| !d.geometry.frame.intersection(&selection.rect).is_empty()).cloned().collect();
                touched.sort_by_key(|d| d.geometry.id);
                match area::composite(&selection.rect, &touched) {
                    Some(shot) => {
                        self.last_selection = Some(selection.rect);
                        Outcome::Captured(CaptureOutput { image: shot.image, kind: *kind, point_scale: shot.point_scale })
                    }
                    None => Outcome::Failed(CaptureFailure::Other("The selection is empty".into())),
                }
            }
            Finish::Capture(Target::Fullscreen(display), kind) => match self.display(display.id) {
                Some(d) => Outcome::Captured(CaptureOutput { image: d.image.clone(), kind: *kind, point_scale: d.geometry.scale }),
                None => Outcome::Failed(CaptureFailure::NoDisplay),
            },
            Finish::Capture(Target::Window(window, toggle_shadow), _) => {
                let Some(source) = &self.source else { return Outcome::Failed(CaptureFailure::Other("No screen source".into())) };
                let options = WindowCaptureOptions { include_shadow: self.window_shadow != *toggle_shadow };
                match source.window_image(window, options) {
                    Ok(image) => {
                        let mid = Point::new(window.frame.mid_x(), window.frame.mid_y());
                        let on = self.frozen.iter().find(|d| d.geometry.frame.contains(mid)).or(self.frozen.first());
                        let point_scale = on.map_or(1.0, |d| d.geometry.scale);
                        Outcome::Captured(CaptureOutput { image, kind: CaptureKind::Window, point_scale })
                    }
                    Err(failure) => Outcome::Failed(failure),
                }
            }
            Finish::Record(..) => Outcome::Failed(CaptureFailure::Other("Recordings are not available yet".into())),
        }
    }

    /// Geometry of every display, for the overlay panes.
    pub fn geometry(&self) -> Vec<DisplayGeometry> {
        self.frozen.iter().map(|d| d.geometry.clone()).collect()
    }
}
