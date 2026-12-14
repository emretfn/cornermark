//! The camera during a recording (R4; Swift `RecordingCamera.swift` and the camera half of
//! `RecordingController`): where camera pictures come from, the recording's [`CameraLook`], and
//! the bubble on screen.
//!
//! The recorder draws the camera into every frame ([`cornermark_record::camera`]); the bubble
//! window shows the same picture over the recorded area and is excluded from capture, like the
//! control bar, so the video holds the recorder's drawing only. A click on the bubble fills the
//! area with the camera and a second click brings the bubble back; a drag moves it, and it
//! settles in the nearest corner, which the next recording starts from.
//!
//! The camera's permission is read without asking; the recording panel's toggle asks (through
//! [`CameraServices::access`]), as Settings does in Swift.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cornermark_core::camera::{CameraBubble, CameraShape, CameraSize, CameraSpan, layout};
use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_core::grid_position::GridPosition;
use cornermark_l10n::tr;
use cornermark_record::camera::{CameraLook, CameraPacing, CameraSource, SyntheticCameraSource};
use cornermark_record::source::BgraFrame;
use cornermark_render::camera::{CameraPicture, bubble_picture};
use rune::{AppHandle, Cx, DisplayTarget, El, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, Pixels, Tx};

use super::sources::{PermissionAnswer, SourceAccess};
use super::{Recordings, Status};
use crate::settings::{self, RecordingPreferences};

/// Makes a camera source for one recording; `None` when there is no camera.
pub type MakeCamera = Arc<dyn Fn() -> Option<Box<dyn CameraSource>> + Send + Sync>;

/// What the camera reaches outside the app (Swift `AppEnvironment.cameraSource`, `cameraAccess`).
#[derive(Clone)]
pub struct CameraServices {
    pub source: MakeCamera,
    /// The camera's permission: read without asking, asked only from the recording panel's toggle.
    pub access: Arc<dyn SourceAccess>,
    /// The recording clock now, in seconds: the clock the frames are stamped with, so a
    /// full-screen span lands on the frames it covers.
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// Where the system's pointer is (global, y up), for dragging the bubble while its window
    /// moves under the pointer; `None` uses the drag's own travel (scripted runs, where the
    /// real pointer is not the one dragging).
    pub pointer: Arc<dyn Fn() -> Option<(f64, f64)> + Send + Sync>,
}

/// A permission that is always given: the synthetic camera's.
pub struct Allowed;

impl SourceAccess for Allowed {
    fn answer(&self) -> Option<PermissionAnswer> {
        Some(PermissionAnswer::Allowed)
    }
    fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true);
    }
}

/// The Mac's (or the PC's) camera permission: read with no prompt; asked only when someone turns
/// the camera on in the recording panel.
pub struct SystemCameraAccess;

impl SourceAccess for SystemCameraAccess {
    fn answer(&self) -> Option<PermissionAnswer> {
        Some(match cornermark_platform::camera_access() {
            cornermark_platform::DeviceAccess::Allowed => PermissionAnswer::Allowed,
            cornermark_platform::DeviceAccess::NotAsked => PermissionAnswer::NotAsked,
            _ => PermissionAnswer::Denied,
        })
    }
    fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
        cornermark_platform::camera::request_access(done);
    }
}

impl CameraServices {
    /// The synthetic camera (Swift `ScriptedCameraSource`, 640 × 360, realtime) on the synthetic
    /// display's clock: tests and isolated instances, which never open a camera.
    pub fn synthetic() -> CameraServices {
        CameraServices {
            source: Arc::new(|| Some(Box::new(SyntheticCameraSource::new(640, 360, CameraPacing::Realtime)) as Box<dyn CameraSource>)),
            access: Arc::new(Allowed),
            clock: Arc::new(|| cornermark_record::synthetic::clock_ns() as f64 / 1e9),
            pointer: Arc::new(|| None),
        }
    }

    /// The system's camera on the system's media clock. In an isolated instance
    /// ([`crate::places`]), the synthetic camera instead (Swift's isolated instance).
    pub fn live() -> CameraServices {
        let isolated = crate::places::is_isolated();
        if isolated {
            return CameraServices::synthetic();
        }
        CameraServices {
            source: Arc::new(|| cornermark_record::camera::LiveCameraSource::new().map(|s| Box::new(s) as Box<dyn CameraSource>)),
            access: Arc::new(SystemCameraAccess),
            clock: Arc::new(|| cornermark_platform::camera::host_clock_ns() as f64 / 1e9),
            pointer: Arc::new(cornermark_platform::pointer_location),
        }
    }
}

