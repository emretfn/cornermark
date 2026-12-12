//! The editor's state without a window (Swift `EditorModel` and the pointer half of
//! `CanvasView`): the document's undo history, the tool, the selection, each tool's style, and
//! the one gesture in flight. Points are source pixels; `screen_scale` is screen points per
//! source pixel, for the drag threshold and the hit tolerance, which Swift measures on screen.
//!
//! The document changes only through [`EditorModel::perform`] (an [`EditCommand`]), so undo and
//! redo are Core's `EditHistory`.

use std::collections::HashMap;

use cornermark_core::document::{Annotation, AnnotationKind, Document, EditCommand, Uuid};
use cornermark_core::edit::{CoalescingKey, EditHistory};
use cornermark_core::geometry::Point;
use cornermark_render::FontText;

use super::tools::{DragInput, InputModel, Tool, ToolStyle};

/// Pointer travel, in screen points, before a press turns into a drag (Swift `dragThreshold`).
pub const DRAG_THRESHOLD: f64 = 3.0;

/// The pointer interaction in flight (Swift `Gesture`, the parts E1 ports).
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Idle,
    Drawing { tool: Tool, input: DragInput, engaged: bool, provisional: Option<Annotation> },
    Moving { original: Annotation, grab: Point, current: Annotation, engaged: bool },
}

/// A fresh random annotation id (Swift `UUID()`, version 4).
pub fn new_id() -> Uuid {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let state = std::collections::hash_map::RandomState::new();
    let half = |salt: u64| {
        let mut h = state.build_hasher();
        h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
        h.write_u64(salt);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.finish()
    };
    let raw = (u128::from(half(1)) << 64) | u128::from(half(2));
    // Version 4, RFC 4122 variant.
    Uuid((raw & !(0xF000u128 << 64) | (0x4000u128 << 64)) & !(0xC000u128 << 48) | (0x8000u128 << 48))
}

pub struct EditorModel {
    history: EditHistory,
    revision: u64,
    tool: Tool,
    selection: Option<Uuid>,
    styles: HashMap<Tool, ToolStyle>,
    gesture: Gesture,
}

impl EditorModel {
    /// Tool widths and sizes grow with the picture: one step per 1400 px of its long side
    /// (Swift `EditorModel.init`).
    pub fn new(document: Document) -> EditorModel {
        let scale = (document.pixel_size.width.max(document.pixel_size.height) / 1400.0).round().max(1.0);
        let styles = Tool::ALL
            .into_iter()
            .map(|t| {
                let mut s = t.spec().base_style;
                s.width *= scale;
                s.font_size *= scale;
                s.pixel_block = (s.pixel_block as f64 * scale) as i64;
                (t, s)
            })
            .collect();
        EditorModel {
            history: EditHistory::new(document),
            revision: 0,
            tool: Tool::Select,
            selection: None,
            styles,
            gesture: Gesture::Idle,
        }
    }

    pub fn document(&self) -> &Document {
        self.history.present()
    }

