//! The capture overlay on one display (Swift `OverlayPanel`, `BackdropView`, `ChromeView`,
//! `Loupe`): the display's frozen picture, the dim around the selection, its border and handles,
//! the crosshair, the loupe and the size badge. Every display has its own pane; all of them show
//! one shared [`Session`] and send their input into it.
//!
//! Geometry: the session works in global AppKit points (y up); a pane draws in its own points
//! from its top-left (y down). [`Pane::global`] and [`Pane::local`] convert.

use std::sync::{Arc, Mutex};

use cornermark_capture::Bitmap;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{
    Arrow, DisplayGeometry, Gesture, Handle, HitZone, Input, Intent, Key as MachineKey, Modifiers, OverlayState, SelectionMachine,
    WindowSnapshot,
};
use cornermark_design::{Elevation, Role, Theme, radius, size, space, text as type_};
use cornermark_l10n::tr_args;
use rune::{Color, Cursor, Cx, Direction, El, ImageFilter, Key, KeyEvent, Mods, Phase, Pixels, Tx, el, text};

use super::session::Session;

/// What a pane tells the capture controller after an input.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The session changed: the other panes redraw. Carries the pane's display id.
    Changed(u32),
    /// The session ended with this input.
    Finished(cornermark_core::selection::Finish),
    /// The pointer is over this display now (it takes the keys there).
    PointerOn(u32),
}

/// Hears the panes. `None` in previews and tests that drive one pane alone.
pub type Listener = Arc<dyn Fn(Notice) + Send + Sync>;

/// The session every pane shows, `None` while no capture is open.
pub type SharedSession = Arc<Mutex<Option<Session>>>;

/// One display's overlay state.
pub struct Pane {
    /// Which display, and where it sits in global points.
    pub display: DisplayGeometry,
    /// The display's frozen picture.
    pub backdrop: Option<Pixels>,
    pub session: SharedSession,
    pub listener: Option<Listener>,
    /// Bumped to redraw from outside (another pane changed the session).
    pub revision: u64,
    /// The all-in-one toolbar's size fields and aspect menu (C3).
    pub width_edit: rune::TextEdit,
    pub height_edit: rune::TextEdit,
    pub aspect_menu: cornermark_design::SelectState,
    /// What the recording panel's toggles, options and help reach (R2).
    pub panel: super::record_panel::SharedHooks,
}

impl std::fmt::Debug for Pane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pane").field("display", &self.display).field("revision", &self.revision).finish_non_exhaustive()
    }
}

impl Pane {
    pub fn new(display: DisplayGeometry, session: SharedSession, listener: Option<Listener>) -> Pane {
        Pane {
            display,
            backdrop: None,
            session,
            listener,
            revision: 0,
            width_edit: rune::TextEdit::default(),
            height_edit: rune::TextEdit::default(),
            aspect_menu: cornermark_design::SelectState::default(),
            panel: super::record_panel::SharedHooks::default(),
        }
    }

    /// Shows `picture` behind the chrome.
    pub fn set_backdrop(&mut self, picture: &Bitmap) {
        self.backdrop = Some(Pixels::from_shared(picture.width(), picture.height(), picture.shared()));
    }

    /// A pane point (y down) in global points (y up).
    pub fn global(&self, x: f32, y: f32) -> Point {
        let f = &self.display.frame;
        Point::new(f.min_x() + f64::from(x), f.max_y() - f64::from(y))
    }

    /// A global rect as this pane's `[x, y, w, h]`, y down.
    pub fn local(&self, r: &Rect) -> [f64; 4] {
        let f = &self.display.frame;
        [r.min_x() - f.min_x(), f.max_y() - r.max_y(), r.width(), r.height()]
    }

    fn size(&self) -> (f64, f64) {
        (self.display.frame.width(), self.display.frame.height())
    }

    /// Feeds `input` to the session and tells the listener what came of it.
    pub fn send(&mut self, input: Input) {
        let finish = {
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_mut() else { return };
            session.send(input)
        };
        self.sync_fields();
        if let Some(listener) = &self.listener {
            match finish {
                Some(finish) => listener(Notice::Finished(finish)),
                None => listener(Notice::Changed(self.display.id)),
            }
        }
    }
}