/// The settings' bubble as the recording starts it (Swift `CameraBubble` in `RecordingPreferences`).
pub fn bubble_of(p: &RecordingPreferences) -> CameraBubble {
    let c = p.camera;
    CameraBubble {
        is_visible: c.is_visible,
        shape: match c.shape {
            settings::CameraShape::Circle => CameraShape::Circle,
            settings::CameraShape::Square => CameraShape::Square,
            settings::CameraShape::Rectangle => CameraShape::Rectangle,
        },
        size: match c.size {
            settings::Size3::Small => CameraSize::Small,
            settings::Size3::Medium => CameraSize::Medium,
            settings::Size3::Large => CameraSize::Large,
        },
        position: c.position,
        is_mirrored: c.is_mirrored,
        full_screen: Vec::new(),
    }
}

pub(super) fn shape_of(s: crate::url_action::CameraShape) -> CameraShape {
    match s {
        crate::url_action::CameraShape::Circle => CameraShape::Circle,
        crate::url_action::CameraShape::Square => CameraShape::Square,
        crate::url_action::CameraShape::Rectangle => CameraShape::Rectangle,
    }
}

pub(super) fn size_of(s: crate::url_action::CameraSize) -> CameraSize {
    match s {
        crate::url_action::CameraSize::Small => CameraSize::Small,
        crate::url_action::CameraSize::Medium => CameraSize::Medium,
        crate::url_action::CameraSize::Large => CameraSize::Large,
    }
}

/// Where the bubble sits now in the recorded area (points, top-left origin): at rest, or filling
/// the area while full screen is on (Swift `CameraBubbleWindow.update`).
pub fn resting_frame(look: &CameraLook, area: Size) -> Option<cornermark_core::camera::CameraFrame> {
    let mut resting = look.current();
    resting.full_screen = if look.is_full_screen() { vec![CameraSpan { from: -1.0, to: f64::INFINITY }] } else { Vec::new() };
    layout::frame(&resting, area, 0.0)
}

/// The bubble's place on screen: the area's points have y down, the screen's (global) y up.
pub fn screen_rect(frame: &Rect, area: &Rect) -> Rect {
    Rect::new(area.min_x() + frame.min_x(), area.max_y() - frame.max_y(), frame.width(), frame.height())
}

/// The corner a drag that left the bubble's centre at `center` (global, y up) settles in.
pub fn corner_for_drop(center: (f64, f64), area: &Rect) -> GridPosition {
    GridPosition::corner_nearest(Point::new(center.0 - area.min_x(), area.max_y() - center.1), area.size)
}

/// What the bubble overlay shows.
#[derive(Default)]
pub struct Bubble {
    pub picture: Option<Pixels>,
    pub corner_radius: f32,
    pub is_full_screen: bool,
    pub hovering: bool,
    actions: Option<Arc<BubbleActions>>,
}

/// What the bubble's pointer does.
struct BubbleActions {
    /// A drag's travel in window points (y down); `ended` on release.
    dragged: Arc<dyn Fn(rune::Phase, f32, f32) + Send + Sync>,
}

/// The bubble (Swift `CameraBubbleView`): the camera picture in its shape, a button that toggles
/// full screen, with the hint on hover.
pub fn bubble_view(s: &Bubble, cx: &mut Cx<Bubble>) -> El {
    let t = cornermark_design::Theme::from_cx(cx).dark();
    let mut root = rune::el()
        .key("recording.camera")
        .role("button")
        .label(tr("Camera"))
        .help(if s.is_full_screen { tr("Shrinks the camera back to a bubble") } else { tr("Fills the recording with the camera") })
        .a11y_value(if s.is_full_screen { tr("Full screen") } else { tr("Bubble") })
        .w_full()
        .h_full()
        .radius(s.corner_radius)
        .fill(rune::Color::BLACK.mix(rune::Color::WHITE, 0.1))
        .hit()
        .on_hover_change(|s: &mut Bubble, hovering, _| s.hovering = hovering)
        .on_drag(|s: &mut Bubble, d, tx: &mut Tx| {
            tx.instant();
            if let Some(a) = &s.actions {
                (a.dragged)(d.phase, d.dx, d.dy);
            }
        });
    if let Some(px) = &s.picture {
        root = root.child(rune::el().absolute(0.0, 0.0).w_full().h_full().pixels(px));
    }
    if s.hovering {
        // Says what a click does, on hover only, so the bubble stays clean while someone talks.
        let side = cornermark_design::size::CONTROL;
        let symbol = if s.is_full_screen { "arrow.down.right.and.arrow.up.left" } else { "arrow.up.left.and.arrow.down.right" };
        let inset = (cornermark_design::space::S8).max(s.corner_radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2) - side / 4.0);
        let badge =
            rune::el().size(side, side).radius(side / 2.0).fill(t.c(cornermark_design::Role::BgHud)).center().a11y_hidden().child(
                cornermark_design::glyph::glyph(symbol, cornermark_design::size::ICON_SMALL, t.c(cornermark_design::Role::TextPrimary)),
            );
        let row = rune::row().absolute(0.0, inset).w_full().px(inset);
        let row = if cornermark_l10n::is_right_to_left() { row.child(badge) } else { row.child(rune::el().grow(1.0)).child(badge) };
        root = root.child(row.dir(rune::Direction::Ltr));
    }
    root
}

