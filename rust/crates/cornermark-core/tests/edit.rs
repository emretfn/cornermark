//! `Tests/CornermarkCoreTests/EditTests.swift`, ported. `testFlipsMirrorTheCurrentOnScreenResultEvenAfterRotating`
//! renders pixels, so it moves with the renderer (render tickets); the rest is the reducer and the undo history.

use cornermark_core::document::*;
use cornermark_core::edit::{CoalescingKey, EditHistory};
use cornermark_core::geometry::{Point, Rect, Size};

fn base() -> Document {
    Document::new("b", Size::new(100.0, 80.0), 2.0)
}

fn mark(n: i64) -> Annotation {
    let c = n as f64;
    Annotation {
        id: Uuid(n as u128),
        kind: AnnotationKind::Counter { center: Point::new(c, c), number: n, radius: 5.0 },
        stroke: Stroke { color: Rgba::opaque(0.9, 0.1, 0.1), width: 4.0 },
    }
}

fn ids(doc: &Document) -> Vec<Uuid> {
    doc.annotations.iter().map(|a| a.id).collect()
}

fn key(s: &str) -> Option<CoalescingKey> {
    Some(CoalescingKey::from(s))
}

#[test]
fn add_update_remove_reorder() {
    let mut doc = base();
    let (a, b, c) = (mark(1), mark(2), mark(3));
    for x in [&a, &b, &c] {
        doc = doc.applying(&EditCommand::Add(x.clone()));
    }
    assert_eq!(ids(&doc), [a.id, b.id, c.id]);

    let mut moved = a.clone();
    moved.kind = AnnotationKind::Counter { center: Point::new(50.0, 50.0), number: 1, radius: 5.0 };
    doc = doc.applying(&EditCommand::Update(moved.clone()));
    assert_eq!(doc.annotations[0].kind, moved.kind);
    assert_eq!(doc.applying(&EditCommand::Update(mark(9))), doc, "updating an unknown id changes nothing");

    doc = doc.applying(&EditCommand::Reorder(a.id, 2));
    assert_eq!(ids(&doc), [b.id, c.id, a.id]);
    doc = doc.applying(&EditCommand::Reorder(a.id, 99));
    assert_eq!(ids(&doc), [b.id, c.id, a.id]);
    doc = doc.applying(&EditCommand::Reorder(a.id, -5));
    assert_eq!(ids(&doc), [a.id, b.id, c.id]);

    doc = doc.applying(&EditCommand::Remove(b.id));
    assert_eq!(ids(&doc), [a.id, c.id]);
    assert_eq!(doc.applying(&EditCommand::Add(c)).annotations.len(), 2, "re-adding an existing id replaces it");
}

#[test]
fn crop_clamps_and_normalizes() {
    let mut doc = base();
    doc = doc.applying(&EditCommand::SetCrop(Some(Rect::new(-10.0, 10.4, 60.2, 200.0))));
    assert_eq!(doc.crop, Some(Rect::new(0.0, 10.0, 51.0, 70.0)));
    assert_eq!(doc.applying(&EditCommand::SetCrop(Some(Rect::new(0.0, 0.0, 100.0, 80.0)))).crop, None, "full-image crop is no crop");
    assert_eq!(doc.applying(&EditCommand::SetCrop(Some(Rect::new(500.0, 500.0, 10.0, 10.0)))), doc, "off-image crop is ignored");
    assert_eq!(doc.applying(&EditCommand::SetCrop(Some(Rect::new(f64::NAN, 0.0, 10.0, 10.0)))), doc, "a non-finite crop is ignored");
    assert_eq!(doc.applying(&EditCommand::SetCrop(None)).crop, None);
}

#[test]
fn output_scale_is_validated_and_clamped() {
    let doc = base();
    assert_eq!(doc.applying(&EditCommand::SetOutputScale(0.5)).output_scale, 0.5);
    assert_eq!(doc.applying(&EditCommand::SetOutputScale(0.0)), doc);
    assert_eq!(doc.applying(&EditCommand::SetOutputScale(f64::NAN)), doc);
    assert_eq!(doc.applying(&EditCommand::SetOutputScale(100.0)).output_scale, 8.0);
}

#[test]
fn four_rotations_and_double_flips_are_identity() {
    let mut doc = base();
    for _ in 0..4 {
        doc = doc.applying(&EditCommand::RotateClockwise);
    }
    assert_eq!(doc, base());
    let rotated = base().applying(&EditCommand::RotateClockwise);
    let once = rotated.applying(&EditCommand::FlipHorizontal);
    assert_eq!(once.applying(&EditCommand::FlipHorizontal), base().applying(&EditCommand::RotateClockwise));
}

