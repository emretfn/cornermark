//! One open overlay, without windows (Swift `CaptureSession` + `CaptureController.resolve` for
//! the flows C1 opens): every input goes through the selection machine, and how the machine
//! ends becomes a picture cut from the displays as they were when the overlay opened.

use cornermark_capture::{Bitmap, CaptureFailure, DisplaySnapshot, ScreenSource, area};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{DisplayGeometry, Finish, Flow, Input, MachineConfig, OverlayState, SelectionMachine, Target};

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
        Session::new(displays, MachineConfig::new(Flow::Immediate, geometry), cursor)
    }

    /// A session over `displays` that runs `config` (Swift `present`): the all-in-one overlay
    /// (`Flow::Adjustable`), the timer (`Flow::TimedFullscreen`), and so on. The machine has begun
    /// with the pointer at `cursor`; a timed flow is already counting down.
    pub fn new(displays: Vec<DisplaySnapshot>, config: MachineConfig, cursor: Point) -> Session {
        let mut machine = SelectionMachine::new(config);
        machine.send(Input::Begin { cursor });
        let ended = matches!(machine.state, OverlayState::Finished(_));
        Session { machine, frozen: displays, ended, last_selection: None }
    }

    /// The seconds still to count, while the timer runs.
    pub fn countdown(&self) -> Option<i32> {
        match self.machine.state {
            OverlayState::Countdown { remaining, .. } => Some(remaining),
            _ => None,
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

    /// Turns how the session ended into its outcome, from the frozen displays (Swift `resolve`
    /// without a fresh capture: the timer (C3) and window captures (C4) take theirs from the source).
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
            Finish::Capture(Target::Window(..), _) | Finish::Record(..) => {
                Outcome::Failed(CaptureFailure::Other("Window captures and recordings are not available yet".into()))
            }
        }
    }

    /// [`Session::resolve`], except that a timed capture pictures its displays afresh from
    /// `source`, as they are when the countdown ends (Swift `resolve` with `fresh`). Blocks: call
    /// it off the UI thread, once the overlay has left the screen.
    pub fn resolve_with(&mut self, finish: &Finish, source: &dyn ScreenSource) -> Outcome {
        let Finish::Capture(target, kind @ CaptureKind::Timed) = finish else { return self.resolve(finish) };
        match target {
            Target::Area(selection) => {
                let mut touched: Vec<u32> = self
                    .frozen
                    .iter()
                    .filter(|d| !d.geometry.frame.intersection(&selection.rect).is_empty())
                    .map(|d| d.geometry.id)
                    .collect();
                touched.sort_unstable();
                let mut fresh = Vec::with_capacity(touched.len());
                for id in touched {
                    match source.display(id) {
                        Ok(d) => fresh.push(d),
                        Err(e) => return Outcome::Failed(e),
                    }
                }
                match area::composite(&selection.rect, &fresh) {
                    Some(shot) => {
                        self.last_selection = Some(selection.rect);
                        Outcome::Captured(CaptureOutput { image: shot.image, kind: *kind, point_scale: shot.point_scale })
                    }
                    None => Outcome::Failed(CaptureFailure::Other("The selection is empty".into())),
                }
            }
            Target::Fullscreen(display) => match source.display(display.id) {
                Ok(d) => Outcome::Captured(CaptureOutput { image: d.image, kind: *kind, point_scale: d.geometry.scale }),
                Err(e) => Outcome::Failed(e),
            },
            Target::Window(..) => self.resolve(finish),
        }
    }

    /// Geometry of every display, for the overlay panes.
    pub fn geometry(&self) -> Vec<DisplayGeometry> {
        self.frozen.iter().map(|d| d.geometry.clone()).collect()
    }
}

/// The part of `previous` still on `displays`, or `None` when none of it is (Swift
/// `PreviousSelection.recapturable`): a display that went away just adds nothing.
pub fn recapturable(previous: &Rect, displays: &[DisplaySnapshot]) -> Option<Rect> {
    let screen = displays.iter().fold(Rect::NULL, |acc, d| acc.union(&d.geometry.frame));
    let kept = previous.intersection(&screen);
    (!kept.is_empty()).then_some(kept)
}

/// Capture Previous Area without an overlay (Swift `run(.previousArea)`): the remembered area
/// cut from `displays` as they are now. `None` when none of it is on a display any more: the
/// caller then lets the person pick a new area.
pub fn previous_area(previous: &Rect, displays: &[DisplaySnapshot]) -> Option<CaptureOutput> {
    let rect = recapturable(previous, displays)?;
    let shot = area::composite(&rect, displays)?;
    Some(CaptureOutput { image: shot.image, kind: CaptureKind::Area, point_scale: shot.point_scale })
}
