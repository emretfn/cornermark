//! Zooms in the editor (Swift `ZoomLaneView`, `ZoomPanel` and `VideoEditorWindowController`'s
//! zoom edits): the zoom lane above the clips, where a click adds a zoom of the default length and
//! a drag one over the dragged stretch, a zoom's body moves it and its edges resize it; the picked
//! zoom's settings (level, mode, apply to all, remove) take the settings column over; ⌘B, Delete
//! and Esc reach the picked zoom before the clips. Every edit is a [`ZoomLane`] edit from core.

use cornermark_core::document::Uuid;
use cornermark_core::frame_state::frame_state;
use cornermark_core::project::{Zoom, ZoomMode, ZoomPoint, pointer_position};
use cornermark_core::zoom::{ZoomEdge, ZoomLane};
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, Role, Select, SelectItem, Slider, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{Cx, El, Key, KeyEvent, PointerPress, PopupItem, PopupMenu, Tx, col, el, row, text};

use super::timeline::{Layout, Scrub};
use super::window::{VideoEditorWindow, timecode_text};

/// Points of a zoom's edge that resize it instead of moving it.
const EDGE_GRAB: f64 = 6.0;
/// A press that moves less than this is a click.
const DRAG_SLOP: f64 = 3.0;

/// What a press on the zoom lane is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    Adding {
        from: f64,
        to: f64,
    },
    Moving {
        id: Uuid,
        grab: f64,
        down: f64,
        moved: bool,
    },
    /// `offset` is the edge's time less the pressed time, so the edge stays under the pointer.
    Resizing {
        id: Uuid,
        edge: ZoomEdge,
        offset: f64,
    },
}

/// The picked zoom and a press under way on the lane.
#[derive(Default)]
pub struct ZoomState {
    pub selected: Option<Uuid>,
    gesture: Option<Gesture>,
    /// The last press on the timeline was in the zoom lane, so the arrows are the lane's (Swift:
    /// the lane is the first responder once clicked).
    pub lane_keys: bool,
    /// Where the pointer rests over the zoom lane (timeline x), with no press under way.
    pub hover: Option<f64>,
    /// Animation Settings shows in place of the picked zoom's settings.
    pub animation_open: bool,
}

pub fn mode_title(mode: ZoomMode) -> String {
    match mode {
        ZoomMode::FollowCursor => tr("Follow Cursor"),
        ZoomMode::Manual => tr("Manual"),
    }
}

fn mode_note(mode: ZoomMode) -> String {
    match mode {
        ZoomMode::FollowCursor => tr("Holds still, then drifts after the cursor."),
        ZoomMode::Manual => tr("Holds the spot framed below."),
    }
}

fn mode_detail(mode: ZoomMode) -> String {
    match mode {
        ZoomMode::FollowCursor => tr("The camera holds while the cursor stays near the middle of the view, then drifts to follow it."),
        ZoomMode::Manual => tr("The camera holds the spot framed below. Drag the frame or use the arrow keys to move it."),
    }
}

fn level(scale: f64) -> String {
    crate::pins::model::percent((scale * 100.0).round() as u32)
}

const MODES: [ZoomMode; 2] = [ZoomMode::FollowCursor, ZoomMode::Manual];

/// The zoom menu's item ids.
mod menu_item {
    pub const LEVEL: &str = "zoom.level.";
    pub const MODE: &str = "zoom.mode.";
    pub const APPLY_ALL: &str = "zoom.applyAll";
    pub const SPLIT: &str = "zoom.split";
    pub const DUPLICATE: &str = "zoom.duplicate";
    pub const REMOVE: &str = "zoom.remove";
    pub const REMOVE_ALL: &str = "zoom.removeAll";
    pub const ANIMATION: &str = "zoom.animation";
}

/// Animation Settings' catch-up range, in seconds to settle (Swift `settleRange`).
const SETTLE_RANGE: (f64, f64) = (0.3, 1.5);

impl VideoEditorWindow {
    /// The project's zooms as the lane edits them: ordered, apart, inside the finished video.
    pub fn zoom_lane(&self) -> ZoomLane {
        ZoomLane::new(self.project.edits.zooms.clone(), self.transport.duration())
    }

    /// The picked zoom, while it is still there (an undo can take it away).
    pub fn picked_zoom(&self) -> Option<&Zoom> {
        let id = self.zooms.selected?;
        self.project.edits.zooms.iter().find(|z| z.id == id)
    }