/// Swift's `Modifiers(NSEvent.ModifierFlags)`: Shift, Option (Alt) and Command (Ctrl off macOS).
pub fn modifiers(m: Mods) -> Modifiers {
    let mut out = Modifiers::NONE;
    if m.shift {
        out = out | Modifiers::SHIFT;
    }
    if m.alt {
        out = out | Modifiers::OPTION;
    }
    if m.cmd {
        out = out | Modifiers::COMMAND;
    }
    out
}

/// The overlay's keys (Swift `Key(NSEvent)`): Escape, Return, Space, the arrows.
fn machine_key(key: &Key) -> Option<MachineKey> {
    match key {
        Key::Escape => Some(MachineKey::Escape),
        Key::Enter => Some(MachineKey::Confirm),
        Key::Text(t) if t == " " => Some(MachineKey::Space),
        Key::Left => Some(MachineKey::Arrow(Arrow::Left)),
        Key::Right => Some(MachineKey::Arrow(Arrow::Right)),
        Key::Up => Some(MachineKey::Arrow(Arrow::Up)),
        Key::Down => Some(MachineKey::Arrow(Arrow::Down)),
        _ => None,
    }
}

/// `OverlaySpec::on_key`: a key down, or a modifier pressed or let go on its own.
pub fn on_key(pane: &mut Pane, event: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if matches!(event.key, Key::Modifier { .. }) {
        pane.send(Input::Modifiers(modifiers(event.mods)));
        return false;
    }
    // ⌘ chords pass through (Swift lets Command shortcuts reach the system).
    if event.mods.cmd && !matches!(event.key, Key::Escape) {
        return false;
    }
    match machine_key(&event.key) {
        Some(key) => {
            pane.send(Input::KeyDown(key, modifiers(event.mods)));
            true
        }
        None => false,
    }
}

fn on_key_up(pane: &mut Pane, event: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if matches!(event.key, Key::Modifier { .. }) {
        pane.send(Input::Modifiers(modifiers(event.mods)));
        return false;
    }
    match machine_key(&event.key) {
        Some(key) => {
            pane.send(Input::KeyUp(key));
            true
        }
        None => false,
    }
}

/// The view of one display's overlay.
pub fn view(pane: &Pane, cx: &mut Cx<Pane>) -> El {
    let t = Theme::from_cx(cx).dark();
    let guard = pane.session.lock().unwrap_or_else(|e| e.into_inner());
    let machine = guard.as_ref().map(Session::machine);
    let (w, h) = pane.size();
    let mut root = el()
        .key("capture.overlay")
        .w_full()
        .h_full()
        .hit()
        // A picture of the screen: never mirrored, whatever the language.
        .dir(Direction::Ltr)
        .motion(rune::Spring::NONE)
        .instant_changes()
        .cursor(machine.map_or(Cursor::Crosshair, cursor))
        .on_pointer_move_local(|p: &mut Pane, e, tx| {
            tx.instant();
            if let Some(listener) = &p.listener {
                listener(Notice::PointerOn(p.display.id));
            }
            let at = p.global(e.x, e.y);
            p.send(Input::Move(at));
        })
        .on_drag(|p: &mut Pane, drag, tx| {
            tx.instant();
            let at = p.global(drag.x, drag.y);
            let mods = modifiers(tx.mods());
            match drag.phase {
                Phase::Down => p.send(Input::Down(at, mods)),
                Phase::Move => p.send(Input::Drag(at, mods)),
                Phase::Up if drag.escaped() => p.send(Input::KeyDown(MachineKey::Escape, Modifiers::NONE)),
                Phase::Up => p.send(Input::Up(at, mods)),
            }
        })
        .on_key_up(on_key_up);
    if let Some(backdrop) = &pane.backdrop {
        root = root.child(
            el().key("capture.backdrop")
                .size(w as f32, h as f32)
                .pin(Some(0.0), Some(0.0), None, None)
                .pixels(backdrop)
                .image_filter(ImageFilter::Nearest),
        );
    }
    if let Some(m) = machine {
        let picture = guard.as_ref().and_then(|s| s.display(pane.display.id)).map(|d| &d.image);
        // The all-in-one toolbar, or in a recording the recording panel. One of them, never both.
        let recording = m.config.intent == Intent::Record;
        let placed = if recording {
            super::record_panel::place(m, super::record_panel::pill_size())
        } else {
            super::toolbar::place(m, super::toolbar::pill_size())
        };
        let pill = placed.map(|(d, r)| (d.id == pane.display.id, pane.local(&r)));
        let avoid = pill.and_then(|(here, r)| here.then_some(r));
        for part in chrome(pane, m, picture, avoid, t) {
            root = root.child(part);
        }
        if let Some(local) = avoid {
            root = root.child(if recording {
                super::record_panel::view(pane, m, local, t, cx)
            } else {
                super::toolbar::view(pane, m, local, t, cx)
            });
        }
    }
    root
}

