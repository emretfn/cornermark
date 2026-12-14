//! The timeline (V2; Swift `TimelineView`, `PlayheadView` and the clip half of
//! `VideoEditorWindowController`): the ruler, the zoom lane and the clip lane under one
//! playhead. A press or a drag anywhere on it moves the playhead; on the clip lane it also picks
//! the clip, and a drag that starts on a clip's edge trims it. ⌘B splits the clip under the
//! playhead, Delete removes the picked clip (or the one under the playhead), and with the
//! timeline focused the arrows step a frame, Option trims the clip's start and Option-Command
//! its end.
//!
//! [`Layout`] is the geometry (pure, tested); [`view`] draws it; the `impl VideoEditorWindow`
//! below holds the clip edits. The zoom lane's zooms are [`super::zooms`]' (`ZOOM_LANE_KEY`).

use cornermark_core::clip_timeline::{ClipTimeline, Edge};
use cornermark_design::{Role, Theme, glyph, radius, size, text as type_};
use cornermark_l10n::{tr, tr_args};
use cornermark_video::transport::{TimelineScale, timecode_label};
use rune::{Cursor, Direction, Drag, El, Key, KeyEvent, Phase, Pixels, Shape, Tx, el, text};

use super::window::{VideoEditorWindow, timecode_text};

/// Swift `TimelineView.Metrics`.
pub mod metrics {
    pub const GUTTER: f64 = 36.0;
    pub const TRAILING: f64 = 16.0;
    pub const TOP: f64 = 8.0;
    pub const RULER: f64 = 24.0;
    pub const GAP: f64 = 6.0;
    pub const ZOOM_LANE: f64 = 40.0;
    pub const CLIP_LANE: f64 = 52.0;
    pub const BOTTOM: f64 = 12.0;
    pub const HEIGHT: f64 = TOP + RULER + GAP + ZOOM_LANE + GAP + CLIP_LANE + BOTTOM;
    pub const LABEL_SPACING: f64 = 72.0;
    /// How far from a clip's edge a press still takes the edge.
    pub const EDGE_REACH: f64 = 6.0;
    /// The space a cut leaves between two clips.
    pub const SEAM: f64 = 2.0;
}

/// The key of the zoom lane's element, which V3 fills with zooms.
pub const ZOOM_LANE_KEY: &str = "video.zoomLane";
const PLAYHEAD_WIDTH: f32 = 12.0;

/// A rectangle `[x, y, w, h]` in the timeline's points, y down.
pub type Rect = [f64; 4];

fn contains(r: Rect, x: f64, y: f64) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

/// A trim under way (Swift `TimelineView.Trim`): the clip and edge, the timeline before it, and
/// the zoom it started at, kept until the drag ends so the edge stays under the pointer while the
/// rest of the video makes room.
#[derive(Clone, Debug, PartialEq)]
pub struct Trim {
    pub index: usize,
    pub edge: Edge,
    pub before: ClipTimeline,
    pub points_per_second: f64,
    pub press_x: f64,
}

/// Where everything sits on a timeline `width` points wide.
pub struct Layout<'a> {
    pub timeline: &'a ClipTimeline,
    pub width: f64,
    pub trim: Option<&'a Trim>,
}