    fn commit_zooms(&mut self, lane: ZoomLane, key: Option<String>) {
        let mut edits = self.project.edits.clone();
        edits.zooms = lane.into_zooms();
        self.commit(edits, key, None, None);
    }

    /// Adds a zoom over `from…to`, or of the default length at `from`, aimed where the pointer was
    /// halfway through it, and picks it (Swift `addZoom`).
    pub fn add_zoom(&mut self, from: f64, to: Option<f64>) -> Option<Uuid> {
        let (lane, zoom) = self.zoom_lane().adding(from, to, ZoomPoint::MIDDLE)?;
        let center = self.pointer_center((zoom.start + zoom.end) / 2.0);
        let lane = lane.updating(zoom.id, |z| z.center = center);
        self.timeline.selection = None;
        self.commit_zooms(lane, None);
        self.zooms.selected = Some(zoom.id);
        Some(zoom.id)
    }

    /// Where the recording's pointer was at `t` of the finished video, as fractions of the area.
    fn pointer_center(&self, t: f64) -> ZoomPoint {
        let source = &self.project.source;
        if source.point_width <= 0.0 || source.point_height <= 0.0 {
            return ZoomPoint::MIDDLE;
        }
        match pointer_position(&self.project.events.pointer, frame_state(&self.project, t).source_time) {
            Some((x, y)) => ZoomPoint { x: (x / source.point_width).clamp(0.0, 1.0), y: (y / source.point_height).clamp(0.0, 1.0) },
            None => ZoomPoint::MIDDLE,
        }
    }

    /// `None` lets go of the picked zoom. Picking one lets the picked clip go.
    pub fn select_zoom(&mut self, id: Option<Uuid>) {
        self.zooms.selected = id.filter(|id| self.project.edits.zooms.iter().any(|z| z.id == *id));
        if self.zooms.selected.is_some() {
            self.timeline.selection = None;
        } else {
            // Animation Settings needs a picked zoom (Swift `openZoomAnimation`).
            self.zooms.animation_open = false;
        }
    }

    pub fn set_zoom_scale(&mut self, id: Uuid, scale: f64, dragging: bool) {
        let s = scale.clamp(Zoom::SCALE_RANGE.0, Zoom::SCALE_RANGE.1);
        let key = dragging.then(|| format!("zoom.scale-{id}"));
        let lane = self.zoom_lane().updating(id, |z| z.scale = s);
        self.commit_zooms(lane, key);
    }

    pub fn set_zoom_mode(&mut self, id: Uuid, mode: ZoomMode) {
        let lane = self.zoom_lane().updating(id, |z| z.mode = mode);
        self.commit_zooms(lane, None);
    }

    pub fn apply_zoom_level_to_all(&mut self, id: Uuid) {
        let lane = self.zoom_lane();
        let Some(scale) = lane.zoom(id).map(|z| z.scale) else { return };
        self.commit_zooms(lane.setting_scale(scale), None);
    }

    /// Cuts the zoom at the playhead in two and picks the second part.
    pub fn split_zoom(&mut self, id: Uuid) -> bool {
        let Some((lane, second)) = self.zoom_lane().splitting(id, self.playhead()) else { return false };
        self.commit_zooms(lane, None);
        self.zooms.selected = Some(second.id);
        true
    }

    pub fn duplicate_zoom(&mut self, id: Uuid) -> bool {
        let Some((lane, copy)) = self.zoom_lane().duplicating(id) else { return false };
        self.commit_zooms(lane, None);
        self.zooms.selected = Some(copy.id);
        true
    }

    pub fn remove_zoom(&mut self, id: Uuid) {
        let lane = self.zoom_lane().removing(id);
        self.commit_zooms(lane, None);
        if self.zooms.selected == Some(id) {
            self.zooms.selected = None;
        }
    }

    pub fn remove_all_zooms(&mut self) {
        self.commit_zooms(ZoomLane::new(Vec::new(), self.transport.duration()), None);
        self.zooms.selected = None;
    }