/// Swift `ChromeView.desiredCursor`.
fn cursor(m: &SelectionMachine) -> Cursor {
    match &m.state {
        OverlayState::WindowHover(_) | OverlayState::WindowPicked(_) => Cursor::Pointer,
        OverlayState::Adjusting(_, gesture) => {
            if matches!(gesture, Some(Gesture::Move { .. })) {
                return Cursor::Grabbing;
            }
            match m.hit_zone(m.cursor) {
                HitZone::Inside => Cursor::Grab,
                HitZone::Outside => Cursor::Crosshair,
                HitZone::Handle(Handle::Left | Handle::Right) => Cursor::ResizeEw,
                HitZone::Handle(Handle::Top | Handle::Bottom) => Cursor::ResizeNs,
                HitZone::Handle(_) => Cursor::Crosshair,
            }
        }
        _ => Cursor::Crosshair,
    }
}

/// An element at `[x, y, w, h]` in pane points.
fn at(r: [f64; 4]) -> El {
    el().size(r[2] as f32, r[3] as f32).pin(Some(r[0] as f32), Some(r[1] as f32), None, None)
}

fn inset(r: [f64; 4], d: f64) -> [f64; 4] {
    [r[0] + d, r[1] + d, r[2] - 2.0 * d, r[3] - 2.0 * d]
}

