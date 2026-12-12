//! The editor's state without a window (Swift `EditorModel` and the pointer half of
//! `CanvasView`): the document's undo history, the tool, the selection, each tool's style, and
//! the one gesture in flight. Points are source pixels; `screen_scale` is screen points per
//! source pixel, for the drag threshold and the hit tolerance, which Swift measures on screen.
//!
//! The document changes only through [`EditorModel::perform`] (an [`EditCommand`]), so undo and
//! redo are Core's `EditHistory`.

use std::collections::HashMap;

use cornermark_core::document::{Annotation, AnnotationKind, BackgroundStyle, Document, EditCommand, Uuid};
use cornermark_core::edit::{CoalescingKey, EditHistory};
use cornermark_core::geometry::Point;
use cornermark_render::{FontText, RenderPlan, plan};

use rune::TextEdit;

use super::crop::{self, CropAspect, CropDraft, CropDrag};
use super::handles::{self, HandleKind};
use super::tools::{DragInput, InputModel, Tool, ToolStyle, restyled, style_of};

/// Pointer travel, in screen points, before a press turns into a drag (Swift `dragThreshold`).
pub const DRAG_THRESHOLD: f64 = 3.0;
/// How far from a handle's centre, in screen points, a press still takes it (Swift `handle(of:at:)`).
pub const HANDLE_REACH: f64 = 9.0;

/// The pointer interaction in flight (Swift `Gesture`, the parts E1 ports).
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Idle,
    Drawing {
        tool: Tool,
        input: DragInput,
        engaged: bool,
        provisional: Option<Annotation>,
    },
    Moving {
        original: Annotation,
        grab: Point,
        current: Annotation,
        engaged: bool,
    },
    /// The crop tool's frame being shaped (canvas pixels of the whole picture).
    Cropping(CropDrag),
    /// A selected annotation's handle being dragged.
    Resizing {
        original: Annotation,
        handle: HandleKind,
        current: Annotation,
    },
    /// The inline text editor is open.
    EditingText(Box<TextSession>),
}