/// A drag of the bubble under way.
#[derive(Clone, Copy, Debug)]
struct Dragging {
    /// The bubble's rect when the drag began, global points (y up).
    start: Rect,
    pointer: Option<(f64, f64)>,
    moved: (f32, f32),
    dragged: bool,
}

/// The bubble window (Swift `CameraBubbleWindow`), made on first use and kept, hidden.
pub(super) struct BubbleWindow {
    app: AppHandle<crate::Shell>,
    recordings: Recordings,
    overlay: Mutex<Option<OverlayHandle<Bubble>>>,
    /// The recorded area (global, y up), its display's frame and the bubble's rect now.
    placed: Mutex<Option<(Rect, Rect, Rect)>>,
    dragging: Mutex<Option<Dragging>>,
    /// A picture is on its way to the screen: later ones are skipped meanwhile (Swift `CameraFeed`).
    busy: Arc<AtomicBool>,
}

impl BubbleWindow {
    fn overlay(self: &Arc<BubbleWindow>) -> OverlayHandle<Bubble> {
        let mut guard = self.overlay.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(o) = guard.as_ref() {
            return o.clone();
        }
        let drag = Arc::downgrade(self);
        let actions = Arc::new(BubbleActions {
            dragged: Arc::new(move |phase, dx, dy| {
                if let Some(me) = drag.upgrade() {
                    me.dragged(phase, dx, dy);
                }
            }),
        });
        let handle = self.app.overlay(move || {
            let spec = OverlaySpec::new("recording-camera", (216.0, 216.0), bubble_view)
                .options(OverlayOptions {
                    display: DisplayTarget::Primary,
                    input: OverlayInput::Regions,
                    ..super::controls::overlay_options()
                })
                .srgb_blend(true);
            (spec, Bubble { actions: Some(actions), ..Bubble::default() })
        });
        *guard = Some(handle.clone());
        handle
    }

    /// Shows, moves or closes the bubble to match the recording. UI thread.
    fn update(self: &Arc<BubbleWindow>, status: Status) {
        let look = self.recordings.camera_look();
        let (Some(look), Some(area), true) = (look, status.area, status.phase.is_running()) else { return self.close() };
        let Some(placed) = resting_frame(&look, area.size) else { return self.close() };
        let rect = screen_rect(&placed.rect, &area);
        let (display, frame) = super::controls::display_for(&area);
        let previous = self.placed.lock().unwrap_or_else(|e| e.into_inner()).replace((area, frame, rect));
        let overlay = self.overlay();
        let (radius, full) = (placed.corner_radius as f32, look.is_full_screen());
        overlay.update(move |b, _| {
            b.corner_radius = radius;
            b.is_full_screen = full;
        });
        if previous.map(|p| p.2) != Some(rect) {
            self.put(&overlay, &frame, &rect);
        }
        if previous.is_none() {
            overlay.set_display(display);
            overlay.show();
        }
    }

    fn put(&self, overlay: &OverlayHandle<Bubble>, frame: &Rect, rect: &Rect) {
        let [x, y, width, height] = super::controls::local_rect(rect, frame);
        overlay.set_placement(Some(OverlayPlacement::Rect { x, y, width, height }));
    }

    /// A camera picture for the bubble, on the camera's thread.
    fn picture(self: &Arc<BubbleWindow>, pixels: &BgraFrame) {
        let Some((area, _, rect)) = *self.placed.lock().unwrap_or_else(|e| e.into_inner()) else { return };
        let Some(look) = self.recordings.camera_look() else { return };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        // Drawn at twice the points, sharp on a Retina display.
        let (w, h) = ((rect.width() * 2.0).round().max(1.0) as u32, (rect.height() * 2.0).round().max(1.0) as u32);
        let radius = resting_frame(&look, area.size).map_or(0.0, |f| f.corner_radius) * 2.0;
        let picture = bubble_picture(&rgba(pixels), w, h, radius, look.current().is_mirrored);
        let px = Pixels::from_shared(picture.width(), picture.height(), picture.shared());
        let (me, overlay) = (self.clone(), self.overlay());
        self.app.update(move |_, _| {
            overlay.update(move |b, _| b.picture = Some(px));
            me.busy.store(false, Ordering::SeqCst);
        });
    }