    /// An arrow on the focused zoom lane (Swift `zoomKey`): Left and Right pick the previous or
    /// next zoom; Option (Alt) moves the picked one 0.1 s, a second with Shift; Option-Command
    /// (Ctrl+Alt on Windows) moves its end. False for any other key.
    pub fn zoom_lane_key(&mut self, e: &KeyEvent) -> bool {
        let m = e.mods;
        let forward = match e.key {
            Key::Left => false,
            Key::Right => true,
            _ => return false,
        };
        if m.ctrl && !cornermark_platform::COMMAND_IS_CONTROL {
            return false;
        }
        let lane = self.zoom_lane();
        let zooms = lane.zooms();
        if zooms.is_empty() {
            return true;
        }
        let picked = self.zooms.selected.and_then(|id| zooms.iter().position(|z| z.id == id));
        let step = if m.shift { 1.0 } else { 0.1 } * if forward { 1.0 } else { -1.0 };
        match (m.alt, m.cmd) {
            (false, false) => {
                let playhead = self.playhead();
                let last = zooms.len() - 1;
                let next = match picked {
                    Some(i) => (i as i64 + if forward { 1 } else { -1 }).clamp(0, last as i64) as usize,
                    None if forward => zooms.iter().position(|z| z.end > playhead).unwrap_or(last),
                    None => zooms.iter().rposition(|z| z.start < playhead).unwrap_or(0),
                };
                self.select_zoom(Some(zooms[next].id));
            }
            (true, false) => {
                let Some(zoom) = picked.map(|i| zooms[i].clone()) else { return true };
                self.commit_zooms(lane.moving(zoom.id, zoom.start + step), Some(format!("zoom.key.move-{}", zoom.id)));
            }
            (true, true) => {
                let Some(zoom) = picked.map(|i| zooms[i].clone()) else { return true };
                self.commit_zooms(lane.resizing(zoom.id, ZoomEdge::End, zoom.end + step), Some(format!("zoom.key.end-{}", zoom.id)));
            }
            (false, true) => return false,
        }
        true
    }

    /// Zoom `id`'s right-click menu (Swift `zoomMenu`).
    pub fn zoom_menu(&self, id: Uuid) -> Option<PopupMenu> {
        let lane = self.zoom_lane();
        let zoom = lane.zoom(id)?.clone();
        let mut levels = PopupMenu::new();
        for (i, l) in Zoom::LEVELS.iter().enumerate() {
            levels = levels.item(PopupItem::new(format!("{}{i}", menu_item::LEVEL), level(*l)).checked((l - zoom.scale).abs() < 0.005));
        }
        let mut modes = PopupMenu::new();
        for (i, m) in MODES.iter().enumerate() {
            modes = modes.item(PopupItem::new(format!("{}{i}", menu_item::MODE), mode_title(*m)).checked(*m == zoom.mode));
        }
        Some(
            PopupMenu::new()
                .submenu(tr("Level"), levels)
                .item(PopupItem::new(menu_item::APPLY_ALL, tr("Apply Level to All")).enabled(lane.zooms().len() > 1))
                .submenu(tr("Mode"), modes)
                .separator()
                .item(PopupItem::new(menu_item::ANIMATION, tr("Animation Settings…")))
                .separator()
                .item(PopupItem::new(menu_item::SPLIT, tr("Split at Playhead")).enabled(lane.splitting(id, self.playhead()).is_some()))
                .item(PopupItem::new(menu_item::DUPLICATE, tr("Duplicate")).enabled(lane.duplicating(id).is_some()))
                .separator()
                .item(PopupItem::new(menu_item::REMOVE, tr("Remove Zoom")))
                .item(PopupItem::new(menu_item::REMOVE_ALL, tr("Remove All Zooms"))),
        )
    }

    /// Runs the item `picked` of zoom `id`'s menu.
    pub fn zoom_menu_pick(&mut self, id: Uuid, picked: &str) {
        let index = |prefix: &str| picked.strip_prefix(prefix).and_then(|i| i.parse::<usize>().ok());
        if let Some(&l) = index(menu_item::LEVEL).and_then(|i| Zoom::LEVELS.get(i)) {
            self.set_zoom_scale(id, l, false);
        } else if let Some(&m) = index(menu_item::MODE).and_then(|i| MODES.get(i)) {
            self.set_zoom_mode(id, m);
        } else {
            match picked {
                menu_item::APPLY_ALL => self.apply_zoom_level_to_all(id),
                menu_item::SPLIT => {
                    self.split_zoom(id);
                }
                menu_item::DUPLICATE => {
                    self.duplicate_zoom(id);
                }
                menu_item::REMOVE => self.remove_zoom(id),
                menu_item::REMOVE_ALL => self.remove_all_zooms(),
                menu_item::ANIMATION => {
                    self.select_zoom(Some(id));
                    self.zooms.animation_open = true;
                }
                _ => {}
            }
        }
    }

    /// ⌘B: the picked zoom at the playhead, else `None` and the clip under it is the caller's.
    pub fn split_picked_zoom(&mut self) -> Option<bool> {
        let id = self.picked_zoom()?.id;
        Some(self.split_zoom(id))
    }

