//! The image editor's model (Swift `EditorModel`, `CanvasView+Mouse`, `ToolRegistry`): pointer
//! gestures in source pixels turn into edit commands, and undo and redo follow `EditCommand`
//! semantics.

use cornermark::editor::model::EditorModel;
use cornermark::editor::tools::Tool;
use cornermark_core::document::{AnnotationKind, ArrowStyle, Document, Rgba};
use cornermark_core::geometry::{Point, Size};

fn model(w: f64, h: f64) -> EditorModel {
    EditorModel::new(Document::new("base", Size::new(w, h), 2.0))
}

/// A press-drag-release at screen scale 1 (one screen point per source pixel).
fn stroke(m: &mut EditorModel, from: Point, to: Point, shift: bool) {
    m.press(from, 1.0, shift);
    let mid = from.lerp(to, 0.5);
    m.drag(mid, 1.0, shift);
    m.drag(to, 1.0, shift);
    m.release();
}

fn arrows(m: &EditorModel) -> Vec<(Point, Point, ArrowStyle)> {
    m.document()
        .annotations
        .iter()
        .filter_map(|a| match &a.kind {
            AnnotationKind::Arrow { from, to, style, .. } => Some((*from, *to, *style)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_editor_opens_on_the_select_tool_with_swift_tool_styles() {
    let m = model(800.0, 600.0);
    assert_eq!(m.tool(), Tool::Select);
    let arrow = m.style(Tool::Arrow);
    assert_eq!(arrow.color, Rgba::from_hex(0xE5303A, 1.0), "Palette.red");
    assert_eq!(arrow.width, 6.0);
    assert_eq!(arrow.arrow_style, ArrowStyle::Classic);
    // Swift scales widths for big captures: round(max side / 1400), at least 1.
    assert_eq!(model(2900.0, 1600.0).style(Tool::Arrow).width, 12.0);
    assert_eq!(model(1000.0, 800.0).style(Tool::Pencil).width, 4.0);
}

#[test]
fn dragging_with_the_arrow_tool_adds_one_arrow_with_the_tool_style() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    let before = m.revision();
    stroke(&mut m, Point::new(20.0, 150.0), Point::new(200.0, 40.0), false);
    assert_eq!(arrows(&m), vec![(Point::new(20.0, 150.0), Point::new(200.0, 40.0), ArrowStyle::Classic)]);
    let a = &m.document().annotations[0];
    assert_eq!(a.stroke.width, 6.0);
    assert_eq!(a.stroke.color, Rgba::from_hex(0xE5303A, 1.0));
    assert!(m.revision() > before);
    assert!(m.live().0.is_none(), "nothing is left in flight after release");
}

#[test]
fn the_live_arrow_follows_the_pointer_before_it_is_committed() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    m.press(Point::new(10.0, 10.0), 1.0, false);
    assert!(m.live().0.is_none(), "not engaged before the pointer moves");
    m.drag(Point::new(100.0, 50.0), 1.0, false);
    let (live, hidden) = m.live();
    assert!(hidden.is_none());
    match live.map(|a| a.kind) {
        Some(AnnotationKind::Arrow { to, .. }) => assert_eq!(to, Point::new(100.0, 50.0)),
        other => panic!("expected a live arrow, got {other:?}"),
    }
    assert!(m.document().annotations.is_empty(), "the document changes on release only");
}

#[test]
fn a_click_without_travel_adds_nothing() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    m.press(Point::new(50.0, 50.0), 1.0, false);
    m.drag(Point::new(51.0, 51.0), 1.0, false);
    m.release();
    assert!(m.document().annotations.is_empty(), "under the 3 pt drag threshold");
    // At 4× magnification the same source distance is 5.6 screen points: a drag.
    m.press(Point::new(50.0, 50.0), 4.0, false);
    m.drag(Point::new(51.0, 51.0), 4.0, false);
    m.release();
    assert_eq!(m.document().annotations.len(), 1);
}

#[test]
fn shift_snaps_the_arrow_to_45_degrees() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    stroke(&mut m, Point::new(0.0, 0.0), Point::new(100.0, 10.0), true);
    let (_, to, _) = arrows(&m)[0];
    assert!((to.y).abs() < 1e-9 && (to.x - 100.498_756).abs() < 1e-3, "snapped onto the x axis: {to:?}");
}