fn intersect(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// Everything drawn over the picture, for the machine's state (Swift `ChromeView.draw`).
fn chrome(pane: &Pane, m: &SelectionMachine, picture: Option<&Bitmap>, toolbar: Option<[f64; 4]>, t: Theme) -> Vec<El> {
    let mut out = Vec::new();
    let cursor_here = m.cursor_display().is_some_and(|d| d.id == pane.display.id);
    let c = pane.local(&Rect::new(m.cursor.x, m.cursor.y, 0.0, 0.0));
    let cursor = (c[0], c[1]);
    match &m.state {
        OverlayState::Armed => {
            if cursor_here {
                crosshair(&mut out, pane, cursor, t);
                loupe(&mut out, pane, cursor, picture, t);
            }
        }
        OverlayState::Dragging(d) => {
            selection_part(&mut out, pane, m, &d.rect(), false, true, toolbar, t);
            if cursor_here {
                crosshair(&mut out, pane, cursor, t);
                loupe(&mut out, pane, cursor, picture, t);
            }
        }
        OverlayState::Adjusting(sel, gesture) => {
            // A recording's panel shows the size in its fields, so the badge would say it twice.
            selection_part(&mut out, pane, m, &sel.rect, true, m.config.intent != Intent::Record, toolbar, t);
            if matches!(gesture, Some(Gesture::Resize(..))) && cursor_here {
                loupe(&mut out, pane, cursor, picture, t);
            }
        }
        OverlayState::WindowHover(w) => {
            let (pw, ph) = pane.size();
            let r = w.as_ref().and_then(|w| intersect(pane.local(&w.frame), [0.0, 0.0, pw, ph]));
            dim(&mut out, [0.0, 0.0, pw, ph], r, t);
            if let (Some(w), Some(r)) = (w, r) {
                window_highlight(&mut out, r, Some(w), t);
            }
        }
        OverlayState::WindowPicked(w) => {
            let (pw, ph) = pane.size();
            let r = intersect(pane.local(&w.frame), [0.0, 0.0, pw, ph]);
            dim(&mut out, [0.0, 0.0, pw, ph], r, t);
            // The panel in the middle shows the size, so the picked window keeps only its outline.
            if let Some(r) = r {
                window_highlight(&mut out, r, None, t);
            }
        }
        // The countdown (C3) and scrolling (C5) draw their own chrome.
        _ => {}
    }
    out
}

/// The window under the pointer: an accent wash, a dark halo and an accent border, and its app
/// and size in a pill in the middle (Swift `drawWindowHighlight`). `r` is its visible part in pane
/// points; `label` is the window to name, `None` for the outline alone.
fn window_highlight(out: &mut Vec<El>, r: [f64; 4], label: Option<&WindowSnapshot>, t: Theme) {
    out.push(at(r).key("capture.window").fill(t.c(Role::AccentWash)));
    // Swift strokes a 1 pt halo centred 0.5 pt outside, and a 2 pt border centred 1 pt inside.
    out.push(at(inset(r, -1.0)).border(1.0, t.c(Role::SelectionHalo)));
    out.push(at(r).border(2.0, t.c(Role::AccentSolid)));
    let Some(w) = label else { return };
    let dims = readout_size(w.frame.width(), w.frame.height());
    let content = [w.app_name.as_str(), dims.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("  ");
    let (pw, ph) = (text_width(&content).ceil() + 2.0 * f64::from(space::S8), f64::from(size::CONTROL_SMALL));
    out.push(pill([r[0] + r[2] / 2.0 - pw / 2.0, r[1] + r[3] / 2.0 - ph / 2.0, pw, ph], &content, t));
}

/// The dim with a hole, the border and handles, and the size badge on the display that carries it.
#[allow(clippy::too_many_arguments)]
fn selection_part(
    out: &mut Vec<El>,
    pane: &Pane,
    m: &SelectionMachine,
    r: &Rect,
    handles: bool,
    badge: bool,
    toolbar: Option<[f64; 4]>,
    t: Theme,
) {
    let (w, h) = pane.size();
    let bounds = [0.0, 0.0, w, h];
    let rect = pane.local(r);
    let visible = intersect(rect, bounds);
    dim(out, bounds, visible, t);
    if intersect(inset(rect, -2.0), bounds).is_some() {
        // Swift strokes 1 pt lines centred 1.5 pt and 0.5 pt outside the rect.
        out.push(at(inset(rect, -2.0)).border(1.0, t.c(Role::SelectionHalo)));
        out.push(at(inset(rect, -1.0)).border(1.0, t.c(Role::SelectionStroke)));
        if handles {
            for handle in Handle::ALL {
                let p = handle.position(r);
                let [cx, cy, ..] = pane.local(&Rect::new(p.x, p.y, 0.0, 0.0));
                let dot = [cx - 4.5, cy - 4.5, 9.0, 9.0];
                if intersect(dot, bounds).is_none() {
                    continue;
                }
                out.push(at(inset(dot, -1.0)).radius(5.5).fill(t.c(Role::SelectionHalo)));
                out.push(at(dot).radius(4.5).fill(t.c(Role::SelectionStroke)));
            }
        }
    }
    if badge
        && let Some(visible) = visible
        && m.chrome_display(r).is_some_and(|d| d.id == pane.display.id)
    {
        size_badge(out, pane, &readout_size(r.width(), r.height()), visible, toolbar, t);
    }
}

/// The scrim everywhere but `hole` (four bands, as an even-odd fill would leave it).
fn dim(out: &mut Vec<El>, bounds: [f64; 4], hole: Option<[f64; 4]>, t: Theme) {
    let scrim = t.c(Role::BgScrim);
    let [_, _, w, h] = bounds;
    let bands = match hole {
        None => vec![bounds],
        Some([x, y, hw, hh]) => vec![[0.0, 0.0, w, y], [0.0, y + hh, w, h - y - hh], [0.0, y, x, hh], [x + hw, y, w - x - hw, hh]],
    };
    for band in bands.into_iter().filter(|b| b[2] > 0.0 && b[3] > 0.0) {
        out.push(at(band).fill(scrim));
    }
}

fn crosshair(out: &mut Vec<El>, pane: &Pane, (x, y): (f64, f64), t: Theme) {
    let (w, h) = pane.size();
    for (width, role) in [(3.0, Role::SelectionHalo), (1.0, Role::SelectionStroke)] {
        out.push(at([0.0, y - width / 2.0, w, width]).fill(t.c(role)));
        out.push(at([x - width / 2.0, 0.0, width, h]).fill(t.c(role)));
    }
}

/// A number the overlay shows, in the language's digits, never grouped (Swift `Readout.number`).
pub fn readout_number(n: i64) -> String {
    let loc = cornermark_l10n::current();
    let digits: String = n.unsigned_abs().to_string().chars().map(|c| loc.format(i64::from(c.to_digit(10).unwrap_or(0)))).collect();
    if n < 0 { format!("-{digits}") } else { digits }
}

/// "1920 × 1080" (Swift `Readout.size`).
pub fn readout_size(width: f64, height: f64) -> String {
    tr_args(
        "{width} × {height}",
        &[("width", readout_number(width.round() as i64).into()), ("height", readout_number(height.round() as i64).into())],
    )
}

/// "412, 96" (Swift `Readout.point`).
pub fn readout_point(x: i64, y: i64) -> String {
    tr_args("{x}, {y}", &[("x", readout_number(x).into()), ("y", readout_number(y).into())])
}

fn text_width(s: &str) -> f64 {
    f64::from(rune::text::measure(s, &[], type_::READOUT, None).0)
}

/// A readout pill: HUD fill, small radius, raised (Swift `ChromeView.drawPill`).
fn pill(rect: [f64; 4], content: &str, t: Theme) -> El {
    Elevation::RAISED.apply(
        at(rect)
            .key("capture.badge")
            .radius(radius::SM)
            .continuous_corners()
            .fill(t.c(Role::BgHud))
            .center()
            .child(text(content.to_owned()).font(type_::READOUT).color(t.c(Role::TextPrimary))),
    )
}

/// The size badge beside the visible part of the selection (Swift `drawBadge`): below it, else
/// above it, else inside its top-left corner, clear of the toolbar.
fn size_badge(out: &mut Vec<El>, pane: &Pane, content: &str, r: [f64; 4], toolbar: Option<[f64; 4]>, t: Theme) {
    let (w, h) = pane.size();
    let (pw, ph) = (text_width(content).ceil() + 2.0 * f64::from(space::S8), f64::from(size::CONTROL_SMALL));
    let x = r[0].max(4.0).min(w - pw - 4.0);
    // Swift's candidates in y-up: above the top edge, below the bottom, inside the top corner.
    let candidates = [[x, r[1] - 7.0 - ph], [x, r[1] + r[3] + 7.0], [x + 6.0, r[1] + 28.0 - ph]];
    let avoid = toolbar.map(|r| inset(r, -6.0));
    let fits = |p: &[f64; 2]| {
        p[0] >= 2.0
            && p[1] >= 2.0
            && p[0] + pw <= w - 2.0
            && p[1] + ph <= h - 2.0
            && avoid.is_none_or(|a| intersect(a, [p[0], p[1], pw, ph]).is_none())
    };
    let [px, py] = candidates.iter().find(|p| fits(p)).copied().unwrap_or(candidates[2]);
    out.push(pill([px, py, pw, ph], content, t));
}

/// Radius of the loupe's pixel patch: 15 × 15 pixels.
pub const LOUPE_RADIUS: i64 = 7;

/// The pixels around `center` (top-left image pixels), transparent outside the picture, and the
/// centre's `#RRGGBB` (Swift `Loupe.sample`).
pub fn loupe_sample(picture: &Bitmap, center: (i64, i64)) -> (Vec<[u8; 4]>, String) {
    let n = LOUPE_RADIUS * 2 + 1;
    let mut cells = Vec::with_capacity((n * n) as usize);
    for dy in -LOUPE_RADIUS..=LOUPE_RADIUS {
        for dx in -LOUPE_RADIUS..=LOUPE_RADIUS {
            let (x, y) = (center.0 + dx, center.1 + dy);
            let inside = x >= 0 && y >= 0 && x < i64::from(picture.width()) && y < i64::from(picture.height());
            cells.push(if inside { picture.pixel(x as u32, y as u32) } else { [0, 0, 0, 0] });
        }
    }
    let c = cells[(LOUPE_RADIUS * n + LOUPE_RADIUS) as usize];
    (cells, format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
}

fn color(p: [u8; 4]) -> Color {
    Color { r: f32::from(p[0]) / 255.0, g: f32::from(p[1]) / 255.0, b: f32::from(p[2]) / 255.0, a: f32::from(p[3]) / 255.0 }
}

/// The magnifier beside the pointer (Swift `ChromeView.drawLoupe`).
fn loupe(out: &mut Vec<El>, pane: &Pane, (x, y): (f64, f64), picture: Option<&Bitmap>, t: Theme) {
    let Some(picture) = picture else { return };
    let (w, h) = pane.size();
    let n = (LOUPE_RADIUS * 2 + 1) as f64;
    let (cell, info, gap) = (9.0, 44.0, 24.0);
    let side = n * cell;
    let s = pane.display.scale;
    let px = ((x * s).floor() as i64).clamp(0, i64::from(picture.width()) - 1);
    let py = ((y * s).floor() as i64).clamp(0, i64::from(picture.height()) - 1);
    let (cells, hex) = loupe_sample(picture, (px, py));

    // Swift places it in y-up points: right of and below the pointer, flipped when it runs out.
    let up_y = h - y;
    let mut ox = x + gap;
    let mut oy = up_y - gap - side - info;
    if ox + side > w - 6.0 {
        ox = x - gap - side;
    }
    if oy < 6.0 {
        oy = up_y + gap;
    }
    ox = ox.max(6.0);
    oy = oy.min(h - side - info - 6.0);
    let top = h - (oy + side + info);
    let total = [ox, top, side, side + info];

    let mut card = Elevation::HUD
        .apply(at(total).key("capture.loupe").radius(radius::LG).continuous_corners().fill(t.c(Role::BgHud).alpha(1.0)))
        .clip_rounded(radius::LG);
    let local = |r: [f64; 4]| el().size(r[2] as f32, r[3] as f32).pin(Some(r[0] as f32), Some(r[1] as f32), None, None);
    for (i, p) in cells.iter().enumerate() {
        let (col, row) = ((i as i64 % (n as i64)) as f64, (i as i64 / (n as i64)) as f64);
        if p[3] > 0 {
            card = card.child(local([col * cell, row * cell, cell, cell]).fill(color(*p)));
        }
    }
    let grid = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.22 };
    for i in 0..=(n as i64) {
        let d = i as f64 * cell - 0.25;
        card = card.child(local([d, 0.0, 0.5, side]).fill(grid)).child(local([0.0, d, side, 0.5]).fill(grid));
    }
    let centre = LOUPE_RADIUS as f64 * cell;
    card = card
        .child(local([centre - 1.75, centre - 1.75, cell + 3.5, cell + 3.5]).border(1.5, t.c(Role::SelectionHalo)))
        .child(local([centre - 0.75, centre - 0.75, cell + 1.5, cell + 1.5]).border(1.5, t.c(Role::SelectionStroke)));

    let lh = f64::from(type_::READOUT.line_height);
    let coords = readout_point(x as i64, y as i64);
    let cw = text_width(&coords).ceil();
    card = card.child(
        local([(side - cw) / 2.0, side + f64::from(space::S4), cw, lh])
            .key("capture.loupe.point")
            .child(text(coords).font(type_::READOUT).color(t.c(Role::TextPrimary))),
    );
    let hw = text_width(&hex).ceil();
    let row_w = 14.0 + f64::from(space::S6) + hw;
    let (rx, ry) = ((side - row_w) / 2.0, side + info - 7.0 - lh);
    let centre_colour = cells[(LOUPE_RADIUS * (n as i64) + LOUPE_RADIUS) as usize];
    card = card
        .child(
            local([rx, ry + (lh - 14.0) / 2.0, 14.0, 14.0])
                .radius(radius::XS)
                .fill(color(centre_colour))
                .border(1.0, t.c(Role::BorderStrong)),
        )
        .child(
            local([rx + 14.0 + f64::from(space::S6), ry, hw, lh])
                .key("capture.loupe.hex")
                .child(text(hex).font(type_::READOUT).color(t.c(Role::TextPrimary))),
        );
    out.push(card);
    out.push(at(inset(total, 0.5)).radius(radius::LG).continuous_corners().border(1.0, t.c(Role::Border)));
}

/// A pane over the first F1 golden display (600 × 400 points at 1x), its session armed with the
/// pointer at (200, 150) from the display's top-left. Previews and tests start here.
pub fn preview_pane() -> Pane {
    let displays = cornermark_capture::synthetic::golden_displays();
    let first = displays[0].clone();
    let session: SharedSession = Arc::new(Mutex::new(Some(Session::area(displays, Point::new(200.0, 250.0)))));
    let mut pane = Pane::new(first.geometry.clone(), session, None);
    pane.set_backdrop(&first.image);
    pane
}

/// Two windows over the golden displays, front to back (the selection fixtures' Terminal and Notes).
pub fn preview_windows() -> Vec<WindowSnapshot> {
    vec![
        WindowSnapshot { id: 12, title: "Terminal".into(), app_name: "Terminal".into(), frame: Rect::new(200.0, 120.0, 300.0, 200.0) },
        WindowSnapshot { id: 11, title: "Notes".into(), app_name: "Notes".into(), frame: Rect::new(40.0, 60.0, 260.0, 200.0) },
    ]
}

/// Turns the pane's session into a window capture over [`preview_windows`], pointer at `at`.
fn window_scene(p: &mut Pane, at: Point) {
    let displays = cornermark_capture::synthetic::golden_displays();
    *p.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(Session::window(displays, preview_windows(), at));
}

/// The overlay's states for snapshots: `--scene capture-armed | capture-dragging | capture-across |
/// capture-window | capture-window-behind | capture-all-in-one`.
/// A named state of the overlay, for `--scene`.
pub type Scene = (&'static str, fn(&mut Pane));

pub const SCENES: &[Scene] = &[
    ("capture-armed", |_| {}),
    ("capture-dragging", |p| {
        let m = Modifiers::NONE;
        p.send(Input::Down(Point::new(120.0, 330.0), m));
        p.send(Input::Drag(Point::new(420.0, 120.0), m));
    }),
    ("capture-across", |p| {
        // Runs onto the display to the right: the dim and border end at this display's edge.
        let m = Modifiers::NONE;
        p.send(Input::Down(Point::new(450.0, 280.0), m));
        p.send(Input::Drag(Point::new(780.0, 60.0), m));
    }),
    // The pointer on the front window: it is highlighted and named.
    ("capture-window", |p| window_scene(p, Point::new(350.0, 250.0))),
    // The pointer where only the window behind shows: the highlight moves to it, over the front one.
    ("capture-window-behind", |p| {
        window_scene(p, Point::new(350.0, 250.0));
        p.send(Input::Move(Point::new(100.0, 100.0)));
    }),
    ("capture-all-in-one", |p| {
        // The all-in-one overlay with an area selected: the toolbar floats under it.
        let displays = cornermark_capture::synthetic::golden_displays();
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        let config = cornermark_core::selection::MachineConfig::new(cornermark_core::selection::Flow::Adjustable, geometry);
        *p.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(Session::new(displays, config, Point::new(200.0, 250.0)));
        let m = Modifiers::NONE;
        p.send(Input::Down(Point::new(150.0, 330.0), m));
        p.send(Input::Drag(Point::new(450.0, 170.0), m));
        p.send(Input::Up(Point::new(450.0, 170.0), m));
    }),
    ("capture-recording", |p| {
        // The recording overlay with an area selected: its panel sits in the middle of the area.
        let displays = cornermark_capture::synthetic::golden_displays();
        let geometry = displays.iter().map(|d| d.geometry.clone()).collect();
        let mut config = cornermark_core::selection::MachineConfig::new(cornermark_core::selection::Flow::Adjustable, geometry);
        config.intent = Intent::Record;
        *p.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(Session::new(displays, config, Point::new(200.0, 250.0)));
        let m = Modifiers::NONE;
        p.send(Input::Down(Point::new(40.0, 380.0), m));
        p.send(Input::Drag(Point::new(560.0, 40.0), m));
        p.send(Input::Up(Point::new(560.0, 40.0), m));
    }),
];

/// The overlay alone, headless (`cornermark --capture-overlay --snap x.png --scene capture-dragging
/// --size 600x400`).
pub fn preview_app() -> rune::App<Pane> {
    cornermark_design::register_fonts();
    let spec = rune::AppSpec {
        families: cornermark_design::FAMILIES,
        scenes: SCENES,
        on_key: Some(on_key),
        ..rune::AppSpec::new("Capture overlay", (600.0, 400.0), preview_pane, view)
    };
    rune::App::new(spec)
}