impl Layout<'_> {
    /// Where each second sits. While an edge is dragged the zoom stays as it was, and the side of
    /// the clip away from the edge stays put.
    pub fn scale(&self) -> TimelineScale {
        let duration = self.timeline.duration();
        let start = metrics::GUTTER;
        let Some(trim) = self.trim else { return TimelineScale::new(duration, start, self.width - metrics::TRAILING) };
        let shift = match trim.edge {
            Edge::End => 0.0,
            Edge::Start => (end_of(trim.index, &trim.before) - end_of(trim.index, self.timeline)) * trim.points_per_second,
        };
        TimelineScale::new(duration, start + shift, start + shift + duration * trim.points_per_second)
    }

    pub fn ruler_rect(&self) -> Rect {
        [0.0, metrics::TOP, self.width, metrics::RULER]
    }

    pub fn zoom_lane_rect(&self) -> Rect {
        self.lane(metrics::TOP + metrics::RULER + metrics::GAP, metrics::ZOOM_LANE)
    }

    pub fn clip_lane_rect(&self) -> Rect {
        let z = self.zoom_lane_rect();
        self.lane(z[1] + z[3] + metrics::GAP, metrics::CLIP_LANE)
    }

    fn lane(&self, y: f64, height: f64) -> Rect {
        [metrics::GUTTER, y, (self.width - metrics::GUTTER - metrics::TRAILING).max(0.0), height]
    }

    /// Each clip's box on the clip lane, a seam apart.
    pub fn clip_rects(&self) -> Vec<Rect> {
        let (s, lane) = (self.scale(), self.clip_lane_rect());
        let last = self.timeline.clips.len().saturating_sub(1);
        self.timeline
            .clips
            .iter()
            .zip(self.timeline.starts())
            .enumerate()
            .map(|(i, (clip, start))| {
                let x0 = s.x(start) + if i > 0 { metrics::SEAM / 2.0 } else { 0.0 };
                let x1 = s.x(start + clip.duration()) - if i < last { metrics::SEAM / 2.0 } else { 0.0 };
                [x0, lane[1], (x1 - x0).max(1.0), lane[3]]
            })
            .collect()
    }

    /// The x of every cut, on whole points.
    pub fn cut_marks(&self) -> Vec<f64> {
        let s = self.scale();
        self.timeline.cuts().into_iter().map(|t| s.x(t).round()).collect()
    }

    /// The clip edge a press at (`x`, `y`) takes, if any. Where two clips meet, the side of the
    /// seam the pointer is on decides.
    pub fn edge_at(&self, x: f64, y: f64) -> Option<(usize, Edge)> {
        let lane = self.clip_lane_rect();
        let reach = [lane[0] - metrics::EDGE_REACH, lane[1], lane[2] + 2.0 * metrics::EDGE_REACH, lane[3]];
        if !contains(reach, x, y) {
            return None;
        }
        let mut best: Option<(usize, Edge, f64)> = None;
        for (i, r) in self.clip_rects().iter().enumerate() {
            for (edge, ex) in [(Edge::Start, r[0]), (Edge::End, r[0] + r[2])] {
                let away = (x - ex).abs();
                if away > metrics::EDGE_REACH {
                    continue;
                }
                let wrong_side = (edge == Edge::Start && x < ex) || (edge == Edge::End && x > ex);
                let score = away + if wrong_side { metrics::EDGE_REACH } else { 0.0 };
                if best.is_none_or(|b| score < b.2) {
                    best = Some((i, edge, score));
                }
            }
        }
        best.map(|(i, e, _)| (i, e))
    }
}

fn end_of(index: usize, t: &ClipTimeline) -> f64 {
    let i = index.min(t.clips.len() - 1);
    t.starts()[i] + t.clips[i].duration()
}

/// What the timeline keeps besides the project: the picked clip, a trim under way, its width,
/// and the clip lane's pictures.
#[derive(Default)]
pub struct TimelineState {
    /// The clip the next Delete removes; `None` when none was picked.
    pub selection: Option<usize>,
    pub trim: Option<Trim>,
    /// The timeline's width in points, as laid out.
    pub width: f32,
    /// Pictures of the recording at even source times from start to end.
    pub thumbnails: Vec<Pixels>,
    /// The pointer is over a clip's edge, so the cursor offers to trim.
    pub over_edge: bool,
    /// Playing when a scrub began, so letting go plays on.
    resume_after_scrub: bool,
}

/// Which phase of a press a scrub or a trim is in (Swift `TimelineView.Scrub`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scrub {
    Began,
    Moved,
    Ended,
}

impl VideoEditorWindow {
    /// The clips as the finished video plays them.
    pub fn clips(&self) -> ClipTimeline {
        self.project.timeline()
    }

    fn timeline_scale(&self, clips: &ClipTimeline) -> TimelineScale {
        Layout { timeline: clips, width: f64::from(self.timeline.width), trim: self.timeline.trim.as_ref() }.scale()
    }

    /// Whether the clip under the playhead can be cut at it.
    pub fn can_split(&self) -> bool {
        self.clips().splitting(self.playhead()).is_some()
    }