    /// Delete: removes the picked zoom; false when none is picked.
    pub fn delete_picked_zoom(&mut self) -> bool {
        let Some(id) = self.picked_zoom().map(|z| z.id) else { return false };
        self.remove_zoom(id);
        true
    }

    /// Every zoom's animation (Swift `setZoomAnimation`); `key` folds a slider drag into one step.
    pub fn set_zoom_animation(&mut self, animation: cornermark_core::project::ZoomAnimation, key: Option<String>) {
        let mut edits = self.project.edits.clone();
        edits.zoom_animation = animation;
        self.commit(edits, key, None, None);
    }

    /// Esc: closes Animation Settings, else lets the picked zoom go; false when neither is open.
    pub fn escape_zoom(&mut self) -> bool {
        if std::mem::take(&mut self.zooms.animation_open) {
            return true;
        }
        if self.zooms.selected.take().is_some() {
            return true;
        }
        false
    }

    /// A press, drag or release on the zoom lane at timeline point `x` (Swift `ZoomLaneView`'s
    /// mouse handling). True when the zoom lane takes it: a press inside the lane, and every move
    /// and release of a press that began there.
    pub fn zoom_pointer(&mut self, layout: &Layout, x: f64, y: f64, phase: Scrub) -> bool {
        let scale = layout.scale();
        match phase {
            Scrub::Began => {
                let lane = layout.zoom_lane_rect();
                if !(x >= lane[0] && x <= lane[0] + lane[2] && y >= lane[1] && y <= lane[1] + lane[3]) {
                    self.zooms.gesture = None;
                    self.zooms.lane_keys = false;
                    return false;
                }
                self.zooms.lane_keys = true;
                let gesture = match self.hit(&scale, x) {
                    None => Gesture::Adding { from: x, to: x },
                    Some((zoom, None)) => {
                        self.select_zoom(Some(zoom.id));
                        Gesture::Moving { id: zoom.id, grab: scale.time(x) - zoom.start, down: x, moved: false }
                    }
                    Some((zoom, Some(edge))) => {
                        self.select_zoom(Some(zoom.id));
                        let at = if edge == ZoomEdge::Start { zoom.start } else { zoom.end };
                        Gesture::Resizing { id: zoom.id, edge, offset: at - scale.time(x) }
                    }
                };
                self.zooms.gesture = Some(gesture);
                true
            }
            Scrub::Moved | Scrub::Ended => {
                let Some(gesture) = self.zooms.gesture else { return false };
                let lane = layout.zoom_lane_rect();
                let x = x.clamp(lane[0], lane[0] + lane[2]);
                match gesture {
                    Gesture::Adding { from, .. } if phase == Scrub::Ended => {
                        let (a, b) = (scale.time(from), scale.time(x));
                        self.add_zoom(a, ((x - from).abs() >= DRAG_SLOP).then_some(b));
                    }
                    Gesture::Adding { from, .. } => self.zooms.gesture = Some(Gesture::Adding { from, to: x }),
                    Gesture::Moving { id, grab, down, moved } => {
                        if moved || (x - down).abs() >= DRAG_SLOP {
                            self.zooms.gesture = Some(Gesture::Moving { id, grab, down, moved: true });
                            let lane = self.zoom_lane().moving(id, scale.time(x) - grab);
                            self.commit_zooms(lane, Some("zoom.drag".into()));
                        }
                    }
                    Gesture::Resizing { id, edge, offset } => {
                        let lane = self.zoom_lane().resizing(id, edge, scale.time(x) + offset);
                        self.commit_zooms(lane, Some("zoom.drag".into()));
                    }
                }
                if phase == Scrub::Ended {
                    self.zooms.gesture = None;
                    self.end_coalescing();
                }
                true
            }
        }
    }

    /// The pointer moved to timeline point (`x`, `y`) with no press (Swift `hover`): over the lane
    /// it is remembered for the ghost. True when the pointer is on a zoom's edge, for the resize
    /// pointer.
    pub fn zoom_hover(&mut self, layout: &Layout, x: f64, y: f64) -> bool {
        let lane = layout.zoom_lane_rect();
        let inside = x >= lane[0] && x <= lane[0] + lane[2] && y >= lane[1] && y <= lane[1] + lane[3];
        self.zooms.hover = inside.then_some(x);
        inside && matches!(self.hit(&layout.scale(), x), Some((_, Some(_))))
    }