#[test]
fn undo_and_redo_follow_edit_commands() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    stroke(&mut m, Point::new(10.0, 10.0), Point::new(100.0, 100.0), false);
    stroke(&mut m, Point::new(200.0, 10.0), Point::new(300.0, 100.0), false);
    assert_eq!(m.document().annotations.len(), 2);
    assert!(m.can_undo() && !m.can_redo());
    assert!(m.undo());
    assert_eq!(arrows(&m).len(), 1);
    assert_eq!(arrows(&m)[0].0, Point::new(10.0, 10.0), "the last arrow goes first");
    assert!(m.can_redo());
    assert!(m.redo());
    assert_eq!(arrows(&m).len(), 2);
    assert!(m.undo() && m.undo());
    assert!(!m.undo(), "nothing left to undo");
    assert!(m.document().annotations.is_empty());
    // A new edit after undo drops the redo steps.
    stroke(&mut m, Point::new(5.0, 5.0), Point::new(50.0, 5.0), false);
    assert!(!m.can_redo());
}

#[test]
fn select_moves_an_arrow_in_one_undo_step_and_delete_removes_it() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    stroke(&mut m, Point::new(10.0, 100.0), Point::new(200.0, 100.0), false);
    m.set_tool(Tool::Select);
    m.press(Point::new(100.0, 101.0), 1.0, false);
    assert!(m.selection().is_some(), "a click on the shaft selects it");
    m.drag(Point::new(110.0, 121.0), 1.0, false);
    let (live, hidden) = m.live();
    assert_eq!(hidden, m.selection());
    assert!(live.is_some());
    m.drag(Point::new(120.0, 141.0), 1.0, false);
    m.release();
    assert_eq!(arrows(&m)[0].0, Point::new(30.0, 140.0));
    assert!(m.undo());
    assert_eq!(arrows(&m)[0].0, Point::new(10.0, 100.0), "the whole move is one step");
    assert!(m.redo());
    m.delete_selection();
    assert!(m.document().annotations.is_empty());
    assert!(m.selection().is_none());
}

#[test]
fn clicking_empty_canvas_or_escape_clears_the_selection() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    stroke(&mut m, Point::new(10.0, 100.0), Point::new(200.0, 100.0), false);
    m.set_tool(Tool::Select);
    m.press(Point::new(100.0, 100.0), 1.0, false);
    m.release();
    assert!(m.selection().is_some());
    m.escape();
    assert!(m.selection().is_none());
    m.press(Point::new(100.0, 100.0), 1.0, false);
    m.release();
    m.press(Point::new(300.0, 250.0), 1.0, false);
    m.release();
    assert!(m.selection().is_none());
}

#[test]
fn undo_cancels_a_gesture_in_flight() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Arrow);
    stroke(&mut m, Point::new(10.0, 10.0), Point::new(100.0, 100.0), false);
    m.press(Point::new(200.0, 10.0), 1.0, false);
    m.drag(Point::new(300.0, 100.0), 1.0, false);
    m.undo();
    m.release();
    assert!(m.document().annotations.is_empty(), "the drawn arrow was dropped, the earlier one undone");
}

#[test]
fn tool_keys_follow_swift_and_only_ported_tools_answer() {
    assert_eq!(Tool::for_key('a', false), Some(Tool::Arrow));
    assert_eq!(Tool::for_key('v', false), Some(Tool::Select));
    assert_eq!(Tool::for_key('r', true), Some(Tool::FilledRect), "Shift picks the filled variant");
    assert_eq!(Tool::for_key('r', false), Some(Tool::Rect));
    assert_eq!(Tool::for_key('q', false), None);
    assert!(Tool::Arrow.available() && Tool::Select.available());
    assert!(Tool::Text.available() && Tool::Highlighter.available(), "E2 brings shapes, text, counter, pencil, highlighter");
    assert!(!Tool::Blur.available() && !Tool::Crop.available(), "E3 brings redactions, crop and backgrounds");
}