    /// Whether a clip can go: a video keeps at least one.
    pub fn can_delete(&self) -> bool {
        self.clips().clips.len() > 1
    }

    /// Cuts the clip under the playhead in two at the playhead. Nothing happens within a frame of
    /// the clip's ends.
    pub fn split_at_playhead(&mut self) -> bool {
        let t = self.playhead();
        let Some(next) = self.clips().splitting(t) else { return false };
        self.commit_clips(&next, t);
        true
    }

    /// Removes the picked clip, or the one under the playhead. The video keeps at least one clip.
    pub fn delete_clip(&mut self) -> bool {
        let clips = self.clips();
        let index = self.target_clip(&clips);
        let Some(next) = clips.deleting(index) else { return false };
        self.commit_clips(&next, clips.starts()[index]);
        true
    }

    pub fn select_clip(&mut self, index: Option<usize>) {
        let count = self.clips().clips.len();
        self.timeline.selection = index.filter(|&i| i < count);
        // A picked clip lets the picked zoom go (Swift `selectClip`).
        if self.timeline.selection.is_some() {
            self.zooms.selected = None;
        }
    }

    fn target_clip(&self, clips: &ClipTimeline) -> usize {
        self.timeline.selection.filter(|&i| i < clips.clips.len()).unwrap_or_else(|| clips.clip_index(self.playhead()))
    }

    fn commit_clips(&mut self, next: &ClipTimeline, playhead: f64) {
        self.cancel_trim();
        let mut edits = self.project.edits.clone();
        edits.clips = next.clips.clone();
        self.commit(edits, None, None, Some(playhead));
    }

    /// Moves an edge of the picked clip, or of the clip under the playhead, by `seconds` from the
    /// keyboard. Presses in a row on one edge are one undo step.
    pub fn nudge(&mut self, edge: Edge, seconds: f64) {
        self.cancel_trim();
        let clips = self.clips();
        let index = self.target_clip(&clips);
        let clip = clips.clips[index];
        // Whole frames from the edge, so an edge off the grid, like the end of a recording, still
        // stops on the frame next to it.
        let at = if edge == Edge::Start { clip.start } else { clip.end } * clips.fps;
        let steps = seconds.abs() * clips.fps;
        let frame = if seconds < 0.0 { (at - 1e-6).ceil() - steps } else { (at + 1e-6).floor() + steps };
        let moved = clips.trimming(index, edge, frame / clips.fps);
        let start = moved.starts()[index];
        let mut edits = self.project.edits.clone();
        edits.clips = moved.clips.clone();
        let now = self.now();
        self.transport.pause(now);
        let key = format!("nudge-{index}-{}", if edge == Edge::Start { "start" } else { "end" });
        let playhead = if edge == Edge::Start { start } else { start + moved.clips[index].duration() - moved.frame() };
        self.commit(edits, Some(key), Some(index), Some(playhead));
    }

    /// Ends a drag on an edge without another edit.
    pub fn cancel_trim(&mut self) {
        self.timeline.trim = None;
    }

    /// The playhead rides on the dragged edge, so the preview shows the frame the clip now starts
    /// or ends on.
    fn trimmed(&mut self, trim: &Trim, moved: &ClipTimeline, phase: Scrub) {
        if phase == Scrub::Began {
            let now = self.now();
            self.transport.pause(now);
        }
        let (clip, start) = (moved.clips[trim.index], moved.starts()[trim.index]);
        let edge = if trim.edge == Edge::Start { start } else { start + clip.duration() - moved.frame() };
        let mut edits = self.project.edits.clone();
        edits.clips = moved.clips.clone();
        self.commit(edits, Some("trim".into()), Some(trim.index), Some(edge));
        if phase == Scrub::Ended {
            self.end_coalescing();
        }
    }

    /// The edge follows the pointer from where it was pressed, frame by frame of the source.
    fn move_trim(&mut self, x: f64, phase: Scrub) {
        let Some(trim) = self.timeline.trim.clone() else { return };
        let clip = trim.before.clips[trim.index];
        let was = if trim.edge == Edge::Start { clip.start } else { clip.end };
        let moved = trim.before.trimming(trim.index, trim.edge, was + (x - trim.press_x) / trim.points_per_second.max(1e-9));
        self.trimmed(&trim, &moved, phase);
    }