    /// The zoom a click at the hovered point would add, as timeline x from and to (Swift
    /// `clickGhost`); `None` over a zoom, during a press, or where none fits.
    pub fn zoom_ghost(&self, scale: &cornermark_video::transport::TimelineScale) -> Option<(f64, f64)> {
        let x = self.zooms.hover?;
        if self.zooms.gesture.is_some() || self.hit(scale, x).is_some() {
            return None;
        }
        let (_, zoom) = self.zoom_lane().adding(scale.time(x), None, ZoomPoint::MIDDLE)?;
        Some(block_span(scale, &zoom))
    }

    /// The zoom under timeline point `x`, and the edge when the press is on one.
    fn hit(&self, scale: &cornermark_video::transport::TimelineScale, x: f64) -> Option<(Zoom, Option<ZoomEdge>)> {
        for zoom in &self.project.edits.zooms {
            let (x0, x1) = block_span(scale, zoom);
            if x < x0 - 2.0 || x > x1 + 2.0 {
                continue;
            }
            let grab = EDGE_GRAB.min((x1 - x0) / 3.0);
            let edge = if x <= x0 + grab {
                Some(ZoomEdge::Start)
            } else if x >= x1 - grab {
                Some(ZoomEdge::End)
            } else {
                None
            };
            return Some((zoom.clone(), edge));
        }
        None
    }
}

fn block_span(scale: &cornermark_video::transport::TimelineScale, zoom: &Zoom) -> (f64, f64) {
    let (x0, x1) = (scale.x(zoom.start).round(), scale.x(zoom.end).round());
    (x0, x1.max(x0 + 2.0))
}

/// The lane's contents, in timeline points: one block per zoom, the stretch a drag is adding, and
/// a hint while it is empty.
pub fn lane(s: &VideoEditorWindow, layout: &Layout, t: Theme) -> El {
    let r = layout.zoom_lane_rect();
    let scale = layout.scale();
    let (lx, ly, lw, lh) = (r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32);
    let mut out = el()
        .key(super::timeline::ZOOM_LANE_KEY)
        .absolute(lx, ly)
        .size(lw, lh)
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgSunken))
        .role("group")
        .label(tr("Zooms"))
        .help(tr("Click or drag to add a zoom"));
    // A right click on a zoom picks it and opens its menu (Swift `menu(for:)`).
    let lane_x = r[0];
    out = out.on_secondary_press(move |s: &mut VideoEditorWindow, at: PointerPress, tx: &mut Tx| {
        let clips = s.clips();
        let scale = Layout { timeline: &clips, width: f64::from(s.timeline.width), trim: None }.scale();
        let Some((zoom, _)) = s.hit(&scale, lane_x + f64::from(at.x)) else { return };
        let id = zoom.id;
        s.select_zoom(Some(id));
        let Some(menu) = s.zoom_menu(id) else { return };
        tx.popup_menu(menu, at, move |s: &mut VideoEditorWindow, picked, _| {
            if let Some(picked) = picked {
                s.zoom_menu_pick(id, picked);
            }
        });
    });
    let zooms = &s.project.edits.zooms;
    let ghost = s.zoom_ghost(&scale);
    if zooms.is_empty() && s.transport.duration() > 0.0 && !matches!(s.zooms.gesture, Some(Gesture::Adding { .. })) && ghost.is_none() {
        out = out.child(
            row()
                .absolute(0.0, 0.0)
                .size(lw, lh)
                .center()
                .gap(space::S4)
                .child(glyph::glyph("plus", size::ICON_SMALL, t.c(Role::TextSecondary)))
                .child(text(tr("Click or drag to add a zoom")).font(type_::CAPTION).color(t.c(Role::TextSecondary)))
                .a11y_hidden(),
        );
    }
    for (i, zoom) in zooms.iter().enumerate() {
        let (x0, x1) = block_span(&scale, zoom);
        out = out.child(block(s, zoom, i, (x0 - r[0]) as f32, (x1 - x0) as f32, lh, t));
    }
    // The zoom a click would add, with the hint beside it where it fits (Swift `drawGhost`).
    if let Some((x0, x1)) = ghost {
        let (gx, gw) = ((x0 - r[0]) as f32, (x1 - x0) as f32);
        out = out.child(
            el().key("video.zoom.ghost")
                .absolute(gx, 2.0)
                .size(gw.max(2.0), lh - 4.0)
                .radius(radius::XS)
                .fill(t.c(Role::BgControlHover))
                .border(1.0, t.c(Role::BorderStrong))
                .child(row().w(gw.min(24.0)).h_full().center().child(glyph::glyph("plus", size::ICON_SMALL, t.c(Role::TextSecondary))))
                .a11y_hidden(),
        );
        let hint = tr("Click or drag to add a zoom");
        let hint_width = hint.chars().count() as f32 * type_::CAPTION.size * 0.55;
        let hint_x = if gx + gw + space::S8 + hint_width <= lw {
            Some(gx + gw + space::S8)
        } else if gx - space::S8 - hint_width >= 0.0 {
            Some(gx - space::S8 - hint_width)
        } else {
            None
        };
        if let Some(hx) = hint_x {
            out = out.child(
                row()
                    .absolute(hx, 0.0)
                    .h(lh)
                    .items_center()
                    .child(text(hint).font(type_::CAPTION).color(t.c(Role::TextSecondary)))
                    .a11y_hidden(),
            );
        }
    }
    if let Some(Gesture::Adding { from, to }) = s.zooms.gesture
        && (to - from).abs() >= DRAG_SLOP
    {
        let x = (from.min(to) - r[0]) as f32;
        out = out.child(
            el().absolute(x, 2.0)
                .size(((to - from).abs() as f32).max(2.0), lh - 4.0)
                .radius(radius::XS)
                .fill(t.c(Role::BgControlHover))
                .border(1.0, t.c(Role::BorderStrong))
                .a11y_hidden(),
        );
    }
    out
}