/// The inline text editor (Swift `Gesture.TextSession`): the annotation it writes on commit, the
/// one it replaces, where it sits (source pixels) and what has been typed.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSession {
    pub id: Uuid,
    pub existing: Option<Annotation>,
    pub origin: Point,
    pub edit: TextEdit,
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
    crop_draft: Option<CropDraft>,
    /// What the text field edits while no session is open.
    scratch: TextEdit,
    /// The screen scale of the last press, for the release.
    screen_scale: f64,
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
            crop_draft: None,
            scratch: TextEdit::default(),
            screen_scale: 1.0,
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

    /// Cancels the gesture in flight (an open text editor commits), then steps back (Swift
    /// `undo()` after `cancelGesture()`).
    pub fn undo(&mut self) -> bool {
        self.cancel_gesture();
        let before = self.document().clone();
        let ok = self.history.undo();
        self.did_edit(&before);
        ok
    }

    pub fn redo(&mut self) -> bool {
        self.cancel_gesture();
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
        if self.crop_draft.is_some() && self.document().pixel_size != before.pixel_size {
            self.crop_draft = None;
        }
    }

    pub fn select(&mut self, id: Option<Uuid>) {
        if id != self.selection {
            self.history.end_coalescing();
            self.selection = id;
        }
    }

    /// Switches tool; an open text editor commits first (Swift `modelChanged(.tool)`).
    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.tool {
            self.commit_text();
            self.history.end_coalescing();
            self.tool = tool;
            self.selection = None;
            self.gesture = Gesture::Idle;
            self.crop_draft = (tool == Tool::Crop).then(|| CropDraft {
                rect: self.document().crop.unwrap_or_else(|| self.document().source_bounds()),
                aspect: CropAspect::Free,
            });
        }
    }

    /// Drops the gesture in flight; an open text editor commits (Swift `cancelGesture()`).
    pub fn cancel_gesture(&mut self) {
        self.commit_text();
        self.gesture = Gesture::Idle;
    }

    /// Esc: commits an open text editor, else drops the gesture in flight, else leaves the crop
    /// unapplied, else drops the selection (Swift `escape()`).
    pub fn escape(&mut self) {
        if self.text_session().is_some() {
            self.commit_text();
        } else if self.gesture != Gesture::Idle {
            self.gesture = Gesture::Idle;
        } else if self.tool == Tool::Crop {
            self.cancel_crop();
        } else {
            self.select(None);
        }
    }

    /// Return: applies the crop (Swift `returnKey()`).
    pub fn return_key(&mut self) {
        if self.tool == Tool::Crop {
            self.apply_crop();
        }
    }

    pub fn end_coalescing(&mut self) {
        self.history.end_coalescing();
    }

    // MARK: Crop

    /// What the canvas shows (Swift `displayDocument`): while the crop tool is open, the whole
    /// picture, without its crop, background or output scale, so the crop can be widened again.
    pub fn display_document(&self) -> Document {
        let mut doc = self.document().clone();
        if self.tool == Tool::Crop {
            doc.crop = None;
            doc.background = None;
            doc.output_scale = 1.0;
        }
        doc
    }

    /// The crop tool's plan: the whole picture, no background, so no assets are needed.
    pub fn crop_plan(&self) -> RenderPlan {
        plan(&self.display_document(), None)
    }

    pub fn crop_draft(&self) -> Option<&CropDraft> {
        self.crop_draft.as_ref()
    }

    /// Writes the draft as the document's crop and goes back to Select (Swift `applyCrop`).
    pub fn apply_crop(&mut self) {
        let Some(draft) = self.crop_draft else { return };
        self.perform(&EditCommand::SetCrop(Some(draft.rect)), None);
        self.set_tool(Tool::Select);
    }

    /// Leaves the crop as it was (Swift `cancelCrop`).
    pub fn cancel_crop(&mut self) {
        self.gesture = Gesture::Idle;
        self.set_tool(Tool::Select);
    }

    /// The whole picture again, keeping the aspect (Swift's Reset).
    pub fn reset_crop(&mut self) {
        if let Some(d) = &mut self.crop_draft {
            d.rect = self.history.present().source_bounds();
        }
    }

    pub fn set_crop_aspect(&mut self, aspect: CropAspect) {
        let p = self.crop_plan();
        if let Some(d) = &mut self.crop_draft {
            *d = crop::with_aspect(d, aspect, &p);
        }
    }

    // MARK: Styles and background

    /// The tool whose style the property bar edits: the selected annotation's, else the
    /// current one (Swift `styleTool`).
    pub fn style_tool(&self) -> Tool {
        self.selected_annotation().and_then(|a| Tool::for_kind(&a.kind)).unwrap_or(self.tool)
    }

    /// The style the property bar shows (Swift `activeStyle`).
    pub fn active_style(&self) -> ToolStyle {
        let base = self.style(self.style_tool());
        match self.selected_annotation() {
            Some(a) => style_of(a, &base),
            None => base,
        }
    }

    /// Changes the style the property bar shows: the tool remembers it, and a selected
    /// annotation takes it, one undo step per run of `key` (Swift `editStyle`). While the text
    /// editor is open it only restyles the editor; the annotation is written on commit.
    pub fn edit_style(&mut self, edit: impl FnOnce(&mut ToolStyle), key: &str) {
        let target = self.style_tool();
        let mut s = self.active_style();
        edit(&mut s);
        self.styles.insert(target, s.clone());
        if self.text_session().is_none()
            && let Some(a) = self.selected_annotation().cloned()
        {
            let k = CoalescingKey(format!("style.{key}.{}", a.id));
            self.perform(&EditCommand::Update(restyled(&a, &s)), Some(k));
        }
    }

    /// Changes the background, starting from Swift's defaults when there is none; a run of the
    /// same `key` (a slider drag) is one undo step (Swift `BackgroundPanel.edit`).
    pub fn edit_background(&mut self, edit: impl FnOnce(&mut BackgroundStyle), key: Option<&str>) {
        let mut s = self.document().background.clone().unwrap_or_default();
        edit(&mut s);
        self.perform(&EditCommand::SetBackground(Some(s)), key.map(|k| CoalescingKey(format!("bg.{k}"))));
    }

    // MARK: Text

    /// The open inline text editor.
    pub fn text_session(&self) -> Option<&TextSession> {
        match &self.gesture {
            Gesture::EditingText(t) => Some(t),
            _ => None,
        }
    }

    /// What the canvas's text field edits: the open session's text (a scratch buffer otherwise).
    pub fn text_edit_mut(&mut self) -> &mut TextEdit {
        match &mut self.gesture {
            Gesture::EditingText(t) => &mut t.edit,
            _ => &mut self.scratch,
        }
    }

    /// Opens the inline editor on the topmost text annotation under `at`, or on a new one there
    /// (Swift `beginTextEdit(at:)`).
    pub fn begin_text_edit_at(&mut self, at: Point, screen_scale: f64) {
        let tolerance = 4.0 / screen_scale.max(0.0001);
        let hit = self
            .document()
            .annotations
            .iter()
            .rev()
            .find(|a| matches!(a.kind, AnnotationKind::Text { .. }) && a.hit_test(at, tolerance, &FontText))
            .cloned();
        self.begin_text_edit(hit, at);
    }

    /// Opens the inline editor on `existing`, or a new text at `at` (Swift `beginTextEdit(existing:at:)`).
    pub fn begin_text_edit(&mut self, existing: Option<Annotation>, at: Point) {
        self.commit_text();
        let mut origin = at;
        let mut string = String::new();
        if let Some(e) = &existing
            && let AnnotationKind::Text { origin: o, string: s, .. } = &e.kind
        {
            origin = *o;
            string = s.clone();
            let style = style_of(e, &self.style(Tool::Text));
            self.styles.insert(Tool::Text, style);
            self.select(Some(e.id));
        }
        let mut edit = TextEdit::default();
        edit.text = string;
        let end = edit.text.len();
        edit.set_caret(end);
        edit.focused = true;
        let id = existing.as_ref().map_or_else(new_id, |e| e.id);
        self.gesture = Gesture::EditingText(Box::new(TextSession { id, existing, origin, edit }));
    }

    /// Closes the inline editor (Swift `commitText()`): blank text removes the annotation it
    /// edited (or adds nothing), else the text is added or updated in the Text tool's style.
    pub fn commit_text(&mut self) {
        let Gesture::EditingText(t) = std::mem::replace(&mut self.gesture, Gesture::Idle) else { return };
        let t = *t;
        let style = self.style(Tool::Text);
        let string = t.edit.text.clone();
        if string.trim().is_empty() {
            if let Some(e) = t.existing {
                self.perform(&EditCommand::Remove(e.id), None);
            }
            return;
        }
        let kind = AnnotationKind::Text { origin: t.origin, string, font_size: style.font_size, style: style.text_style };
        match t.existing {
            Some(mut e) => {
                e.kind = kind;
                e.stroke = style.stroke();
                self.perform(&EditCommand::Update(e), None);
            }
            None => self.perform(&EditCommand::Add(Annotation { id: t.id, kind, stroke: style.stroke() }), None),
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
            Gesture::Resizing { current, original, .. } => (Some(current.clone()), Some(original.id)),
            Gesture::EditingText(t) => (None, t.existing.as_ref().map(|e| e.id)),
            _ => (None, None),
        }
    }

    /// The annotation the selection outline and handles go around (Swift `displayedSelection`).
    pub fn displayed_selection(&self) -> Option<Annotation> {
        if self.tool != Tool::Select {
            return None;
        }
        match &self.gesture {
            Gesture::Moving { current, .. } | Gesture::Resizing { current, .. } => Some(current.clone()),
            Gesture::EditingText(_) => None,
            _ => self.selected_annotation().cloned(),
        }
    }

    /// Pointer down at `at` (Swift `mouseDown`), a single click.
    pub fn press(&mut self, at: Point, screen_scale: f64, shift: bool) {
        self.press_clicks(at, screen_scale, shift, 1);
    }

    /// Pointer down, `clicks` the click count (2 = double click). An open text editor commits
    /// first.
    pub fn press_clicks(&mut self, at: Point, screen_scale: f64, shift: bool, clicks: u32) {
        self.commit_text();
        self.screen_scale = screen_scale;
        match self.tool.spec().input {
            InputModel::Select => self.press_select(at, screen_scale, clicks),
            InputModel::Drag | InputModel::Freehand | InputModel::Click | InputModel::Text => {
                self.select(None);
                let input = DragInput { start: at, end: at, points: vec![at], constrain: shift };
                let engaged = self.tool.spec().input == InputModel::Click;
                let mut g = Gesture::Drawing { tool: self.tool, input, engaged, provisional: None };
                self.refresh_provisional(&mut g);
                self.gesture = g;
            }
            InputModel::Crop => {
                if let Some(draft) = self.crop_draft {
                    let (p, m) = self.crop_space(screen_scale);
                    self.gesture = Gesture::Cropping(crop::press(&draft, &p, p.source_to_canvas.apply(at), m));
                }
            }
            InputModel::Inert => {}
        }
    }

    /// The crop plan and screen points per canvas pixel.
    fn crop_space(&self, screen_scale: f64) -> (RenderPlan, f64) {
        let p = self.crop_plan();
        let m = screen_scale / p.scale().max(0.0001);
        (p, m)
    }

    /// The handle of the selected annotation within reach of `at` (Swift `handle(of:at:)`).
    pub fn handle_at(&self, at: Point, screen_scale: f64) -> Option<HandleKind> {
        let a = self.selected_annotation()?;
        let reach = HANDLE_REACH / screen_scale.max(0.0001);
        handles::handles(a).into_iter().find(|h| h.position.distance(at) <= reach).map(|h| h.kind)
    }

    fn press_select(&mut self, at: Point, screen_scale: f64, clicks: u32) {
        if let Some(handle) = self.handle_at(at, screen_scale)
            && let Some(a) = self.selected_annotation().cloned()
        {
            self.gesture = Gesture::Resizing { original: a.clone(), handle, current: a };
            return;
        }
        let tolerance = 6.0 / screen_scale.max(0.0001);
        let Some(id) = self.document().annotation_id_at(at, tolerance, &FontText) else {
            self.select(None);
            return;
        };
        self.select(Some(id));
        let Some(a) = self.selected_annotation().cloned() else { return };
        if clicks >= 2 && matches!(a.kind, AnnotationKind::Text { .. }) {
            self.begin_text_edit(Some(a), at);
            return;
        }
        self.gesture = Gesture::Moving { original: a.clone(), grab: at, current: a, engaged: false };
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
            Gesture::Cropping(d) => {
                if let Some(draft) = self.crop_draft {
                    let (p, m) = self.crop_space(screen_scale);
                    self.crop_draft = Some(crop::drag(&draft, d, &p, p.source_to_canvas.apply(at), m, shift));
                }
            }
            Gesture::Resizing { original, handle, current } => *current = handles::dragging(original, *handle, at, shift),
            Gesture::Idle | Gesture::EditingText(_) => {}
        }
        self.refresh_provisional(&mut g);
        self.gesture = g;
    }

    /// Pointer up (Swift `mouseUp`): commits what the gesture made. A Text-tool click that did not
    /// travel opens the inline editor there.
    pub fn release(&mut self) {
        let screen_scale = self.screen_scale;
        match std::mem::replace(&mut self.gesture, Gesture::Idle) {
            Gesture::Drawing { tool, engaged: false, input, .. } if tool.spec().input == InputModel::Text => {
                self.begin_text_edit_at(input.start, screen_scale);
            }
            Gesture::Drawing { engaged: true, provisional: Some(a), .. } => self.perform(&EditCommand::Add(a), None),
            Gesture::Moving { engaged: true, current, .. } => self.perform(&EditCommand::Update(current), None),
            Gesture::Resizing { current, .. } => self.perform(&EditCommand::Update(current), None),
            g @ Gesture::EditingText(_) => self.gesture = g,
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