    /// Moves the bubble with the pointer; a press without a move toggles full screen, and the end
    /// of a drag settles it in the nearest corner. UI thread.
    fn dragged(self: &Arc<BubbleWindow>, phase: rune::Phase, dx: f32, dy: f32) {
        let Some((area, frame, rect)) = *self.placed.lock().unwrap_or_else(|e| e.into_inner()) else { return };
        let full = self.recordings.camera_look().is_some_and(|l| l.is_full_screen());
        let mut dragging = self.dragging.lock().unwrap_or_else(|e| e.into_inner());
        if phase == rune::Phase::Down {
            *dragging = Some(Dragging { start: rect, pointer: self.recordings.screen_pointer(), moved: (0.0, 0.0), dragged: false });
            return;
        }
        let Some(mut d) = *dragging else { return };
        let travel = match (d.pointer, self.recordings.screen_pointer()) {
            (Some(a), Some(b)) => (b.0 - a.0, b.1 - a.1),
            _ => (f64::from(dx + d.moved.0), -f64::from(dy + d.moved.1)),
        };
        if !full && (d.dragged || travel.0.hypot(travel.1) >= 3.0) {
            d.dragged = true;
            let moved = d.start.offset_by(travel.0.round(), travel.1.round());
            d.moved = ((moved.min_x() - d.start.min_x()) as f32, -(moved.min_y() - d.start.min_y()) as f32);
            *self.placed.lock().unwrap_or_else(|e| e.into_inner()) = Some((area, frame, moved));
            self.put(&self.overlay(), &frame, &moved);
        }
        if phase != rune::Phase::Up {
            *dragging = Some(d);
            return;
        }
        *dragging = None;
        drop(dragging);
        if d.dragged {
            let now = self.placed.lock().unwrap_or_else(|e| e.into_inner()).map_or(rect, |p| p.2);
            let corner = corner_for_drop((now.mid_x(), now.mid_y()), &area);
            self.recordings.settle_camera(corner);
        } else {
            self.recordings.change_camera(crate::url_action::CameraChange::TOGGLE_FULL_SCREEN);
        }
    }

    fn close(&self) {
        self.placed.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.dragging.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(o) = self.overlay.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            o.update(|b, _| {
                b.picture = None;
                b.hovering = false;
            });
            o.hide();
        }
    }
}

/// Camera pictures are BGRA; the bubble on screen is RGBA.
fn rgba(f: &BgraFrame) -> CameraPicture {
    let row = f.width as usize * 4;
    let mut data = Vec::with_capacity(row * f.height as usize);
    for y in 0..f.height as usize {
        let start = y * f.stride;
        for p in f.data[start..start + row].as_chunks::<4>().0 {
            data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    CameraPicture::new(f.width, f.height, row, &data)
}

/// Shows the bubble while a recording with the camera runs.
pub(super) fn install(app: &mut rune::App<crate::Shell>, recordings: &Recordings) {
    let window = Arc::new(BubbleWindow {
        app: app.handle(),
        recordings: recordings.clone(),
        overlay: Mutex::default(),
        placed: Mutex::default(),
        dragging: Mutex::default(),
        busy: Arc::default(),
    });
    let feed = window.clone();
    recordings.on_camera_picture(Arc::new(move |pixels| feed.picture(pixels)));
    let app = app.handle();
    recordings.listen(Arc::new(move |status| {
        let window = window.clone();
        app.update(move |_, _| window.update(status));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_settles_in_the_corner_of_the_quarter_it_is_in() {
        let area = Rect::new(100.0, 50.0, 1280.0, 720.0);
        assert_eq!(corner_for_drop((150.0, 700.0), &area), GridPosition::TopLeft);
        assert_eq!(corner_for_drop((1300.0, 100.0), &area), GridPosition::BottomRight);
    }

    #[test]
    fn the_bubble_sits_on_screen_where_the_recorder_draws_it() {
        let area = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let look = CameraLook::new(CameraBubble::default());
        let f = resting_frame(&look, area.size).unwrap();
        assert_eq!(screen_rect(&f.rect, &area), Rect::new(29.0, 29.0, 216.0, 216.0));
        look.set_full_screen(true, 5.0);
        assert_eq!(resting_frame(&look, area.size).unwrap().rect, Rect::new(0.0, 0.0, 1280.0, 720.0));
    }
}
