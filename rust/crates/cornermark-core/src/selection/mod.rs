//! The capture overlay's selection: its geometry and the whole overlay lifecycle as one reducer, with no window and no
//! OS, so tests drive it (Swift `SelectionMachine.swift`, `SelectionSpace.swift`, `RectMath.swift`, `EdgeSnap.swift`, which
//! live in CornermarkCapture). Coordinates are global AppKit points: y up, bottom-left origin.

mod edge_snap;
mod machine;
pub mod rect_math;
mod space;

pub use edge_snap::EdgeSnap;
pub use machine::SelectionMachine;
pub use space::SelectionSpace;

pub use crate::document::CaptureKind;
use crate::geometry::{Point, Rect};

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayGeometry {
    pub id: u32,
    pub frame: Rect,
    pub scale: f64,
}

/// A window on screen when the overlay opened (Swift `WindowSnapshot`).
#[derive(Clone, Debug, PartialEq)]
pub struct WindowSnapshot {
    pub id: u32,
    pub title: String,
    pub app_name: String,
    /// Global AppKit points, bottom-left origin.
    pub frame: Rect,
}

/// A rect in global AppKit points. It may span displays, so it names none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub rect: Rect,
}

/// The only selection a scrolling capture accepts: the stitcher polls one display, so the rect is clipped to the
/// display that holds most of it and both travel together.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollArea {
    pub rect: Rect,
    pub display: DisplayGeometry,
}

impl ScrollArea {
    /// None when the selection lies on no display.
    pub fn clipping(selection: &Selection, displays: &[DisplayGeometry], cursor: Option<Point>) -> Option<ScrollArea> {
        let space = SelectionSpace::new(displays.to_vec());
        let display = space.dominant(&selection.rect, cursor)?.clone();
        let clipped = selection.rect.intersection(&display.frame);
        if clipped.is_empty() {
            return None;
        }
        Some(ScrollArea { rect: clipped, display })
    }
}