    /// Bumps on every change of the document.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn selection(&self) -> Option<Uuid> {
        self.selection
    }

    pub fn selected_annotation(&self) -> Option<&Annotation> {
        let id = self.selection?;
        self.document().annotations.iter().find(|a| a.id == id)
    }

    pub fn style(&self, tool: Tool) -> ToolStyle {
        self.styles.get(&tool).cloned().unwrap_or_else(|| tool.spec().base_style)
    }

    pub fn gesture(&self) -> &Gesture {
        &self.gesture
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn perform(&mut self, command: &EditCommand, coalescing: Option<CoalescingKey>) {
        let before = self.document().clone();
        self.history.apply(command, coalescing);
        self.did_edit(&before);
    }

    /// Cancels the gesture in flight, then steps back (Swift `undo()`).
    pub fn undo(&mut self) -> bool {
        self.gesture = Gesture::Idle;
        let before = self.document().clone();
        let ok = self.history.undo();
        self.did_edit(&before);
        ok
    }

    pub fn redo(&mut self) -> bool {
        self.gesture = Gesture::Idle;
        let before = self.document().clone();
        let ok = self.history.redo();
        self.did_edit(&before);
        ok
    }

    fn did_edit(&mut self, before: &Document) {
        if self.document() == before {
            return;
        }
        self.revision += 1;
        if let Some(id) = self.selection
            && !self.document().annotations.iter().any(|a| a.id == id)
        {
            self.selection = None;
        }
    }

    pub fn select(&mut self, id: Option<Uuid>) {
        if id != self.selection {
            self.history.end_coalescing();
            self.selection = id;
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.tool {
            self.history.end_coalescing();
            self.tool = tool;
            self.selection = None;
            self.gesture = Gesture::Idle;
        }
    }

    /// Esc: drops the gesture in flight, else the selection (Swift `escape()`, without crop).
    pub fn escape(&mut self) {
        if self.gesture != Gesture::Idle {
            self.gesture = Gesture::Idle;
        } else {
            self.select(None);
        }
    }

    /// Delete: removes the selected annotation (Select tool only).
    pub fn delete_selection(&mut self) {
        if self.tool == Tool::Select
            && let Some(id) = self.selection
        {
            self.perform(&EditCommand::Remove(id), None);
        }
    }

    /// Arrow keys: moves the selection `step` pixels, one undo step per run of presses.
    pub fn nudge(&mut self, dx: f64, dy: f64, step: f64) {
        if self.tool != Tool::Select {
            return;
        }
        if let Some(a) = self.selected_annotation().cloned() {
            let key = CoalescingKey(format!("nudge.{}", a.id));
            self.perform(&EditCommand::Update(a.translated(dx * step, dy * step)), Some(key));
        }
    }

    /// Smallest positive number no counter uses yet.
    pub fn next_counter_number(&self) -> i64 {
        let used: std::collections::HashSet<i64> = self
            .document()
            .annotations
            .iter()
            .filter_map(|a| if let AnnotationKind::Counter { number, .. } = a.kind { Some(number) } else { None })
            .collect();
        (1..).find(|n| !used.contains(n)).unwrap_or(1)
    }

    /// The annotation shown in place of the committed one while a gesture runs, and the committed
    /// one to leave out (Swift `liveState`).
    pub fn live(&self) -> (Option<Annotation>, Option<Uuid>) {
        match &self.gesture {
            Gesture::Drawing { engaged: true, provisional, .. } => (provisional.clone(), None),
            Gesture::Moving { engaged: true, current, original, .. } => (Some(current.clone()), Some(original.id)),
            _ => (None, None),
        }
    }

    /// Pointer down at `at` (Swift `mouseDown`).
    pub fn press(&mut self, at: Point, screen_scale: f64, shift: bool) {
        match self.tool.spec().input {
            InputModel::Select => self.press_select(at, screen_scale),
            InputModel::Drag | InputModel::Freehand | InputModel::Click => {
                self.select(None);
                let input = DragInput { start: at, end: at, points: vec![at], constrain: shift };
                let engaged = self.tool.spec().input == InputModel::Click;
                let mut g = Gesture::Drawing { tool: self.tool, input, engaged, provisional: None };
                self.refresh_provisional(&mut g);
                self.gesture = g;
            }
            InputModel::Crop | InputModel::Inert | InputModel::Text => {}
        }
    }

    fn press_select(&mut self, at: Point, screen_scale: f64) {
        let tolerance = 6.0 / screen_scale.max(0.0001);
        let Some(id) = self.document().annotation_id_at(at, tolerance, &FontText) else {
            self.select(None);
            return;
        };
        self.select(Some(id));
        if let Some(a) = self.selected_annotation().cloned() {
            self.gesture = Gesture::Moving { original: a.clone(), grab: at, current: a, engaged: false };
        }
    }

    /// Pointer moved with the button down (Swift `mouseDragged`).
    pub fn drag(&mut self, at: Point, screen_scale: f64, shift: bool) {
        let mut g = std::mem::replace(&mut self.gesture, Gesture::Idle);
        match &mut g {
            Gesture::Drawing { tool, input, engaged, .. } => {
                input.end = at;
                input.constrain = shift;
                if tool.spec().input == InputModel::Freehand && input.points.last().is_none_or(|p| p.distance(at) * screen_scale >= 1.0) {
                    input.points.push(at);
                }
                if !*engaged && input.start.distance(at) * screen_scale >= DRAG_THRESHOLD {
                    *engaged = true;
                }
            }
            Gesture::Moving { original, grab, current, engaged } => {
                if !*engaged && grab.distance(at) * screen_scale >= DRAG_THRESHOLD {
                    *engaged = true;
                }
                if *engaged {
                    let d = at - *grab;
                    *current = original.translated(d.x, d.y);
                }
            }
            Gesture::Idle => {}
        }
        self.refresh_provisional(&mut g);
        self.gesture = g;
    }

    /// Pointer up (Swift `mouseUp`): commits what the gesture made.
    pub fn release(&mut self) {
        match std::mem::replace(&mut self.gesture, Gesture::Idle) {
            Gesture::Drawing { engaged: true, provisional: Some(a), .. } => self.perform(&EditCommand::Add(a), None),
            Gesture::Moving { engaged: true, current, .. } => self.perform(&EditCommand::Update(current), None),
            _ => {}
        }
    }

    /// Swift `provisionalAnnotation`: the tool's annotation for the gesture so far, keeping its
    /// id (and a pixelate seed) across moves.
    fn refresh_provisional(&self, g: &mut Gesture) {
        let Gesture::Drawing { tool, input, engaged: true, provisional } = g else { return };
        let style = self.style(*tool);
        let Some(mut kind) = (tool.spec().build)(input, &style, self.next_counter_number()) else { return };
        let id = provisional.as_ref().map_or_else(new_id, |p| p.id);
        if let AnnotationKind::Pixelate { seed, .. } = &mut kind {
            *seed = match provisional.as_ref().map(|p| &p.kind) {
                Some(AnnotationKind::Pixelate { seed: old, .. }) => *old,
                _ => new_id().0 as u64 | 1,
            };
        }
        *provisional = Some(Annotation { id, kind, stroke: style.stroke() });
    }
}
