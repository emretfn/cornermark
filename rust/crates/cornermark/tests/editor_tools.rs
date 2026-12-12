//! The editor's drawing tools, handles, text and style (Swift `HarnessEditor` `ChecksTools`,
//! `ChecksSelect`, `ChecksText`, and `EditorModel.editStyle`), driven through the window-free model
//! in source pixels at screen scale 1.

use cornermark::editor::handles::{self, HandleKind};
use cornermark::editor::model::EditorModel;
use cornermark::editor::tools::{PropertyKind, Tool};
use cornermark_core::document::{Annotation, AnnotationKind, ArrowStyle, Document, Rgba, TextStylePreset};
use cornermark_core::geometry::{Point, Rect, Size};

fn model() -> EditorModel {
    EditorModel::new(Document::new("base", Size::new(1000.0, 800.0), 2.0))
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// A press, `steps` moves along the line, and a release.
fn stroke_with(m: &mut EditorModel, from: Point, to: Point, shift: bool, steps: usize) {
    m.press(from, 1.0, shift);
    for i in 1..=steps {
        m.drag(from.lerp(to, i as f64 / steps as f64), 1.0, shift);
    }
    m.release();
}

fn stroke(m: &mut EditorModel, from: Point, to: Point) {
    stroke_with(m, from, to, false, 8);
}

fn click(m: &mut EditorModel, at: Point) {
    m.press(at, 1.0, false);
    m.release();
}

fn last(m: &EditorModel) -> Annotation {
    m.document().annotations.last().cloned().expect("an annotation")
}

fn near(a: Point, b: Point, tol: f64) -> bool {
    a.distance(b) <= tol
}

fn near_rect(a: Rect, b: Rect) -> bool {
    (a.min_x() - b.min_x()).abs() < 1.5
        && (a.min_y() - b.min_y()).abs() < 1.5
        && (a.width() - b.width()).abs() < 1.5
        && (a.height() - b.height()).abs() < 1.5
}

fn rect_of(a: &Annotation) -> Rect {
    handles::resizable_rect(a).expect("a rect-shaped annotation")
}

#[test]
fn every_drawing_tool_stores_its_geometry_in_source_pixels() {
    let mut m = model();
    let (a, b) = (p(140.0, 120.0), p(420.0, 300.0));
    let want = Rect::new(140.0, 120.0, 280.0, 180.0);
    for (key, shift) in [('l', false), ('r', false), ('r', true), ('o', false), ('o', true)] {
        m.set_tool(Tool::for_key(key, shift).unwrap());
        stroke(&mut m, a, b);
    }
    let kinds: Vec<AnnotationKind> = m.document().annotations.iter().map(|x| x.kind.clone()).collect();
    assert_eq!(kinds[0], AnnotationKind::Line { from: a, to: b });
    assert_eq!(kinds[1], AnnotationKind::Rect { rect: want, filled: false, corner_radius: 0.0 });
    assert_eq!(kinds[2], AnnotationKind::Rect { rect: want, filled: true, corner_radius: 0.0 }, "Shift+R: filled");
    assert_eq!(kinds[3], AnnotationKind::Ellipse { rect: want, filled: false });
    assert_eq!(kinds[4], AnnotationKind::Ellipse { rect: want, filled: true }, "Shift+O: filled");

    for tool in [Tool::Pencil, Tool::Highlighter] {
        m.set_tool(tool);
        stroke_with(&mut m, a, b, false, 12);
        let pts = match &last(&m).kind {
            AnnotationKind::Pencil { points } | AnnotationKind::Highlighter { points } => points.clone(),
            other => panic!("{other:?}"),
        };
        assert!(pts.len() >= 8 && near(pts[0], a, 0.01) && near(*pts.last().unwrap(), b, 0.01), "{tool:?}: {} points", pts.len());
    }
    let h = last(&m);
    assert_eq!(h.stroke.color, Rgba::from_hex(0xF7D117, 1.0), "the highlighter is yellow");
    assert_eq!(h.stroke.width, 24.0);
}

#[test]
fn shift_squares_a_rect() {
    let mut m = model();
    m.set_tool(Tool::Rect);
    stroke_with(&mut m, p(100.0, 100.0), p(280.0, 160.0), true, 8);
    let r = rect_of(&last(&m));
    assert_eq!((r.width(), r.height()), (180.0, 180.0));
}

#[test]
fn counters_land_at_the_click_and_take_the_smallest_free_number() {
    let mut m = model();
    m.set_tool(Tool::Counter);
    for x in [200.0, 300.0, 400.0] {
        click(&mut m, p(x, 200.0));
    }
    let numbers = |m: &EditorModel| -> Vec<i64> {
        m.document()
            .annotations
            .iter()
            .filter_map(|a| if let AnnotationKind::Counter { number, .. } = a.kind { Some(number) } else { None })
            .collect()
    };
    assert_eq!(numbers(&m), vec![1, 2, 3]);
    match last(&m).kind {
        AnnotationKind::Counter { center, radius, .. } => {
            assert_eq!(center, p(400.0, 200.0));
            assert_eq!(radius, 15.0, "max(8, width 6 × 2.5)");
        }
        other => panic!("{other:?}"),
    }
    let second = m.document().annotations[1].id;
    m.perform(&cornermark_core::document::EditCommand::Remove(second), None);
    click(&mut m, p(500.0, 200.0));
    assert_eq!(numbers(&m), vec![1, 3, 2], "the next counter reuses the free number 2");
}

#[test]
fn rect_handles_resize_by_corner_and_edge_and_flip_past_the_opposite_edge() {
    let mut m = model();
    m.set_tool(Tool::Rect);
    stroke(&mut m, p(200.0, 150.0), p(500.0, 350.0));
    let id = last(&m).id;
    m.set_tool(Tool::Select);
    click(&mut m, p(275.0, 150.0));
    assert_eq!(m.selection(), Some(id), "a click on the outline selects it");
    assert_eq!(handles::handles(&last(&m)).len(), 8, "four corners and four edges");

    let r1 = rect_of(&last(&m));
    stroke(&mut m, p(r1.max_x(), r1.max_y()), p(r1.max_x() + 40.0, r1.max_y() + 40.0));
    let r2 = rect_of(&last(&m));
    assert!(near_rect(r2, Rect::new(200.0, 150.0, 340.0, 240.0)), "corner: {r2:?}");

    stroke(&mut m, p(r2.min_x(), r2.mid_y()), p(r2.min_x() + 30.0, r2.mid_y() + 90.0));
    let r3 = rect_of(&last(&m));
    assert!(near_rect(r3, Rect::new(230.0, 150.0, 310.0, 240.0)), "edge resizes one axis: {r3:?}");

    let depth_before = m.can_undo();
    stroke(&mut m, p(r3.min_x(), r3.min_y()), p(r3.max_x() + 60.0, r3.max_y() + 30.0));
    let r4 = rect_of(&last(&m));
    assert!(r4.width() > 0.0 && (r4.min_x() - r3.max_x()).abs() < 1.5 && (r4.width() - 60.0).abs() < 1.5, "flipped: {r4:?}");
    assert!(depth_before);
    m.undo();
    assert!(near_rect(rect_of(&last(&m)), r3), "a resize is one undo step");
}

#[test]
fn a_resize_previews_in_place_of_the_committed_annotation() {
    let mut m = model();
    m.set_tool(Tool::Ellipse);
    stroke(&mut m, p(100.0, 100.0), p(200.0, 200.0));
    let id = last(&m).id;
    m.set_tool(Tool::Select);
    click(&mut m, p(150.0, 100.0));
    m.press(p(200.0, 200.0), 1.0, false);
    m.drag(p(260.0, 230.0), 1.0, false);
    let (live, hidden) = m.live();
    assert_eq!(hidden, Some(id));
    assert!(near_rect(rect_of(&live.unwrap()), Rect::new(100.0, 100.0, 160.0, 130.0)));
    assert!(near_rect(rect_of(&m.displayed_selection().unwrap()), Rect::new(100.0, 100.0, 160.0, 130.0)), "the outline follows");
    m.release();
}

#[test]
fn shift_keeps_a_corner_resize_in_proportion() {
    let mut m = model();
    m.set_tool(Tool::Rect);
    stroke(&mut m, p(100.0, 100.0), p(300.0, 200.0));
    m.set_tool(Tool::Select);
    click(&mut m, p(200.0, 100.0));
    stroke_with(&mut m, p(300.0, 200.0), p(500.0, 230.0), true, 4);
    let r = rect_of(&last(&m));
    assert!(near_rect(r, Rect::new(100.0, 100.0, 400.0, 200.0)), "{r:?}");
}

#[test]
fn arrow_handles_move_one_end_and_bend_a_curved_arrow() {
    let mut m = model();
    m.set_tool(Tool::Arrow);
    stroke(&mut m, p(200.0, 600.0), p(500.0, 600.0));
    let id = last(&m).id;
    m.set_tool(Tool::Select);
    click(&mut m, p(350.0, 600.0));
    assert_eq!(m.style_tool(), Tool::Arrow, "the property bar edits the selected arrow");
    m.edit_style(|s| s.arrow_style = ArrowStyle::Curved, "arrowStyle");
    m.end_coalescing();
    assert!(matches!(last(&m).kind, AnnotationKind::Arrow { style: ArrowStyle::Curved, .. }), "the style control restyles it");
    assert_eq!(m.style(Tool::Arrow).arrow_style, ArrowStyle::Curved, "and the tool remembers it");

    // The default bend: a quarter of the length off the middle.
    stroke(&mut m, p(350.0, 675.0), p(350.0, 700.0));
    match last(&m).kind {
        AnnotationKind::Arrow { control: Some(c), .. } => assert!(near(c, p(350.0, 700.0), 1.5), "{c:?}"),
        other => panic!("{other:?}"),
    }
    stroke(&mut m, p(500.0, 600.0), p(560.0, 560.0));
    match last(&m).kind {
        AnnotationKind::Arrow { from, to, .. } => {
            assert!(near(to, p(560.0, 560.0), 1.5) && near(from, p(200.0, 600.0), 0.01), "{from:?} {to:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(last(&m).id, id);
}

#[test]
fn shift_snaps_a_dragged_line_end_to_45_degrees() {
    let mut m = model();
    m.set_tool(Tool::Line);
    stroke(&mut m, p(700.0, 650.0), p(900.0, 650.0));
    m.set_tool(Tool::Select);
    click(&mut m, p(800.0, 650.0));
    stroke_with(&mut m, p(900.0, 650.0), p(880.0, 745.0), true, 4);
    match last(&m).kind {
        AnnotationKind::Line { from, to } => {
            let angle = (to.y - from.y).atan2(to.x - from.x).to_degrees();
            assert!((angle - 45.0).abs() < 0.5, "{angle}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_counter_handle_sets_its_size() {
    let mut m = model();
    m.set_tool(Tool::Counter);
    click(&mut m, p(300.0, 300.0));
    m.set_tool(Tool::Select);
    click(&mut m, p(300.0, 300.0));
    assert_eq!(handles::handles(&last(&m))[0].kind, HandleKind::Radius);
    stroke(&mut m, p(315.0, 300.0), p(340.0, 300.0));
    assert!(matches!(last(&m).kind, AnnotationKind::Counter { radius, .. } if (radius - 40.0).abs() < 0.01));
}

#[test]
fn the_text_tool_opens_an_editor_that_commits_on_escape() {
    let mut m = model();
    m.set_tool(Tool::Text);
    click(&mut m, p(300.0, 300.0));
    let session = m.text_session().expect("a click opens the inline editor");
    assert_eq!(session.origin, p(300.0, 300.0));
    assert!(session.edit.focused, "the editor takes the keys");
    m.text_edit_mut().text = "Hello".into();
    m.escape();
    assert!(m.text_session().is_none());
    let t = last(&m);
    match &t.kind {
        AnnotationKind::Text { origin, string, font_size, style } => {
            assert_eq!((*origin, string.as_str(), *font_size, *style), (p(300.0, 300.0), "Hello", 32.0, TextStylePreset::Bold));
        }
        other => panic!("{other:?}"),
    }
    let id = t.id;

    // Double click with Select reopens it with its text; the edit updates the same annotation.
    m.set_tool(Tool::Select);
    m.press_clicks(p(315.0, 310.0), 1.0, false, 1);
    m.release();
    m.press_clicks(p(315.0, 310.0), 1.0, false, 2);
    m.release();
    assert_eq!(m.text_session().map(|s| s.edit.text.as_str()), Some("Hello"), "double click reopens it");
    assert_eq!(m.live().1, Some(id), "the committed text hides while it is edited");
    m.text_edit_mut().text = "Hello World".into();
    m.commit_text();
    assert_eq!(m.document().annotations.len(), 1);
    assert!(matches!(&last(&m).kind, AnnotationKind::Text { string, .. } if string == "Hello World") && last(&m).id == id);
    m.undo();
    assert!(matches!(&last(&m).kind, AnnotationKind::Text { string, .. } if string == "Hello"), "undo restores the previous text");
}

#[test]
fn an_empty_editor_adds_nothing_and_emptying_a_text_removes_it() {
    let mut m = model();
    m.set_tool(Tool::Text);
    click(&mut m, p(700.0, 500.0));
    m.escape();
    assert!(m.document().annotations.is_empty(), "committing an empty editor adds nothing");

    click(&mut m, p(700.0, 500.0));
    m.text_edit_mut().text = "Gone".into();
    m.escape();
    click(&mut m, p(705.0, 510.0));
    assert_eq!(m.text_session().map(|s| s.edit.text.as_str()), Some("Gone"), "a Text click on a text edits it");
    m.text_edit_mut().text = "  ".into();
    m.escape();
    assert!(m.document().annotations.is_empty());
}

#[test]
fn switching_tool_commits_the_open_editor_with_the_chosen_look() {
    let mut m = model();
    m.set_tool(Tool::Text);
    click(&mut m, p(700.0, 500.0));
    m.text_edit_mut().text = "Styled".into();
    m.edit_style(|s| s.text_style = TextStylePreset::Pill, "textStyle");
    assert!(m.document().annotations.is_empty(), "a style edit while typing only restyles the editor");
    m.set_tool(Tool::Select);
    assert!(matches!(&last(&m).kind, AnnotationKind::Text { string, style: TextStylePreset::Pill, .. } if string == "Styled"));
}

#[test]
fn style_edits_apply_to_the_selection_as_one_undo_step_per_control() {
    let mut m = model();
    m.set_tool(Tool::Rect);
    stroke(&mut m, p(100.0, 100.0), p(300.0, 200.0));
    let original = last(&m);
    m.set_tool(Tool::Select);
    click(&mut m, p(200.0, 100.0));
    assert_eq!(m.active_style().width, 5.0);
    for w in [8.0, 12.0, 20.0] {
        m.edit_style(|s| s.width = w, "width");
    }
    assert_eq!(last(&m).stroke.width, 20.0);
    m.edit_style(|s| s.color = Rgba::from_hex(0x1E88F0, 1.0), "color");
    assert_eq!(last(&m).stroke.color, Rgba::from_hex(0x1E88F0, 1.0));
    m.undo();
    assert_eq!(last(&m).stroke.color, original.stroke.color, "colour undone alone");
    assert_eq!(last(&m).stroke.width, 20.0);
    m.undo();
    assert_eq!(last(&m), original, "a run of width edits is one step");

    // Without a selection the edit is remembered for the tool only.
    m.select(None);
    m.set_tool(Tool::Pencil);
    m.edit_style(|s| s.width = 9.0, "width");
    assert_eq!(m.style(Tool::Pencil).width, 9.0);
    assert_eq!(m.document().annotations.len(), 1);
}

#[test]
fn a_counter_reports_and_takes_its_size_through_width() {
    let mut m = model();
    m.set_tool(Tool::Counter);
    click(&mut m, p(300.0, 300.0));
    m.set_tool(Tool::Select);
    click(&mut m, p(300.0, 300.0));
    assert_eq!(m.active_style().width, 6.0, "radius 15 / 2.5");
    m.edit_style(|s| s.width = 10.0, "width");
    assert!(matches!(last(&m).kind, AnnotationKind::Counter { radius, .. } if radius == 25.0));
}

#[test]
fn tools_list_swift_property_controls() {
    use PropertyKind::*;
    assert_eq!(Tool::Arrow.spec().properties, &[Color, Width, ArrowStyle]);
    assert_eq!(Tool::Text.spec().properties, &[Color, TextStyle, FontSize]);
    assert_eq!(Tool::FilledRect.spec().properties, &[Color]);
    assert_eq!(Tool::Counter.spec().properties, &[Color, Width]);
    assert!(Tool::Select.spec().properties.is_empty());
}