fn block(s: &VideoEditorWindow, zoom: &Zoom, i: usize, x: f32, w: f32, h: f32, t: Theme) -> El {
    let picked = s.zooms.selected == Some(zoom.id);
    let (ink, quiet) = if picked { (Role::AccentText, Role::AccentText) } else { (Role::TextPrimary, Role::TextSecondary) };
    let mut b = el()
        .key(format!("video.zoom.{i}"))
        .absolute(x, 2.0)
        .size(w, h - 4.0)
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(if picked { Role::AccentSubtle } else { Role::BgControlActive }))
        .border(1.0, t.c(if picked { Role::AccentBorder } else { Role::BorderStrong }))
        .clip_rounded(radius::SM)
        .role("button")
        .label(tr_args(
            "Zoom {level}, {start} to {end}",
            &[("level", level(zoom.scale).into()), ("start", timecode_text(zoom.start).into()), ("end", timecode_text(zoom.end).into())],
        ))
        // Presses reach the timeline's drag, which picks, moves and resizes (`zoom_pointer`).
        .checked(picked);
    // Level and mode sit between the handles; what does not fit is left out, the level last.
    let room = w - 2.0 * (EDGE_GRAB as f32 + space::S6);
    let label = level(zoom.scale);
    let label_width = label.chars().count() as f32 * type_::READOUT.size * 0.6;
    if room >= size::ICON_SMALL + space::S4 + label_width {
        let mut line = row()
            .absolute(EDGE_GRAB as f32 + space::S6, 0.0)
            .h(h - 4.0)
            .items_center()
            .gap(space::S4)
            .child(glyph::glyph("plus.magnifyingglass", size::ICON_SMALL, t.c(ink)))
            .child(text(label).font(type_::READOUT).color(t.c(ink)));
        if room >= size::ICON_SMALL + space::S4 + label_width + space::S6 + 80.0 {
            line = line.child(el().w(space::S2)).child(text(mode_title(zoom.mode)).font(type_::CAPTION).color(t.c(quiet)).truncate());
        }
        b = b.child(line.a11y_hidden());
    } else if w - 2.0 * EDGE_GRAB as f32 >= label_width {
        b = b.child(
            row().absolute(0.0, 0.0).size(w, h - 4.0).center().child(text(label).font(type_::READOUT).color(t.c(ink))).a11y_hidden(),
        );
    }
    // Handles at both ends, so the edges read as grabbable.
    if f64::from(w) > 3.0 * EDGE_GRAB {
        let grip = space::S16.min(h - 4.0 - 2.0 * space::S6);
        for gx in [2.0, w - 5.0] {
            b = b.child(el().absolute(gx, (h - 4.0 - grip) / 2.0).size(3.0, grip).radius(1.5).fill(t.c(quiet)).a11y_hidden());
        }
    }
    b
}

