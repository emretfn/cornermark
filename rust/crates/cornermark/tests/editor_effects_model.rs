//! The editor model's pixel effects, crop and background (Swift `EditorModel`,
//! `CanvasView+Crop`, `EditorWindowController+Actions`, `BackgroundPanel.edit`): gestures in
//! source pixels at screen scale 1, as `editor_model.rs` drives the arrow.

use cornermark::editor::crop::CropAspect;
use cornermark::editor::model::{EditorModel, Gesture};
use cornermark::editor::tools::Tool;
use cornermark_core::document::{AnnotationKind, BackgroundFill, BlurMode, Document};
use cornermark_core::geometry::{Point, Rect, Size};

fn model(w: f64, h: f64) -> EditorModel {
    EditorModel::new(Document::new("base", Size::new(w, h), 2.0))
}

fn stroke(m: &mut EditorModel, from: Point, to: Point, shift: bool) {
    m.press(from, 1.0, shift);
    m.drag(from.lerp(to, 0.5), 1.0, shift);
    m.drag(to, 1.0, shift);
    m.release();
}

#[test]
fn blur_and_pixelate_drags_add_redactions_with_the_tool_style() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Blur);
    stroke(&mut m, Point::new(10.0, 20.0), Point::new(110.0, 80.0), false);
    m.set_tool(Tool::Pixelate);
    stroke(&mut m, Point::new(200.0, 200.0), Point::new(150.0, 150.0), true);
    let kinds: Vec<_> = m.document().annotations.iter().map(|a| a.kind.clone()).collect();
    assert_eq!(kinds[0], AnnotationKind::Blur { rect: Rect::new(10.0, 20.0, 100.0, 60.0), mode: BlurMode::Smooth });
    match &kinds[1] {
        AnnotationKind::Pixelate { rect, block_size, seed } => {
            assert_eq!(*rect, Rect::new(150.0, 150.0, 50.0, 50.0), "drawn backwards, shift squares it");
            assert_eq!(*block_size, 12, "Swift's base block");
            assert_ne!(*seed, 0);
        }
        other => panic!("{other:?}"),
    }
    m.set_tool(Tool::Spotlight);
    stroke(&mut m, Point::new(0.0, 0.0), Point::new(40.0, 40.0), false);
    assert!(matches!(m.document().annotations[2].kind, AnnotationKind::Spotlight { .. }));
}

#[test]
fn the_property_bar_style_retargets_a_selected_redaction_in_one_undo_step() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Blur);
    m.edit_style(|s| s.blur_mode = BlurMode::Secure, "blurMode");
    stroke(&mut m, Point::new(10.0, 10.0), Point::new(100.0, 100.0), false);
    assert!(matches!(m.document().annotations[0].kind, AnnotationKind::Blur { mode: BlurMode::Secure, .. }), "the tool remembers Secure");

    m.set_tool(Tool::Pixelate);
    stroke(&mut m, Point::new(200.0, 10.0), Point::new(300.0, 100.0), false);
    m.set_tool(Tool::Select);
    m.press(Point::new(250.0, 50.0), 1.0, false);
    m.release();
    assert_eq!(m.style_tool(), Tool::Pixelate, "the selection's tool");
    assert_eq!(m.active_style().pixel_block, 12);
    m.edit_style(|s| s.pixel_block = 20, "pixelBlock");
    m.edit_style(|s| s.pixel_block = 30, "pixelBlock");
    assert!(matches!(m.document().annotations[1].kind, AnnotationKind::Pixelate { block_size: 30, .. }));
    m.undo();
    assert!(matches!(m.document().annotations[1].kind, AnnotationKind::Pixelate { block_size: 12, .. }), "a slider drag is one step");
}

#[test]
fn crop_handles_shape_the_draft_and_apply_writes_it() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Crop);
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(0.0, 0.0, 400.0, 300.0), "the whole picture to start");
    // The top-left handle, dragged in.
    m.press(Point::new(2.0, 3.0), 1.0, false);
    assert!(matches!(m.gesture(), Gesture::Cropping(_)));
    m.drag(Point::new(60.0, 40.0), 1.0, false);
    m.drag(Point::new(100.0, 50.0), 1.0, false);
    m.release();
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(100.0, 50.0, 300.0, 250.0));
    assert_eq!(m.document().crop, None, "the draft is not the document");

    // A drag inside moves the box; it snaps flush to the right edge within 8 points.
    m.press(Point::new(200.0, 150.0), 1.0, false);
    m.drag(Point::new(195.0, 150.0), 1.0, false);
    m.release();
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(100.0, 50.0, 300.0, 250.0), "snapped back to the right edge");

    m.return_key();
    assert_eq!(m.document().crop, Some(Rect::new(100.0, 50.0, 300.0, 250.0)));
    assert_eq!(m.tool(), Tool::Select);
    m.undo();
    assert_eq!(m.document().crop, None);
}

#[test]
fn a_press_outside_the_box_draws_a_fresh_one_and_shift_keeps_it_square() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Crop);
    m.set_crop_aspect(CropAspect::Square);
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(50.0, 0.0, 300.0, 300.0), "1:1 shrinks around the centre");
    m.set_crop_aspect(CropAspect::Free);
    m.press(Point::new(20.0, 120.0), 1.0, false);
    m.drag(Point::new(140.0, 170.0), 1.0, true);
    m.release();
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(20.0, 120.0, 120.0, 120.0));
    m.reset_crop();
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(0.0, 0.0, 400.0, 300.0));
}

#[test]
fn escape_leaves_the_crop_as_it_was_and_reopening_shows_the_whole_picture() {
    let mut m = model(400.0, 300.0);
    m.set_tool(Tool::Crop);
    m.press(Point::new(399.0, 299.0), 1.0, false);
    m.drag(Point::new(300.0, 200.0), 1.0, false);
    m.escape();
    assert!(matches!(m.gesture(), Gesture::Idle), "the first Esc drops the drag");
    assert_eq!(m.tool(), Tool::Crop);
    m.escape();
    assert_eq!(m.tool(), Tool::Select, "the second leaves the tool");
    assert_eq!(m.document().crop, None);

    m.perform(&cornermark_core::document::EditCommand::SetCrop(Some(Rect::new(10.0, 10.0, 100.0, 100.0))), None);
    m.set_tool(Tool::Crop);
    assert_eq!(m.crop_draft().unwrap().rect, Rect::new(10.0, 10.0, 100.0, 100.0), "the crop in place is the draft");
    let shown = m.display_document();
    assert_eq!((shown.crop, shown.output_scale), (None, 1.0), "the canvas shows the whole picture");
    assert_eq!(m.display_document().background, None);
    m.set_tool(Tool::Select);
    assert_eq!(m.display_document().crop, Some(Rect::new(10.0, 10.0, 100.0, 100.0)));
}

#[test]
fn background_edits_start_from_swift_defaults_and_a_slider_run_is_one_step() {
    let mut m = model(400.0, 300.0);
    m.edit_background(|b| b.fill = BackgroundFill::Builtin { index: 4 }, None);
    let bg = m.document().background.clone().unwrap();
    assert_eq!((bg.padding, bg.corner_radius, bg.shadow), (64.0, 12.0, true));
    m.edit_background(|b| b.padding = 80.0, Some("padding"));
    m.edit_background(|b| b.padding = 120.0, Some("padding"));
    m.undo();
    assert_eq!(m.document().background.as_ref().unwrap().padding, 64.0);
    m.undo();
    assert_eq!(m.document().background, None);
}
