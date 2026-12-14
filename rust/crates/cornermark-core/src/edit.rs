//! The document reducer and undo over whole values (Swift `EditCommand.swift`).

use crate::document::{Document, EditCommand};

impl Document {
    /// The reducer. Pure; commands that cannot apply (unknown id, degenerate crop, non-finite scale) return the
    /// document unchanged so history never records them.
    pub fn applying(&self, command: &EditCommand) -> Document {
        let mut doc = self.clone();
        match command {
            EditCommand::Add(annotation) => match doc.annotations.iter().position(|a| a.id == annotation.id) {
                Some(i) => doc.annotations[i] = annotation.clone(),
                None => doc.annotations.push(annotation.clone()),
            },
            EditCommand::Update(annotation) => {
                let Some(i) = doc.annotations.iter().position(|a| a.id == annotation.id) else { return self.clone() };
                doc.annotations[i] = annotation.clone();
            }
            EditCommand::Remove(id) => doc.annotations.retain(|a| a.id != *id),
            EditCommand::Reorder(id, to_index) => {
                let Some(from) = doc.annotations.iter().position(|a| a.id == *id) else { return self.clone() };
                let item = doc.annotations.remove(from);
                let to = (*to_index).max(0).min(doc.annotations.len() as i64) as usize;
                doc.annotations.insert(to, item);
            }
            EditCommand::SetCrop(None) => doc.crop = None,
            EditCommand::SetCrop(Some(rect)) => {
                if !(rect.origin.x.is_finite() && rect.origin.y.is_finite() && rect.size.width.is_finite() && rect.size.height.is_finite())
                {
                    return self.clone();
                }
                let bounds = self.source_bounds();
                let clamped = rect.integral_clamped(&bounds);
                if clamped.is_null() || clamped.width() < 1.0 || clamped.height() < 1.0 {
                    return self.clone();
                }
                doc.crop = if clamped == bounds { None } else { Some(clamped) };
            }
            // Geometry is "flips first, then clockwise turns". An on-screen mirror of the current result is
            // F·R(q)·F0 = R(-q)·F·F0, so a flip also negates the turn count.
            EditCommand::RotateClockwise => doc.geometry.quarter_turns = (doc.geometry.quarter_turns + 1) & 3,
            EditCommand::FlipHorizontal => {
                doc.geometry.flip_h = !doc.geometry.flip_h;
                doc.geometry.quarter_turns = (4 - doc.geometry.quarter_turns) & 3;
            }
            EditCommand::FlipVertical => {
                doc.geometry.flip_v = !doc.geometry.flip_v;
                doc.geometry.quarter_turns = (4 - doc.geometry.quarter_turns) & 3;
            }
            EditCommand::SetOutputScale(scale) => {
                if !(scale.is_finite() && *scale > 0.0) {
                    return self.clone();
                }
                doc.output_scale = scale.max(Document::OUTPUT_SCALE_RANGE.0).min(Document::OUTPUT_SCALE_RANGE.1);
            }
            EditCommand::SetBackground(style) => doc.background = style.clone(),
        }
        doc
    }

    /// The export scale a document may have, inclusive.
    pub const OUTPUT_SCALE_RANGE: (f64, f64) = (0.05, 8.0);
}

/// Groups consecutive commands into one undo step, e.g. every tick of a slider drag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CoalescingKey(pub String);

impl From<&str> for CoalescingKey {
    fn from(s: &str) -> CoalescingKey {
        CoalescingKey(s.to_owned())
    }
}

pub type EditHistory = UndoHistory<Document>;

impl UndoHistory<Document> {
    pub fn apply(&mut self, command: &EditCommand, coalescing: Option<CoalescingKey>) {
        let next = self.present.applying(command);
        self.record(next, coalescing);
    }
}

/// Undo and redo over whole values: each step keeps the value as it was.
#[derive(Clone, Debug)]
pub struct UndoHistory<V> {
    past: Vec<V>,
    present: V,
    future: Vec<V>,
    limit: usize,
    open_group: Option<CoalescingKey>,
}

impl<V: Clone + PartialEq> UndoHistory<V> {
    pub const DEFAULT_LIMIT: usize = 200;

    pub fn new(value: V) -> UndoHistory<V> {
        UndoHistory::with_limit(value, Self::DEFAULT_LIMIT)
    }

    pub fn with_limit(value: V, limit: usize) -> UndoHistory<V> {
        UndoHistory { past: vec![], present: value, future: vec![], limit: limit.max(1), open_group: None }
    }

    pub fn past(&self) -> &[V] {
        &self.past
    }
    pub fn present(&self) -> &V {
        &self.present
    }
    pub fn future(&self) -> &[V] {
        &self.future
    }
    pub fn limit(&self) -> usize {
        self.limit
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// With a `coalescing` key equal to the previous step's key, the value folds into the open undo step instead of
    /// starting a new one. Any other step, undo or redo closes the group.
    pub fn record(&mut self, next: V, coalescing: Option<CoalescingKey>) {
        if next == self.present {
            return;
        }
        if coalescing.is_some() && coalescing == self.open_group && !self.past.is_empty() {
            self.present = next;
            if self.past.last() == Some(&self.present) {
                self.past.pop();
                self.open_group = None;
            }
            return;
        }
        self.past.push(std::mem::replace(&mut self.present, next));
        if self.past.len() > self.limit {
            let excess = self.past.len() - self.limit;
            self.past.drain(..excess);
        }
        self.future.clear();
        self.open_group = coalescing;
    }

    pub fn end_coalescing(&mut self) {
        self.open_group = None;
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.present, previous));
        self.open_group = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.future.pop() else { return false };
        self.past.push(std::mem::replace(&mut self.present, next));
        self.open_group = None;
        true
    }
}