    /// Moves the playhead from a press on the timeline; playing stops while it is held.
    pub fn scrub(&mut self, t: f64, phase: Scrub) {
        let now = self.now();
        if phase == Scrub::Began {
            self.timeline.resume_after_scrub = self.transport.is_playing();
            self.transport.pause(now);
        }
        self.transport.seek(t, now);
        // Letting go at the end stays there instead of starting over from the beginning.
        if phase == Scrub::Ended && self.timeline.resume_after_scrub && t < self.transport.duration() {
            self.transport.play(now);
        }
        self.follow();
    }

    /// A press, drag or release on the timeline at (`x`, `y`) in its points (Swift
    /// `mouseDown`/`mouseDragged`/`mouseUp`).
    pub fn timeline_pointer(&mut self, x: f64, y: f64, phase: Scrub) {
        let clips = self.clips();
        let width = f64::from(self.timeline.width);
        match phase {
            Scrub::Began => {
                self.cancel_trim();
                let layout = Layout { timeline: &clips, width, trim: None };
                if self.zoom_pointer(&layout, x, y, phase) {
                    return;
                }
                if let Some((index, edge)) = layout.edge_at(x, y) {
                    self.timeline.trim = Some(Trim {
                        index,
                        edge,
                        before: clips.clone(),
                        points_per_second: layout.scale().points_per_second(),
                        press_x: x,
                    });
                    self.select_clip(Some(index));
                    self.move_trim(x, Scrub::Began);
                    return;
                }
                if contains(layout.clip_lane_rect(), x, y) {
                    let t = layout.scale().time(x);
                    let on_clip = layout.clip_rects().iter().any(|r| r[0] <= x && x <= r[0] + r[2]);
                    self.select_clip(on_clip.then(|| clips.clip_index(t)));
                }
                self.scrub(layout.scale().time(x), Scrub::Began);
            }
            _ if self.zoom_pointer(&Layout { timeline: &clips, width, trim: None }, x, y, phase) => {}
            _ if self.timeline.trim.is_some() => {
                self.move_trim(x, phase);
                if phase == Scrub::Ended {
                    self.cancel_trim();
                }
            }
            _ => {
                let t = self.timeline_scale(&clips).time(x);
                self.scrub(t, phase);
            }
        }
    }

    /// Keys with the timeline focused (Swift `TimelineView.keyDown`): the arrows step a frame,
    /// Home and End jump to the ends, Option with an arrow trims the clip's start, Option-Command
    /// its end. Shift makes each step a second.
    pub fn timeline_key(&mut self, e: &KeyEvent) -> bool {
        let m = e.mods;
        let forward = match e.key {
            Key::Left => false,
            Key::Right => true,
            Key::Home if !m.alt && !m.cmd && !m.ctrl => {
                self.jump(0.0);
                return true;
            }
            Key::End if !m.alt && !m.cmd && !m.ctrl => {
                let end = self.transport.duration();
                self.jump(end);
                return true;
            }
            _ => return false,
        };
        if m.ctrl && !cornermark_platform::COMMAND_IS_CONTROL {
            return false;
        }
        let size = if m.shift { 1.0 } else { self.frame_step() } * if forward { 1.0 } else { -1.0 };
        match (m.alt, m.cmd) {
            (false, false) => {
                let t = self.playhead() + size;
                self.jump(t);
            }
            (true, false) => self.nudge(Edge::Start, size),
            (true, true) => self.nudge(Edge::End, size),
            (false, true) => return false,
        }
        true
    }

    /// One arrow press: a source frame.
    pub fn frame_step(&self) -> f64 {
        1.0 / self.project.source.fps.max(1) as f64
    }

    fn jump(&mut self, t: f64) {
        let t = t.clamp(0.0, self.transport.duration());
        self.scrub(t, Scrub::Began);
        self.scrub(t, Scrub::Ended);
    }

    /// The pictures arrived from the thumbnail thread.
    pub fn thumbnails_ready(&mut self, pictures: Vec<cornermark_video::thumbnails::Thumbnail>) {
        self.timeline.thumbnails = pictures
            .into_iter()
            .map(|p| {
                let pixels = Pixels::new();
                pixels.set(p.width, p.height, p.rgba);
                pixels
            })
            .collect();
    }

