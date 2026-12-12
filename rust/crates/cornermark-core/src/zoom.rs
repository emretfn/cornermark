//! Zooms on the finished video (Swift `Zoom.swift`, `ZoomFollow.swift`): the camera's crop at any
//! moment ([`camera_rect`]), the pointer-following path it aims along ([`FollowPath`]) and the
//! lane's edits ([`ZoomLane`]). Everything is pure in the project and the time asked about, so the
//! preview and the export agree frame by frame at any frame rate.

use std::sync::{Arc, Mutex};

use crate::clip_timeline::Clip;
use crate::document::Uuid;
use crate::frame_state::ZoomRect;
use crate::pointer_path::{PointerPath, critical_spring};
use crate::project::{CursorMotion, PointerSample, ProjectSource, RecordingProject, Zoom, ZoomAnimation, ZoomMode, ZoomPoint};

fn clamp_scale(scale: f64) -> f64 {
    scale.max(Zoom::SCALE_RANGE.0).min(Zoom::SCALE_RANGE.1)
}

impl ZoomAnimation {
    /// A rest at the whole picture shorter than this between two zooms would read as a bounce, so
    /// the camera goes from the first zoom straight to the second.
    pub fn join_gap(&self) -> f64 {
        2.0 * self.duration
    }

    /// Each end of a zoom moves for the full duration, or for half the zoom when it is shorter.
    pub fn ramp(&self, zoom: &Zoom) -> f64 {
        self.duration.min(zoom.duration() / 2.0)
    }

    /// Seconds the following camera takes to settle 95% of a sudden change.
    pub fn settle_time(&self) -> f64 {
        Self::SETTLE_PRODUCT / self.drift_rate
    }

    pub fn drift_rate_settling(seconds: f64) -> f64 {
        Self::SETTLE_PRODUCT / seconds
    }

    const SETTLE_PRODUCT: f64 = 4.743864518;
}

impl Zoom {
    /// The level as a whole percentage, the way the lane and the menu name it.
    pub fn percent(scale: f64) -> String {
        format!("{}%", (scale * 100.0).round() as i64)
    }
}