/// Animation Settings (Swift `ZoomAnimationPanel`), in place of the picked zoom's settings: the
/// length of a move into or out of a zoom, and how a Follow Cursor zoom keeps up with the pointer.
fn animation_panel(s: &VideoEditorWindow, t: Theme, inner: f32, label_width: f32, readout_width: f32) -> El {
    use cornermark_core::project::ZoomAnimation;
    let a = s.project.edits.zoom_animation;
    let seconds = |v: f64| tr_args("{value} s", &[("value", v.into())]);
    let slider_width = inner - label_width - space::S8 - readout_width;
    let label = |name: String| text(name).font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(label_width).truncate();
    let note = |words: String, key: &'static str| text(words).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().w(inner).key(key);
    let heading = |words: String| text(words).font(type_::CAPTION_STRONG).color(t.c(Role::TextPrimary));
    let end = |s: &mut VideoEditorWindow, _: &mut Tx| s.end_coalescing();
    let line = |name: String, slider: El, shown: String, help: String| {
        row().h(size::CONTROL).items_center().help(help).child(label(name)).child(
            row()
                .gap(space::S8)
                .items_center()
                .child(slider)
                .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(readout_width).a11y_hidden()),
        )
    };
    let duration = Slider::new(tr("Zoom move duration"), a.duration, ZoomAnimation::DURATION_RANGE.0, ZoomAnimation::DURATION_RANGE.1)
        .value_text(seconds(a.duration))
        .width(slider_width)
        .build_ending(
            t,
            |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
                let mut next = s.project.edits.zoom_animation;
                // Hundredths of a second, the precision the readout shows.
                next.duration = (v * 100.0).round() / 100.0;
                s.set_zoom_animation(next, Some("zoomAnimation.duration".into()));
                tx.instant();
            },
            end,
        )
        .key("video.zoomAnimation.duration");
    let hold = Slider::new(tr("Hold area"), a.dead_zone, ZoomAnimation::DEAD_ZONE_RANGE.0, ZoomAnimation::DEAD_ZONE_RANGE.1)
        .value_text(level(a.dead_zone))
        .width(slider_width)
        .build_ending(
            t,
            |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
                let mut next = s.project.edits.zoom_animation;
                next.dead_zone = (v * 20.0).round() / 20.0;
                s.set_zoom_animation(next, Some("zoomAnimation.deadZone".into()));
                tx.instant();
            },
            end,
        )
        .key("video.zoomAnimation.holdArea");
    let settling = a.settle_time().clamp(SETTLE_RANGE.0, SETTLE_RANGE.1);
    let catch_up = Slider::new(tr("Catch-up time"), settling, SETTLE_RANGE.0, SETTLE_RANGE.1)
        .value_text(seconds(settling))
        .width(slider_width)
        .build_ending(
            t,
            |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
                let mut next = s.project.edits.zoom_animation;
                let seconds = (v * 100.0).round() / 100.0;
                // The default's rate settles in 0.678 s, which the readout rounds to 0.68; landing
                // there gives the default back exactly.
                let default = ZoomAnimation::default();
                next.drift_rate = if (seconds - default.settle_time()).abs() < 0.005 {
                    default.drift_rate
                } else {
                    ZoomAnimation::drift_rate_settling(seconds)
                };
                s.set_zoom_animation(next, Some("zoomAnimation.catchUp".into()));
                tx.instant();
            },
            end,
        )
        .key("video.zoomAnimation.catchUp");
    let reset = Button::new(tr("Reset to Defaults"))
        .variant(ButtonVariant::Ghost)
        .size(ComponentSize::Small)
        .disabled(a == ZoomAnimation::default())
        .build(t)
        .key("video.zoomAnimation.reset")
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.set_zoom_animation(ZoomAnimation::default(), None);
            tx.instant();
        });
    let done = Button::new(tr("Done"))
        .variant(ButtonVariant::Secondary)
        .size(ComponentSize::Small)
        .build(t)
        .key("video.zoomAnimation.done")
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.zooms.animation_open = false;
            tx.instant();
        });
    col()
        .key("video.zoomAnimation.panel")
        .w(inner)
        .gap(space::S8)
        .role("group")
        .label(tr("Animation Settings"))
        .child(text(tr("Animation Settings")).font(type_::HEADING).color(t.c(Role::TextPrimary)).key("video.zoomAnimation.title"))
        .child(text(tr("Applies to every zoom in this video.")).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().w(inner))
        .child(heading(tr("Zoom in and out")))
        .child(line(
            tr("Duration"),
            duration,
            seconds(a.duration),
            tr("Seconds for each move into or out of a zoom. Zooms closer than two moves hand over without returning to 100%."),
        ))
        .child(note(tr("How long the camera takes to zoom in or out."), "video.zoomAnimation.moveNote"))
        .child(cornermark_design::Separator::horizontal().build(t).w(inner))
        .child(heading(tr("Follow Cursor")))
        .child(line(
            tr("Hold area"),
            hold,
            level(a.dead_zone),
            tr("The share of the view the pointer moves in before a Follow Cursor zoom pans."),
        ))
        .child(line(
            tr("Catch-up"),
            catch_up,
            seconds(settling),
            tr("Seconds a Follow Cursor zoom takes to catch up after the pointer leaves the hold area."),
        ))
        .child(note(
            tr("The pointer moves freely inside the hold area. Once it leaves, the camera catches up in about this time."),
            "video.zoomAnimation.followNote",
        ))
        .child(row().w(inner).child(reset).child(el().grow(1.0)).child(done))
}