/// Whether a selection may run across displays. Scrolling cannot: its stitcher polls a single display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplaySpan {
    AcrossDisplays,
    WithinOneDisplay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// -1 / 0 / +1 on each axis, in AppKit orientation (y up).
    pub fn axes(self) -> (i32, i32) {
        match self {
            Handle::TopLeft => (-1, 1),
            Handle::Top => (0, 1),
            Handle::TopRight => (1, 1),
            Handle::Right => (1, 0),
            Handle::BottomRight => (1, -1),
            Handle::Bottom => (0, -1),
            Handle::BottomLeft => (-1, -1),
            Handle::Left => (-1, 0),
        }
    }

    pub fn position(self, r: &Rect) -> Point {
        let (x, y) = self.axes();
        Point::new(
            if x < 0 {
                r.min_x()
            } else if x > 0 {
                r.max_x()
            } else {
                r.mid_x()
            },
            if y < 0 {
                r.min_y()
            } else if y > 0 {
                r.max_y()
            } else {
                r.mid_y()
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AspectLock {
    Free,
    Ratio(i32, i32),
}

impl AspectLock {
    pub const PRESETS: [AspectLock; 5] =
        [AspectLock::Free, AspectLock::Ratio(1, 1), AspectLock::Ratio(4, 3), AspectLock::Ratio(16, 9), AspectLock::Ratio(3, 2)];

    /// Width / height, or None when free.
    pub fn value(self) -> Option<f64> {
        match self {
            AspectLock::Ratio(w, h) if h > 0 => Some(f64::from(w) / f64::from(h)),
            _ => None,
        }
    }
}

/// What a finished selection turns into: the toolbar's Scrolling, Timer and Record modes decide it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Intent {
    Area,
    Scrolling,
    Timer,
    Record,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolbarMode {
    Area,
    Window,
    Fullscreen,
    Scrolling,
    Timer,
    Record,
}

/// What a recording becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordingStyle {
    /// One finished video with the pointer in the picture.
    Video,
    /// A project whose pointer and edits stay changeable.
    Editing,
    /// One animated GIF with the pointer in the picture, made from the video once the recording ends.
    Gif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    /// Releasing the mouse commits (area, scrolling).
    Immediate,
    /// Releasing the mouse leaves an adjustable selection (all-in-one).
    Adjustable,
    Window,
    TimedFullscreen {
        seconds: i32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineConfig {
    pub flow: Flow,
    pub intent: Intent,
    pub aspect: AspectLock,
    pub timer_seconds: i32,
    pub displays: Vec<DisplayGeometry>,
    /// Front to back.
    pub windows: Vec<WindowSnapshot>,
    /// An adjustable overlay opens with this area already selected, when any of it lies on a display.
    pub remembered: Option<Rect>,
}

impl MachineConfig {
    /// The Swift initializer's defaults: area intent, free aspect, a 3 s timer, no windows, nothing remembered.
    pub fn new(flow: Flow, displays: Vec<DisplayGeometry>) -> MachineConfig {
        MachineConfig {
            flow,
            intent: Intent::Area,
            aspect: AspectLock::Free,
            timer_seconds: 3,
            displays,
            windows: vec![],
            remembered: None,
        }
    }

    /// Derived from `intent` so the two cannot disagree when the toolbar switches modes mid-session. A recording films
    /// one display, like the scrolling stitcher polls one.
    pub fn span(&self) -> DisplaySpan {
        if self.intent == Intent::Scrolling || self.intent == Intent::Record {
            DisplaySpan::WithinOneDisplay
        } else {
            DisplaySpan::AcrossDisplays
        }
    }

    /// A recording lines up with what it films, so its edges pull towards display and window edges.
    pub fn snaps_to_edges(&self) -> bool {
        self.intent == Intent::Record
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Area(Selection),
    /// The bool is `toggleShadow`: Option held at the click, which inverts the controller's shadow default.
    Window(WindowSnapshot, bool),
    Fullscreen(DisplayGeometry),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Finish {
    Capture(Target, CaptureKind),
    Record(Target, RecordingStyle),
    Scrolled,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollHint {
    Clear,
    ScrollSlower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollProgress {
    pub lines: i32,
    pub hint: ScrollHint,
}

impl Default for ScrollProgress {
    fn default() -> ScrollProgress {
        ScrollProgress { lines: 0, hint: ScrollHint::Clear }
    }
}

/// What the scroll stitcher made of one frame (Swift `ScrollStitcher.Outcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollOutcome {
    Started,
    Appended {
        lines: i32,
    },
    NoMovement,
    /// The view moved back toward content already captured. Ignored, and the reference frame stays at the furthest
    /// point so scrolling forward again resumes cleanly.
    ScrolledBackward,
    /// No offset explains the frame. Ignored; scroll less between frames.
    NoOverlap,
    SizeMismatch,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// The handle and the rect when the drag began.
    Resize(Handle, Rect),
    Move {
        grab: Point,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// Fixed when the drag begins: every display, or just the one it began on.
    pub space: SelectionSpace,
    pub start: Point,
    pub current: Point,
    pub aspect: AspectLock,
    /// Set while space is held: pointer motion translates the rect instead of resizing it.
    pub moving_from: Option<Point>,
    /// Set while Option is held: `start` is the centre and the rect grows both ways.
    pub from_center: bool,
}

impl Drag {
    pub fn rect(&self) -> Rect {
        let a = self.space.scale(self.start);
        let b = self.space.scale(self.current);
        let scale = if a < b { b } else { a };
        if self.from_center {
            rect_math::centered(self.start, self.current, self.aspect.value(), &self.space.bounds, scale)
        } else {
            rect_math::make(self.start, self.current, self.aspect.value(), &self.space.bounds, scale)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayState {
    Idle,
    Armed,
    Dragging(Drag),
    Adjusting(Selection, Option<Gesture>),
    WindowHover(Option<WindowSnapshot>),
    /// A recording's window, clicked and held until a start button or a key says how to record it.
    WindowPicked(WindowSnapshot),
    Countdown {
        remaining: i32,
        then: Target,
    },
    ScrollingCapture(ScrollArea, ScrollProgress),
    Finished(Finish),
}

/// Held modifier keys, with Swift's raw values: shift = 1, option = 2, command = 4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Modifiers = Modifiers(0);
    pub const SHIFT: Modifiers = Modifiers(1);
    pub const OPTION: Modifiers = Modifiers(2);
    pub const COMMAND: Modifiers = Modifiers(4);

    pub const fn from_bits(bits: u8) -> Modifiers {
        Modifiers(bits)
    }
    pub const fn bits(self) -> u8 {
        self.0
    }
    pub const fn contains(self, other: Modifiers) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Modifiers;
    fn bitor(self, r: Modifiers) -> Modifiers {
        Modifiers(self.0 | r.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Escape,
    Confirm,
    Space,
    Arrow(Arrow),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarAction {
    Mode(ToolbarMode),
    Aspect(AspectLock),
    Size { width: Option<f64>, height: Option<f64> },
    Capture,
    Record(RecordingStyle),
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Begin {
        cursor: Point,
    },
    Move(Point),
    Down(Point, Modifiers),
    Drag(Point, Modifiers),
    Up(Point, Modifiers),
    KeyDown(Key, Modifiers),
    KeyUp(Key),
    Modifiers(Modifiers),
    Toolbar(ToolbarAction),
    Tick,
    /// The stitcher's outcome and the page's height in lines so far.
    Scroll(ScrollOutcome, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitZone {
    Handle(Handle),
    Inside,
    Outside,
}