#[test]
fn a_flip_after_turning_negates_the_turns() {
    // Geometry is "flips first, then clockwise turns": mirroring the on-screen result of R(q)·F0 is R(-q)·F·F0.
    let turned = base().applying(&EditCommand::RotateClockwise);
    let flipped = turned.applying(&EditCommand::FlipVertical);
    assert_eq!(flipped.geometry, Geometry { quarter_turns: 3, flip_h: false, flip_v: true });
    let flipped = turned.applying(&EditCommand::FlipHorizontal).applying(&EditCommand::RotateClockwise);
    assert_eq!(flipped.geometry, Geometry { quarter_turns: 0, flip_h: true, flip_v: false });
}

#[test]
fn history_undo_redo_round_trip() {
    let mut history = EditHistory::new(base());
    assert!(!history.can_undo() && !history.can_redo());
    history.apply(&EditCommand::Add(mark(1)), None);
    history.apply(&EditCommand::RotateClockwise, None);
    history.apply(&EditCommand::SetOutputScale(0.5), None);
    let last = history.present().clone();
    assert_eq!(history.past().len(), 3);

    assert!(history.undo() && history.undo() && history.undo());
    assert_eq!(*history.present(), base());
    assert!(!history.can_undo() && history.can_redo());
    assert!(!history.undo());

    assert!(history.redo() && history.redo() && history.redo());
    assert_eq!(*history.present(), last);
    assert!(!history.can_redo());
    assert!(!history.redo());
}

#[test]
fn new_edit_after_undo_drops_redo_and_no_ops_do_not_record() {
    let mut history = EditHistory::new(base());
    history.apply(&EditCommand::RotateClockwise, None);
    history.apply(&EditCommand::FlipVertical, None);
    history.undo();
    assert!(history.can_redo());
    history.apply(&EditCommand::SetOutputScale(2.0), None);
    assert!(!history.can_redo());

    let count = history.past().len();
    history.apply(&EditCommand::SetOutputScale(2.0), None);
    history.apply(&EditCommand::Remove(Uuid(0xDEAD)), None);
    assert_eq!(history.past().len(), count);
}

#[test]
fn coalescing_folds_a_slider_drag_into_one_undo_step() {
    let mut history = EditHistory::new(base());
    for i in 1..=20 {
        history.apply(&EditCommand::SetOutputScale(1.0 + f64::from(i) * 0.05), key("scale"));
    }
    assert!((history.present().output_scale - 2.0).abs() < 1e-9);
    assert_eq!(history.past().len(), 1);
    history.undo();
    assert_eq!(history.present().output_scale, 1.0);
    history.redo();
    assert!((history.present().output_scale - 2.0).abs() < 1e-9);
}

#[test]
fn coalescing_keys_and_barriers() {
    let mut history = EditHistory::new(base());
    history.apply(&EditCommand::SetOutputScale(2.0), key("scale"));
    history.apply(&EditCommand::SetOutputScale(3.0), key("scale"));
    history.apply(&EditCommand::RotateClockwise, key("other"));
    history.apply(&EditCommand::SetOutputScale(4.0), key("scale"));
    assert_eq!(history.past().len(), 3, "a different key closes the group");

    history.end_coalescing();
    history.apply(&EditCommand::SetOutputScale(5.0), key("scale"));
    assert_eq!(history.past().len(), 4, "endCoalescing starts a new group even with the same key");

    history.undo();
    history.apply(&EditCommand::SetOutputScale(6.0), key("scale"));
    history.apply(&EditCommand::SetOutputScale(7.0), key("scale"));
    assert_eq!(history.past().len(), 4, "undo closes the group; the next apply begins one");
}

#[test]
fn coalesced_drag_back_to_the_start_leaves_no_undo_entry() {
    let mut history = EditHistory::new(base());
    history.apply(&EditCommand::SetOutputScale(2.0), key("scale"));
    history.apply(&EditCommand::SetOutputScale(1.0), key("scale"));
    assert!(!history.can_undo());
    assert_eq!(*history.present(), base());
}

#[test]
fn history_limit_drops_oldest_steps() {
    let mut history = EditHistory::with_limit(base(), 3);
    for i in 1..=6 {
        history.apply(&EditCommand::SetOutputScale(f64::from(i)), None);
    }
    assert_eq!(history.past().len(), 3);
    for _ in 0..5 {
        history.undo();
    }
    assert_eq!(history.present().output_scale, 3.0);
}

#[test]
fn referenced_assets_are_the_base_image_annotations_and_background() {
    let mut doc = base();
    doc.annotations.push(Annotation {
        id: Uuid(1),
        kind: AnnotationKind::Image { rect: Rect::new(0.0, 0.0, 1.0, 1.0), asset: "logo".into() },
        stroke: Stroke { color: Rgba::opaque(0.0, 0.0, 0.0), width: 1.0 },
    });
    doc.background = Some(BackgroundStyle { fill: BackgroundFill::Image { asset: "paper".into() }, ..BackgroundStyle::default() });
    assert_eq!(doc.referenced_assets().into_iter().collect::<Vec<_>>(), ["b", "logo", "paper"]);
}