/// The picked zoom's settings, in place of the settings column's sections (Swift `ZoomPanel`).
pub fn panel(
    s: &VideoEditorWindow,
    cx: &Cx<VideoEditorWindow>,
    zoom: &Zoom,
    t: Theme,
    inner: f32,
    label_width: f32,
    readout_width: f32,
) -> El {
    if s.zooms.animation_open {
        return animation_panel(s, t, inner, label_width, readout_width);
    }
    let id = zoom.id;
    let shown = level(zoom.scale);
    let slider = Slider::new(tr("Zoom level"), zoom.scale, Zoom::SCALE_RANGE.0, Zoom::SCALE_RANGE.1)
        .value_text(shown.clone())
        .detents(&Zoom::LEVELS)
        .width(inner - label_width - space::S8 - readout_width)
        .build(t, move |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
            // Whole percents, and the presets snap the slider when it passes within a step of one.
            let mut v = (v * 100.0).round() / 100.0;
            if let Some(near) = Zoom::LEVELS.iter().find(|l| (*l - v).abs() < 0.03) {
                v = *near;
            }
            s.set_zoom_scale(id, v, true);
            tx.instant();
        })
        .key("video.zoom.level");
    // The mode is a menu (Swift's `Select`), its detail as the help.
    const MODE_MENU: &str = "video.zoom.mode";
    let items: Vec<SelectItem> = MODES.iter().map(|&m| SelectItem::new(mode_title(m))).collect();
    let state = s.menus.get(MODE_MENU).cloned().unwrap_or_default();
    let mode = Select::new(MODE_MENU, tr("Zoom mode"), items, MODES.iter().position(|&m| m == zoom.mode).unwrap_or(0))
        .width(inner - label_width)
        .state(&state)
        .place_in(cx)
        .in_layer(super::window::MENU_LAYER)
        .build(
            t,
            |s: &mut VideoEditorWindow| s.menus.entry(MODE_MENU.to_owned()).or_default(),
            move |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
                if let Some(&m) = MODES.get(i) {
                    s.set_zoom_mode(id, m);
                }
                tx.instant();
            },
        )
        .key(MODE_MENU)
        .help(mode_detail(zoom.mode));
    let label = |name: String| text(name).font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(label_width).truncate();
    let count = s.project.edits.zooms.len();
    let apply = Button::new(tr("Apply Level to All"))
        .variant(ButtonVariant::Secondary)
        .size(ComponentSize::Small)
        .disabled(count < 2)
        .build(t)
        .key("video.zoom.applyToAll")
        .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.apply_zoom_level_to_all(id);
            tx.instant();
        });
    let remove = Button::new(tr("Remove Zoom"))
        .variant(ButtonVariant::DangerGhost)
        .size(ComponentSize::Small)
        .build(t)
        .key("video.zoom.remove")
        .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.remove_zoom(id);
            tx.instant();
        });
    col()
        .key("video.zoom.panel")
        .w(inner)
        .gap(space::S8)
        .role("group")
        .label(tr("Zoom settings"))
        .child(
            row().h(size::CONTROL).items_center().child(label(tr("Level"))).child(
                row()
                    .gap(space::S8)
                    .items_center()
                    .child(slider)
                    .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(readout_width).a11y_hidden()),
            ),
        )
        .child(row().h(size::CONTROL).items_center().child(label(tr("Mode"))).child(mode))
        .child(
            text(mode_note(zoom.mode))
                .font(type_::CAPTION)
                .color(t.c(Role::TextSecondary))
                .wrap()
                .key("video.zoom.modeNote")
                .help(mode_detail(zoom.mode)),
        )
        .child(row().gap(space::S8).child(apply).child(remove))
        .child(
            Button::new(tr("Animation Settings…"))
                .variant(ButtonVariant::Ghost)
                .size(ComponentSize::Small)
                .build(t)
                .key("video.zoom.animation")
                .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
                    s.zooms.animation_open = true;
                    tx.instant();
                }),
        )
}