/// Zero speed and zero acceleration at both ends, the fastest point exactly halfway (Swift
/// `ZoomCurve.smootherstep`).
pub fn smootherstep(u: f64) -> f64 {
    let x = u.max(0.0).min(1.0);
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

/// What the finished video shows at `t` seconds (Swift `ZoomCamera.rect(_:at:)`). A zoom that
/// follows the cursor aims where [`FollowPath`] says.
pub fn camera_rect(project: &RecordingProject, t: f64) -> ZoomRect {
    let zooms = &project.edits.zooms;
    if zooms.is_empty() {
        return ZoomRect::FULL;
    }
    let follow = FollowPath::of(project);
    rect(zooms, t, &project.edits.zoom_animation, follow.as_deref())
}

/// The same with every zoom aimed at its stored center.
pub fn camera_rect_of(zooms: &[Zoom], t: f64, animation: &ZoomAnimation) -> ZoomRect {
    rect(zooms, t, animation, None)
}

fn rect(zooms: &[Zoom], t: f64, animation: &ZoomAnimation, follow: Option<&FollowPath>) -> ZoomRect {
    let Some(i) = zooms.iter().rposition(|z| z.start <= t) else { return ZoomRect::FULL };
    let aim = |k: usize| target(&zooms[k], follow.and_then(|f| f.center(k, t)));
    let zoom = &zooms[i];
    let joined_next = i + 1 < zooms.len() && zooms[i + 1].start - zoom.end < animation.join_gap();
    if t >= zoom.end {
        return if joined_next { aim(i) } else { ZoomRect::FULL };
    }
    let joined_previous = i > 0 && zoom.start - zooms[i - 1].end < animation.join_gap();
    let ramp = animation.ramp(zoom);
    if t < zoom.start + ramp {
        let from = if joined_previous { aim(i - 1) } else { ZoomRect::FULL };
        return blend(from, aim(i), smootherstep((t - zoom.start) / ramp));
    }
    if !joined_next && t > zoom.end - ramp {
        return blend(ZoomRect::FULL, aim(i), smootherstep((zoom.end - t) / ramp));
    }
    aim(i)
}

/// The zoom's level around `center`, or its stored center, moved inside the picture where it sits
/// too close to an edge (Swift `ZoomCamera.target`).
pub fn target(zoom: &Zoom, center: Option<ZoomPoint>) -> ZoomRect {
    let side = 1.0 / clamp_scale(zoom.scale);
    let c = center.unwrap_or(zoom.center);
    let origin = |v: f64| (v - side / 2.0).max(0.0).min(1.0 - side);
    ZoomRect { x: origin(c.x), y: origin(c.y), width: side, height: side }
}

/// The nearest center whose view at `scale` stays inside the picture (Swift `ZoomCamera.reachable`).
pub fn reachable(c: ZoomPoint, scale: f64) -> ZoomPoint {
    let half = 0.5 / clamp_scale(scale);
    let clamp = |v: f64| if v.is_finite() { v.max(half).min(1.0 - half) } else { 0.5 };
    ZoomPoint { x: clamp(c.x), y: clamp(c.y) }
}

/// The scale goes from `a`'s to `b`'s by equal ratios, growing about the one point that sits
/// still in both; equal scales pan in a straight line (Swift `ZoomCamera.blend`).
pub fn blend(a: ZoomRect, b: ZoomRect, e: f64) -> ZoomRect {
    let scale = a.scale() * (b.scale() / a.scale()).powf(e);
    let side = 1.0 / scale;
    if (a.width - b.width).abs() <= 1e-12 {
        return ZoomRect { x: a.x + (b.x - a.x) * e, y: a.y + (b.y - a.y) * e, width: side, height: side };
    }
    let k = b.width / a.width;
    let (fx, fy) = ((b.x - a.x * k) / (1.0 - k), (b.y - a.y * k) / (1.0 - k));
    let grow = side / a.width;
    ZoomRect { x: fx + (a.x - fx) * grow, y: fy + (a.y - fy) * grow, width: side, height: side }
}

/// The spacing of the precomputed follow track, in seconds of the finished video.
const STEP: f64 = 1.0 / 240.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct FollowState {
    lx: f64,
    ly: f64,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
}

#[derive(Clone, Debug)]
struct Track {
    start: f64,
    end: f64,
    scale: f64,
    rate: f64,
    states: Vec<FollowState>,
}

fn bounds(scale: f64) -> (f64, f64) {
    let half = 0.5 / clamp_scale(scale);
    (half, 1.0 - half)
}

impl Track {
    fn state(&self, t: f64) -> FollowState {
        let u = t.max(self.start).min(self.end) - self.start;
        let k = ((u / STEP) as usize).min(self.states.len() - 1);
        let a = self.states[k];
        let b = self.states.get(k + 1).copied().unwrap_or(a);
        let tau = (u - k as f64 * STEP).min(STEP);
        let f = tau / STEP;
        let (lo, hi) = bounds(self.scale);
        let clamp = |v: f64| v.max(lo).min(hi);
        let (x, vx) = critical_spring::advance(a.x, a.vx, clamp(a.lx), clamp(b.lx), STEP, tau, self.rate);
        let (y, vy) = critical_spring::advance(a.y, a.vy, clamp(a.ly), clamp(b.ly), STEP, tau, self.rate);
        FollowState { lx: a.lx + (b.lx - a.lx) * f, ly: a.ly + (b.ly - a.ly) * f, x, y, vx, vy }
    }
}

/// Where each zoom that follows the cursor aims over time (Swift `FollowPath`). The camera aims
/// for a lazy point that stays put while the pointer is within the dead zone of the view around it
/// and is dragged by the pointer at its edge; the camera's centre follows the lazy point, held
/// inside the picture, through a critically damped spring.
#[derive(Clone, Debug)]
pub struct FollowPath {
    tracks: Vec<Option<Track>>,
}

impl FollowPath {
    /// `pointer` gives the drawn pointer at a moment of the finished video, as fractions of the
    /// recorded area.
    pub fn new(zooms: &[Zoom], animation: &ZoomAnimation, pointer: impl Fn(f64) -> (f64, f64)) -> FollowPath {
        let rate = animation.drift_rate;
        let mut tracks: Vec<Option<Track>> = Vec::with_capacity(zooms.len());
        for (i, zoom) in zooms.iter().enumerate() {
            if zoom.mode != ZoomMode::FollowCursor {
                tracks.push(None);
                continue;
            }
            // A zoom the next one moves in from is still aimed at while that move lasts.
            let end = match zooms.get(i + 1) {
                Some(next) if next.start - zoom.end < animation.join_gap() => next.start + animation.ramp(next),
                _ => zoom.end,
            };
            let (lo, hi) = bounds(zoom.scale);
            let clamp = |v: f64| v.max(lo).min(hi);
            let before = if i > 0 && zoom.start - zooms[i - 1].end < animation.join_gap() { tracks[i - 1].as_ref() } else { None };
            let mut state = match before {
                // Following on from a zoom that followed too keeps its drift.
                Some(before) => {
                    let mut s = before.state(zoom.start);
                    if s.x != clamp(s.x) {
                        s.x = clamp(s.x);
                        s.vx = 0.0;
                    }
                    if s.y != clamp(s.y) {
                        s.y = clamp(s.y);
                        s.vy = 0.0;
                    }
                    s
                }
                None => {
                    let p = pointer(zoom.start);
                    FollowState { lx: p.0, ly: p.1, x: clamp(p.0), y: clamp(p.1), vx: 0.0, vy: 0.0 }
                }
            };
            let reach = animation.dead_zone / 2.0 / clamp_scale(zoom.scale);
            let drag = |lazy: f64, p: f64| lazy.max(p - reach).min(p + reach);
            let count = (((end - zoom.start) / STEP).ceil() as i64).max(1) as usize;
            let mut states = Vec::with_capacity(count + 1);
            states.push(state);
            for k in 1..=count {
                let p = pointer(zoom.start + k as f64 * STEP);
                let a = state;
                let (lx, ly) = (drag(a.lx, p.0), drag(a.ly, p.1));
                let (x, vx) = critical_spring::advance(a.x, a.vx, clamp(a.lx), clamp(lx), STEP, STEP, rate);
                let (y, vy) = critical_spring::advance(a.y, a.vy, clamp(a.ly), clamp(ly), STEP, STEP, rate);
                state = FollowState { lx, ly, x, y, vx, vy };
                states.push(state);
            }
            tracks.push(Some(Track { start: zoom.start, end: zoom.start + count as f64 * STEP, scale: zoom.scale, rate, states }));
        }
        FollowPath { tracks }
    }

    /// Where zoom `index` aims at `t`, or `None` when it is aimed by hand.
    pub fn center(&self, index: usize, t: f64) -> Option<ZoomPoint> {
        let s = self.tracks.get(index)?.as_ref()?.state(t);
        Some(ZoomPoint { x: s.x, y: s.y })
    }

    /// The path of `project`'s follow zooms, built at most once while it is in use. `None` when no
    /// zoom follows the cursor or the recording has no pointer to follow.
    pub fn of(project: &RecordingProject) -> Option<Arc<FollowPath>> {
        let source = &project.source;
        if !project.edits.zooms.iter().any(|z| z.mode == ZoomMode::FollowCursor)
            || project.events.pointer.is_empty()
            || source.point_width <= 0.0
            || source.point_height <= 0.0
        {
            return None;
        }
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.iter().position(|(key, _)| key.matches(project)) {
            let entry = cache.remove(hit);
            let path = entry.1.clone();
            cache.insert(0, entry);
            return Some(path);
        }
        let key = Key::of(project);
        let path = Arc::new(key.build()?);
        cache.insert(0, (key, path.clone()));
        cache.truncate(4);
        Some(path)
    }
}

/// What a follow path depends on (Swift `FollowPath.Key`).
struct Key {
    pointer: Vec<PointerSample>,
    motion: CursorMotion,
    zooms: Vec<Zoom>,
    animation: ZoomAnimation,
    clips: Vec<Clip>,
    source: ProjectSource,
}

impl Key {
    fn of(p: &RecordingProject) -> Key {
        Key {
            pointer: p.events.pointer.clone(),
            motion: p.edits.cursor.motion,
            zooms: p.edits.zooms.clone(),
            animation: p.edits.zoom_animation,
            clips: p.edits.clips.clone(),
            source: p.source.clone(),
        }
    }

    fn matches(&self, p: &RecordingProject) -> bool {
        self.motion == p.edits.cursor.motion
            && self.animation == p.edits.zoom_animation
            && self.zooms == p.edits.zooms
            && self.clips == p.edits.clips
            && self.source == p.source
            && self.pointer == p.events.pointer
    }

    fn build(&self) -> Option<FollowPath> {
        let path = PointerPath::new(&self.pointer)?;
        let timeline = crate::clip_timeline::ClipTimeline::new(&self.clips, self.source.duration, self.source.fps);
        let (w, h) = (self.source.point_width, self.source.point_height);
        let smooth = self.motion == CursorMotion::Smooth;
        // The camera keeps the pointer the viewer sees in view, which under Smooth trails the recorded one.
        Some(FollowPath::new(&self.zooms, &self.animation, |t| {
            let s = timeline.source_time(t);
            let p = if smooth { path.smoothed(s) } else { path.recorded(s) };
            (p.0 / w, p.1 / h)
        }))
    }
}

type Cached = (Key, Arc<FollowPath>);
static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());

