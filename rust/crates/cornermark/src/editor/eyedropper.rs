//! The property bar's screen eyedropper (Swift `NSColorSampler` behind `prop.eyedropper`): the
//! user points at the screen and the colour under the pointer becomes the style's colour.
//!
//! The editor only knows [`ColorSampler`]. [`ScreenSampler`] is the live one: it freezes every
//! display through the capture's [`ScreenSource`] (ScreenCaptureKit on macOS, W2's desktop
//! duplication on Windows), shows the frozen picture on each display with a crosshair and a
//! loupe, and answers the pixel clicked; Esc cancels. Tests use a fake sampler and never read
//! the real screen.
//!
//! Differences from Swift (docs/windows-deviations.md lists them): `NSColorSampler` needs no
//! permission and sees Cornermark's own windows; a frozen capture needs Screen Recording (the
//! permission window opens when it is missing) and, like every capture, leaves out Cornermark's
//! windows, so the editor's own canvas cannot be sampled.

use std::sync::{Arc, Mutex};

use cornermark_capture::{Bitmap, CaptureFailure, DisplaySnapshot, ScreenSource};
use cornermark_core::document::Rgba;
use cornermark_core::geometry::Point;
use cornermark_design::{Role, Theme, radius, space, text as type_};
use rune::{
    AppHandle, Color, Cursor, Cx, Direction, DisplayTarget, El, ImageFilter, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput,
    OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, Phase, Pixels, Tx, el, text,
};

use crate::Shell;

/// What a pick ends with: the colour, or `None` when cancelled or the screen could not be read.
/// May run on any thread.
pub type Picked = Box<dyn FnOnce(Option<Rgba>) + Send>;

/// Lets the user pick a colour on the screen.
pub trait ColorSampler: Send + Sync {
    /// Starts a pick; `done` runs once, when it ends.
    fn pick(&self, done: Picked);
}

/// No screen to sample: every pick is cancelled at once.
pub struct NoSampler;

impl ColorSampler for NoSampler {
    fn pick(&self, done: Picked) {
        done(None);
    }
}

/// The colour of the pixel under `at` (global points, y up) on the frozen `displays`, opaque
/// sRGB as the screen showed it; `None` off every display.
pub fn color_at(displays: &[DisplaySnapshot], at: Point) -> Option<Rgba> {
    let d = displays.iter().find(|d| {
        let f = &d.geometry.frame;
        at.x >= f.min_x() && at.x < f.max_x() && at.y > f.min_y() && at.y <= f.max_y()
    })?;
    let f = &d.geometry.frame;
    let (px, py) = ((at.x - f.min_x()) * d.geometry.scale, (f.max_y() - at.y) * d.geometry.scale);
    let (w, h) = (d.image.width(), d.image.height());
    if w == 0 || h == 0 {
        return None;
    }
    let p = d.image.pixel((px.floor().max(0.0) as u32).min(w - 1), (py.floor().max(0.0) as u32).min(h - 1));
    Some(Rgba::new(f64::from(p[0]) / 255.0, f64::from(p[1]) / 255.0, f64::from(p[2]) / 255.0, 1.0))
}

/// The live sampler over the capture's screen source.
pub struct ScreenSampler {
    app: AppHandle<Shell>,
    source: Arc<dyn ScreenSource>,
    /// Opens the permission window when Screen Recording is missing.
    ask_permission: Arc<dyn Fn() + Send + Sync>,
    picking: Arc<Mutex<Option<Picking>>>,
}

/// A pick under way: its panes and what to call when it ends.
struct Picking {
    panes: Vec<OverlayHandle<PickPane>>,
    done: Option<Picked>,
}

impl ScreenSampler {
    pub fn new(app: AppHandle<Shell>, source: Arc<dyn ScreenSource>, ask_permission: Arc<dyn Fn() + Send + Sync>) -> ScreenSampler {
        ScreenSampler { app, source, ask_permission, picking: Arc::default() }
    }
}

impl ColorSampler for ScreenSampler {
    fn pick(&self, done: Picked) {
        if self.picking.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            done(None);
            return;
        }
        let (app, source, ask, picking) = (self.app.clone(), self.source.clone(), self.ask_permission.clone(), self.picking.clone());
        // Captures block: freeze the displays off the UI thread.
        std::thread::spawn(move || match source.displays() {
            Err(failure) => {
                crate::log::error(&format!("eyedropper: the screen could not be read: {failure}"));
                if failure == CaptureFailure::PermissionDenied {
                    ask();
                }
                done(None);
            }
            Ok(displays) => open_panes(&app, Arc::new(displays), picking, done),
        });
    }
}

/// One full-screen pane per display, each showing what that display showed.
fn open_panes(app: &AppHandle<Shell>, displays: Arc<Vec<DisplaySnapshot>>, picking: Arc<Mutex<Option<Picking>>>, done: Picked) {
    let mut panes = Vec::new();
    for (i, d) in displays.iter().enumerate() {
        let (displays, shared) = (displays.clone(), picking.clone());
        let size = (d.geometry.frame.width() as f32, d.geometry.frame.height() as f32);
        let target = DisplayTarget::Native(cornermark_platform::screen::native_display(d.geometry.id));
        let state = PickPane {
            index: i,
            backdrop: Pixels::from_shared(d.image.width(), d.image.height(), d.image.shared()),
            displays,
            pointer: None,
            finish: Arc::new(move |color| finish(&shared, color)),
        };
        let name = PANE_NAMES[i.min(PANE_NAMES.len() - 1)];
        let handle = app.overlay(move || {
            let spec = OverlaySpec::new(name, size, view)
                .options(OverlayOptions {
                    display: target,
                    placement: Some(OverlayPlacement::FullScreen),
                    level: OverlayLevel::AboveOverlays,
                    input: OverlayInput::Regions,
                    keys: KeyPolicy::OnDemand,
                    exclude_from_capture: true,
                    ..Default::default()
                })
                .on_key(on_key);
            (spec, state)
        });
        handle.show();
        if i == 0 {
            handle.request_keys();
        }
        panes.push(handle);
    }
    *picking.lock().unwrap_or_else(|e| e.into_inner()) = Some(Picking { panes, done: Some(done) });
}