    /// What screen readers read as the timeline's value (Swift `accessibilityValue`).
    pub fn timeline_value(&self) -> String {
        let clips = self.clips();
        let (n, now) = (clips.clips.len(), self.playhead());
        if n <= 1 {
            return timecode_text(now);
        }
        let number = |v: usize| crate::capture::overlay::readout_number(v as i64);
        let mut args =
            vec![("time", timecode_text(now).into()), ("index", number(clips.clip_index(now) + 1).into()), ("count", number(n).into())];
        match self.timeline.selection {
            None => tr_args("{time}, clip {index} of {count}", &args),
            Some(picked) => {
                args.push(("picked", number(picked + 1).into()));
                tr_args("{time}, clip {index} of {count}, clip {picked} picked", &args)
            }
        }
    }
}

/// Swift `TimelineView.keyHelp`.
pub fn key_help() -> String {
    if crate::actions::KeyLabels::windows_wording() {
        let name = crate::actions::windows_key_name;
        return cornermark_l10n::tr_args(
            "Left and Right move the playhead a frame. {alt} with Left or Right moves the clip's start, {both} its end. {shift} makes each step a second.",
            &[
                ("alt", name(crate::actions::modifiers::OPTION).into()),
                (
                    "both",
                    crate::actions::windows_modifiers(crate::actions::modifiers::CONTROL | crate::actions::modifiers::OPTION)
                        .join("+")
                        .into(),
                ),
                ("shift", name(crate::actions::modifiers::SHIFT).into()),
            ],
        );
    }
    tr(
        "Left and Right move the playhead a frame. Option with Left or Right moves the clip's start, Option-Command its end. Shift makes each step a second.",
    )
}