/// Which edge of a zoom an edit moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomEdge {
    Start,
    End,
}

/// The zooms of one video, ordered and apart, with the edits the lane offers (Swift `ZoomLane`).
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomLane {
    zooms: Vec<Zoom>,
    pub duration: f64,
}

impl ZoomLane {
    /// Zooms are sorted and end with the video. One that overlaps the zoom before it, or keeps less
    /// than the shortest zoom inside the video, is left out.
    pub fn new(zooms: Vec<Zoom>, duration: f64) -> ZoomLane {
        let duration = duration.max(0.0);
        let mut sorted = zooms;
        sorted.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
        let mut kept: Vec<Zoom> = Vec::new();
        for mut zoom in sorted.into_iter().filter(|z| z.start >= 0.0) {
            zoom.end = zoom.end.min(duration);
            if zoom.duration() < Zoom::MINIMUM_DURATION - 1e-9 {
                continue;
            }
            if kept.last().is_some_and(|last| zoom.start < last.end) {
                continue;
            }
            kept.push(zoom);
        }
        ZoomLane { zooms: kept, duration }
    }

    pub fn zooms(&self) -> &[Zoom] {
        &self.zooms
    }

    pub fn into_zooms(self) -> Vec<Zoom> {
        self.zooms
    }

    pub fn index_of(&self, id: Uuid) -> Option<usize> {
        self.zooms.iter().position(|z| z.id == id)
    }