/// Closes every pane and answers the pick.
fn finish(picking: &Arc<Mutex<Option<Picking>>>, color: Option<Rgba>) {
    let Some(mut p) = picking.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    for pane in &p.panes {
        pane.close();
    }
    if let Some(done) = p.done.take() {
        done(color);
    }
}

const PANE_NAMES: [&str; 8] =
    ["eyedropper-0", "eyedropper-1", "eyedropper-2", "eyedropper-3", "eyedropper-4", "eyedropper-5", "eyedropper-6", "eyedropper-7"];

/// One display's frozen picture while a pick is under way.
pub struct PickPane {
    index: usize,
    displays: Arc<Vec<DisplaySnapshot>>,
    backdrop: Pixels,
    /// The pointer in pane points (y down).
    pointer: Option<(f32, f32)>,
    finish: Arc<dyn Fn(Option<Rgba>) + Send + Sync>,
}

impl PickPane {
    fn snapshot(&self) -> &DisplaySnapshot {
        &self.displays[self.index]
    }

    /// A pane point (y down) in global points (y up).
    fn global(&self, x: f32, y: f32) -> Point {
        let f = &self.snapshot().geometry.frame;
        Point::new(f.min_x() + f64::from(x), f.max_y() - f64::from(y))
    }
}

fn on_key(p: &mut PickPane, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key == Key::Escape {
        (p.finish)(None);
        return true;
    }
    false
}

fn view(p: &PickPane, cx: &mut Cx<PickPane>) -> El {
    let t = Theme::from_cx(cx).dark();
    let f = &p.snapshot().geometry.frame;
    let (w, h) = (f.width() as f32, f.height() as f32);
    let mut root = el()
        .key("eyedropper.pane")
        .w_full()
        .h_full()
        .hit()
        .dir(Direction::Ltr)
        .instant_changes()
        .cursor(Cursor::Crosshair)
        .on_pointer_move_local(|p: &mut PickPane, e, tx| {
            tx.instant();
            p.pointer = Some((e.x, e.y));
        })
        .on_drag(|p: &mut PickPane, drag, tx| {
            tx.instant();
            match drag.phase {
                Phase::Down | Phase::Move => p.pointer = Some((drag.x, drag.y)),
                Phase::Up if drag.cancelled() || drag.escaped() => (p.finish)(None),
                Phase::Up => {
                    let color = color_at(&p.displays, p.global(drag.x, drag.y));
                    (p.finish)(color);
                }
            }
        })
        .child(
            el().key("eyedropper.backdrop")
                .size(w, h)
                .pin(Some(0.0), Some(0.0), None, None)
                .pixels(&p.backdrop)
                .image_filter(ImageFilter::Nearest),
        );
    if let Some((x, y)) = p.pointer {
        root = root.child(loupe(p, x, y, w, h, t));
    }
    root
}

/// The magnifier beside the pointer: 15 × 15 pixels around it and the colour's hex value.
fn loupe(p: &PickPane, x: f32, y: f32, w: f32, h: f32, t: Theme) -> El {
    let d = p.snapshot();
    let picture: &Bitmap = &d.image;
    let s = d.geometry.scale as f32;
    let center = ((x * s).floor() as i64, (y * s).floor() as i64);
    let (cells, hex) = crate::capture::overlay::loupe_sample(picture, center);
    let n = (crate::capture::overlay::LOUPE_RADIUS * 2 + 1) as usize;
    let cell = 9.0;
    let side = cell * n as f32;
    let (info, gap) = (28.0, 24.0);
    let mut ox = x + gap;
    let mut oy = y + gap;
    if ox + side > w - 6.0 {
        ox = x - gap - side;
    }
    if oy + side + info > h - 6.0 {
        oy = y - gap - side - info;
    }
    let mut grid = el().key("eyedropper.loupe.cells").size(side, side);
    for (i, c) in cells.iter().enumerate() {
        let (cx, cy) = ((i % n) as f32 * cell, (i / n) as f32 * cell);
        grid = grid.child(el().size(cell, cell).pin(Some(cx), Some(cy), None, None).fill(color(*c)));
    }
    let mid = (n / 2) as f32 * cell;
    grid = grid.child(el().size(cell, cell).pin(Some(mid), Some(mid), None, None).border(1.0, t.c(Role::TextPrimary)));
    el().key("eyedropper.loupe")
        .pin(Some(ox.max(6.0)), Some(oy.max(6.0)), None, None)
        .w(side)
        .radius(radius::MD)
        .fill(t.c(Role::BgHud))
        .border(1.0, t.c(Role::Separator))
        .child(grid)
        .child(el().h(info).w(side).center().px(space::S8).child(text(hex).font(type_::READOUT).color(t.c(Role::TextPrimary))))
}

fn color(p: [u8; 4]) -> Color {
    Color { r: f32::from(p[0]) / 255.0, g: f32::from(p[1]) / 255.0, b: f32::from(p[2]) / 255.0, a: f32::from(p[3]) / 255.0 }
}