/// The timeline drawn for `s`, as wide as the window.
pub fn view(s: &VideoEditorWindow, t: Theme) -> El {
    let clips = s.clips();
    let width = f64::from(s.timeline.width);
    let layout = Layout { timeline: &clips, width, trim: s.timeline.trim.as_ref() };
    let scale = layout.scale();
    let mut shape = Shape::new();
    let mut root = el()
        .key("video.timeline")
        .w_full()
        .h(metrics::HEIGHT as f32)
        .fill(t.c(Role::BgWindow))
        // Time runs left to right in every language (Swift `KeepsLeftToRight`).
        .dir(Direction::Ltr)
        .role("slider")
        .label(tr("Timeline"))
        .help(key_help())
        .a11y_value(s.timeline_value())
        .focusable(true)
        .cursor(if s.timeline.trim.is_some() || s.timeline.over_edge { Cursor::ResizeEw } else { Cursor::Default })
        .on_layout(|s: &mut VideoEditorWindow, r| s.timeline.width = r[2])
        .on_pointer_move_local(|s: &mut VideoEditorWindow, p, tx: &mut Tx| {
            let clips = s.clips();
            let layout = Layout { timeline: &clips, width: f64::from(s.timeline.width), trim: None };
            let (x, y) = (f64::from(p.x), f64::from(p.y));
            let hovered = s.zooms.hover;
            // A clip's edge or a zoom's edge takes the resize pointer.
            let on_zoom_edge = s.zoom_hover(&layout, x, y);
            let over = layout.edge_at(x, y).is_some() || on_zoom_edge;
            if over != s.timeline.over_edge || s.zooms.hover.is_some() || hovered.is_some() {
                s.timeline.over_edge = over;
                tx.instant();
            } else {
                tx.live_only();
            }
        })
        .on_hover_change(|s: &mut VideoEditorWindow, hovering, tx: &mut Tx| {
            if !hovering && s.zooms.hover.take().is_some() {
                tx.instant();
            }
        })
        .on_drag(|s: &mut VideoEditorWindow, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            let phase = match d.phase {
                Phase::Down => Scrub::Began,
                Phase::Move => Scrub::Moved,
                Phase::Up => Scrub::Ended,
            };
            s.timeline_pointer(f64::from(d.x), f64::from(d.y), phase);
        })
        .on_key(|s: &mut VideoEditorWindow, e: &KeyEvent, tx: &mut Tx| {
            // After a press in the zoom lane its arrows pick and move zooms (`zoom_lane_key`).
            let used = if s.zooms.lane_keys { s.zoom_lane_key(e) } else { s.timeline_key(e) };
            if used {
                tx.instant();
            }
            used
        })
        // Assistive technology's increment and decrement move the playhead a second.
        .on_step(|s: &mut VideoEditorWindow, delta: i32, tx: &mut Tx| {
            let t = s.playhead() + f64::from(delta);
            s.jump(t);
            tx.instant();
        });

    // The ruler: minor ticks, then labelled ones whose labels never run into each other.
    let ruler = layout.ruler_rect();
    let duration = clips.duration();
    let pps = scale.points_per_second();
    let step = scale.major_step(metrics::LABEL_SPACING);
    let minor = step / if step * pps >= 60.0 { 5.0 } else { 2.0 };
    let bottom = (ruler[1] + ruler[3]) as f32;
    if minor * pps >= 6.0 {
        let mut n = 0;
        while n as f64 * minor <= duration + 1e-9 {
            let x = scale.x(n as f64 * minor).round() as f32;
            shape = shape.rect([x - 0.5, bottom - 4.0, 1.0, 4.0], t.c(Role::Border));
            n += 1;
        }
    }
    let mut label_end = f64::NEG_INFINITY;
    for tick in scale.ticks(metrics::LABEL_SPACING) {
        let x = scale.x(tick).round();
        shape = shape.rect([x as f32 - 0.5, bottom - 8.0, 1.0, 8.0], t.c(Role::BorderStrong));
        let label = digits(&timecode_label(tick, step));
        // IBM Plex Mono: every figure is 0.6 em wide.
        let label_width = label.chars().count() as f64 * f64::from(type_::READOUT.size) * 0.6;
        // Clear of the playhead's head when it rests on the tick.
        let lx = (x + 8.0).min(width - metrics::TRAILING - label_width);
        // The last label is pushed in from the edge; it keeps its tick but not its text when it
        // would run into the one before.
        if lx < label_end + 8.0 {
            continue;
        }
        root = root.child(
            text(label).font(type_::READOUT).color(t.c(Role::TextSecondary)).absolute(lx as f32, ruler[1] as f32 + 1.0).a11y_hidden(),
        );
        label_end = lx + label_width;
    }

    // The lanes' glyphs in the gutter, and the zoom lane with its zooms.
    let (zoom_lane, clip_lane) = (layout.zoom_lane_rect(), layout.clip_lane_rect());
    for (symbol, lane) in [("plus.magnifyingglass", zoom_lane), ("film", clip_lane)] {
        root = root.child(
            el().absolute(0.0, lane[1] as f32)
                .size(metrics::GUTTER as f32, lane[3] as f32)
                .center()
                .child(glyph::glyph(symbol, size::ICON, t.c(Role::TextSecondary)))
                .a11y_hidden(),
        );
    }
    root = root.child(super::zooms::lane(s, &layout, t));

    // The clips, clipped to the lanes' column so a trim that shifts the scale stays inside.
    if duration > 0.0 {
        let rects = layout.clip_rects();
        let mut column = el()
            .absolute(metrics::GUTTER as f32, 0.0)
            .size((width - metrics::GUTTER).max(0.0) as f32, metrics::HEIGHT as f32)
            .clip_rounded(0.0);
        let shift = |r: Rect| [r[0] - metrics::GUTTER, r[1], r[2], r[3]];
        for (i, r) in rects.iter().enumerate() {
            column = column.child(clip_box(s, &clips, &scale, i, shift(*r), t));
        }
        if let Some(i) = s.timeline.selection
            && let Some(r) = rects.get(i)
        {
            column = column.child(selection_frame(shift(*r), t));
        }
        root = root.child(column);
        // A notch above and below the clip lane at every cut, pointing at the seam.
        let (w, h) = (8.0f32, 5.0f32);
        let (top, low) = (clip_lane[1] as f32, (clip_lane[1] + clip_lane[3]) as f32);
        for x in layout.cut_marks() {
            let x = x as f32;
            for (base, tip) in [(top - h - 1.0, top - 1.0), (low + h + 1.0, low + 1.0)] {
                shape = shape.fill(vec![[x - w / 2.0, base], [x + w / 2.0, base], [x, tip]], t.c(Role::TextSecondary));
            }
        }
    }

    // The playhead: a strong neutral line with a head in the ruler. It marks a moment, not a
    // selection, so it takes no accent.
    let x = scale.x(s.playhead()).round() as f32;
    let height = (clip_lane[1] + clip_lane[3] - ruler[1]) as f32;
    let mid = PLAYHEAD_WIDTH / 2.0;
    let ink = t.c(Role::BgInverse);
    let head = Shape::new()
        .rect([mid - 1.0, 6.0, 2.0, height - 6.0], ink)
        .fill(vec![[mid - 6.0, 0.0], [mid + 6.0, 0.0], [mid + 6.0, 7.0], [mid, 13.0], [mid - 6.0, 7.0]], ink);
    root = root.child(el().key("video.playhead").absolute(x - mid, ruler[1] as f32).size(PLAYHEAD_WIDTH, height).shape(head).a11y_hidden());
    root.shape(shape)
}