    pub fn zoom(&self, id: Uuid) -> Option<&Zoom> {
        self.index_of(id).map(|i| &self.zooms[i])
    }

    pub fn zoom_at(&self, t: f64) -> Option<&Zoom> {
        self.zooms.iter().find(|z| z.start <= t && t < z.end)
    }

    /// The free stretch `t` falls in.
    pub fn gap(&self, t: f64) -> Option<(f64, f64)> {
        if t < 0.0 || t > self.duration || self.zoom_at(t).is_some() {
            return None;
        }
        let low = self.zooms.iter().rev().find(|z| z.end <= t).map_or(0.0, |z| z.end);
        let high = self.zooms.iter().find(|z| z.start > t).map_or(self.duration, |z| z.start);
        Some((low, high))
    }

    /// A zoom over `from…to` inside the free stretch `from` falls in. A click passes no `to` and
    /// gets the default length, moved earlier when the stretch ends sooner.
    pub fn adding(&self, from: f64, to: Option<f64>, center: ZoomPoint) -> Option<(ZoomLane, Zoom)> {
        let (lo, hi) = self.gap(from.max(0.0).min(self.duration))?;
        if hi - lo < Zoom::MINIMUM_DURATION - 1e-9 {
            return None;
        }
        let (a, b) = match to {
            Some(to) => {
                let mut a = from.min(to).max(lo).min(hi);
                let mut b = from.max(to).max(lo).min(hi);
                if b - a < Zoom::MINIMUM_DURATION {
                    b = (a + Zoom::MINIMUM_DURATION).min(hi);
                    a = b - Zoom::MINIMUM_DURATION;
                }
                (a, b)
            }
            None => {
                let length = Zoom::DEFAULT_DURATION.min(hi - lo);
                let a = from.max(lo).min(hi - length);
                (a, a + length)
            }
        };
        let mut zoom = Zoom::new(a, b);
        zoom.center = center;
        let mut all = self.zooms.clone();
        all.push(zoom.clone());
        Some((ZoomLane::new(all, self.duration), zoom))
    }

    /// Moves a zoom to start at `start`, stopping at its neighbours and the ends of the video.
    pub fn moving(&self, id: Uuid, start: f64) -> ZoomLane {
        let Some(i) = self.index_of(id) else { return self.clone() };
        let length = self.zooms[i].duration();
        let low = if i > 0 { self.zooms[i - 1].end } else { 0.0 };
        let high = self.zooms.get(i + 1).map_or(self.duration, |z| z.start) - length;
        let s = start.max(low).min(high.max(low));
        self.updating(id, |z| {
            z.start = s;
            z.end = s + length;
        })
    }

    /// Moves one edge to `t`, stopping at the neighbour on that side and keeping the shortest length.
    pub fn resizing(&self, id: Uuid, edge: ZoomEdge, t: f64) -> ZoomLane {
        let Some(i) = self.index_of(id) else { return self.clone() };
        let zoom = &self.zooms[i];
        match edge {
            ZoomEdge::Start => {
                let low = if i > 0 { self.zooms[i - 1].end } else { 0.0 };
                let s = t.max(low).min(zoom.end - Zoom::MINIMUM_DURATION);
                self.updating(id, |z| z.start = s)
            }
            ZoomEdge::End => {
                let high = self.zooms.get(i + 1).map_or(self.duration, |z| z.start);
                let e = t.min(high).max(zoom.start + Zoom::MINIMUM_DURATION);
                self.updating(id, |z| z.end = e)
            }
        }
    }

    /// Two zooms with the same settings, meeting at `t`.
    pub fn splitting(&self, id: Uuid, t: f64) -> Option<(ZoomLane, Zoom)> {
        let zoom = self.zoom(id)?;
        if t - zoom.start < Zoom::MINIMUM_DURATION - 1e-9 || zoom.end - t < Zoom::MINIMUM_DURATION - 1e-9 {
            return None;
        }
        let (mut first, mut second) = (zoom.clone(), zoom.clone());
        first.end = t;
        second.id = crate::capture_store::new_id();
        second.start = t;
        let mut all: Vec<Zoom> = self.zooms.iter().filter(|z| z.id != id).cloned().collect();
        all.push(first);
        all.push(second.clone());
        Some((ZoomLane::new(all, self.duration), second))
    }

    /// A copy with the same settings and length in the first free stretch after the zoom.
    pub fn duplicating(&self, id: Uuid) -> Option<(ZoomLane, Zoom)> {
        let i = self.index_of(id)?;
        let zoom = &self.zooms[i];
        let mut low = zoom.end;
        let ends = self.zooms[i + 1..].iter().map(|z| (z.start, z.end)).chain([(self.duration, self.duration + 1.0)]);
        for (start, end) in ends {
            if start - low >= zoom.duration() - 1e-9 {
                let mut copy = zoom.clone();
                copy.id = crate::capture_store::new_id();
                copy.start = low;
                copy.end = low + zoom.duration();
                let mut all = self.zooms.clone();
                all.push(copy.clone());
                return Some((ZoomLane::new(all, self.duration), copy));
            }
            low = end;
        }
        None
    }

    pub fn removing(&self, id: Uuid) -> ZoomLane {
        ZoomLane::new(self.zooms.iter().filter(|z| z.id != id).cloned().collect(), self.duration)
    }

    pub fn updating(&self, id: Uuid, change: impl FnOnce(&mut Zoom)) -> ZoomLane {
        let mut change = Some(change);
        let all = self
            .zooms
            .iter()
            .map(|z| {
                let mut z = z.clone();
                if z.id == id
                    && let Some(f) = change.take()
                {
                    f(&mut z);
                }
                z
            })
            .collect();
        ZoomLane::new(all, self.duration)
    }

    pub fn setting_scale(&self, scale: f64) -> ZoomLane {
        let s = clamp_scale(scale);
        ZoomLane::new(self.zooms.iter().map(|z| Zoom { scale: s, ..z.clone() }).collect(), self.duration)
    }
}