/// One clip: its own stretch of the recording in pictures, so a cut shows where the picture
/// jumps.
fn clip_box(s: &VideoEditorWindow, clips: &ClipTimeline, scale: &TimelineScale, i: usize, r: Rect, t: Theme) -> El {
    let mut b = el()
        .key(format!("video.clip.{i}"))
        .absolute(r[0] as f32, r[1] as f32)
        .size(r[2] as f32, r[3] as f32)
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .clip_rounded(radius::SM)
        .a11y_hidden();
    let pictures = &s.timeline.thumbnails;
    if !pictures.is_empty() && clips.source_duration > 0.0 {
        let source = &s.project.source;
        let aspect = if source.point_height > 0.0 { source.point_width / source.point_height } else { 16.0 / 9.0 };
        let slot = (r[3] * aspect).round().max(1.0);
        let (clip, start) = (clips.clips[i], clips.starts()[i]);
        let mut x = 0.0;
        while x < r[2] {
            // The clip's box is placed in the column, which starts at the gutter.
            let at = scale.time(r[0] + metrics::GUTTER + x + slot / 2.0);
            let moment = clip.start + (at - start).clamp(0.0, clip.duration());
            let n = ((moment / clips.source_duration * pictures.len() as f64).floor() as usize).min(pictures.len() - 1);
            b = b.child(el().absolute(x as f32, 0.0).size(slot as f32, r[3] as f32).pixels(&pictures[n]).a11y_hidden());
            x += slot;
        }
    }
    b.child(el().absolute(0.0, 0.0).size(r[2] as f32, r[3] as f32).radius(radius::SM).continuous_corners().border(1.0, t.c(Role::Border)))
}

/// The picked clip: the selection frame of the picture editor, with a grip on each edge.
fn selection_frame(r: Rect, t: Theme) -> El {
    let (w, h) = (r[2] as f32, r[3] as f32);
    let halo = t.c(Role::SelectionHalo);
    let stroke = t.c(Role::SelectionStroke);
    let grip_h = (h * 0.45).round();
    let mut frame = el()
        .key("video.clipSelection")
        .absolute(r[0] as f32, r[1] as f32)
        .size(w, h)
        .child(el().absolute(0.0, 0.0).size(w, h).radius(radius::SM).continuous_corners().border(4.0, halo))
        .child(el().absolute(0.0, 0.0).size(w, h).radius(radius::SM).continuous_corners().border(2.0, stroke))
        .a11y_hidden();
    for x in [1.0, w - 1.0] {
        frame = frame.child(
            el().absolute(x - 3.0, (h - grip_h) / 2.0 - 1.0)
                .size(6.0, grip_h + 2.0)
                .radius(3.0)
                .fill(halo)
                .child(el().absolute(1.0, 1.0).size(4.0, grip_h).radius(2.0).fill(stroke)),
        );
    }
    frame
}

/// A timecode in the language's digits.
fn digits(ascii: &str) -> String {
    let loc = cornermark_l10n::current();
    ascii.chars().map(|c| c.to_digit(10).map_or_else(|| c.to_string(), |d| loc.format(i64::from(d)))).collect()
}
