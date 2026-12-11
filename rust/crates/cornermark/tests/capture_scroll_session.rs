//! A scrolling capture's session without windows (Swift `CaptureSession` + `sessionEnded` for
//! `.scrolling`): releasing the drag starts scrolling on the area clipped to one display, the
//! polls' outcomes reach the machine, and Done turns the stitched page into the capture.

use cornermark::capture::scrolling::{self, hud_rect};
use cornermark::capture::session::{Outcome, Session};
use cornermark_capture::{Bitmap, CaptureFailure, synthetic};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{Finish, Input, Key, Modifiers, OverlayState, ScrollHint, ScrollOutcome, ToolbarAction};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn releasing_a_drag_starts_scrolling_on_one_display_and_done_finishes_it() {
    let mut session = Session::scrolling(synthetic::golden_displays(), p(50.0, 50.0));
    assert_eq!(session.scroll_area(), None);
    // From display 1 (600×400 @1x) onto display 2 at its right: a scrolling drag stays on the first.
    session.send(Input::Down(p(500.0, 300.0), Modifiers::NONE));
    session.send(Input::Drag(p(700.0, 100.0), Modifiers::NONE));
    assert!(session.send(Input::Up(p(700.0, 100.0), Modifiers::NONE)).is_none(), "scrolling keeps the capture open");
    let area = session.scroll_area().cloned().expect("scrolling");
    assert_eq!((area.rect, area.display.id), (Rect::new(500.0, 100.0, 100.0, 200.0), 1));

    assert!(session.send(Input::Scroll(ScrollOutcome::Started, 200)).is_none());
    session.send(Input::Scroll(ScrollOutcome::NoOverlap, 200));
    match &session.machine().state {
        OverlayState::ScrollingCapture(_, progress) => assert_eq!((progress.lines, progress.hint), (200, ScrollHint::ScrollSlower)),
        other => panic!("not scrolling: {other:?}"),
    }
    assert_eq!(session.send(Input::Toolbar(ToolbarAction::Done)), Some(Finish::Scrolled));
}

#[test]
fn return_finishes_and_escape_cancels() {
    let start = |session: &mut Session| {
        session.send(Input::Down(p(100.0, 300.0), Modifiers::NONE));
        session.send(Input::Up(p(300.0, 100.0), Modifiers::NONE));
    };
    let mut session = Session::scrolling(synthetic::golden_displays(), p(50.0, 50.0));
    start(&mut session);
    assert_eq!(session.send(Input::KeyDown(Key::Confirm, Modifiers::NONE)), Some(Finish::Scrolled));
    let mut session = Session::scrolling(synthetic::golden_displays(), p(50.0, 50.0));
    start(&mut session);
    let finish = session.send(Input::KeyDown(Key::Escape, Modifiers::NONE)).unwrap();
    assert_eq!(session.resolve(&finish), Outcome::Cancelled);
}

#[test]
fn the_page_becomes_a_scrolling_capture_and_no_page_is_a_failure() {
    let page = Bitmap::filled(4, 9, [1, 2, 3, 255]);
    let Outcome::Captured(shot) = scrolling::outcome(Some((page.clone(), 2.0))) else { panic!("not captured") };
    assert_eq!((shot.image, shot.kind, shot.point_scale), (page, CaptureKind::Scrolling, 2.0));
    assert_eq!(scrolling::outcome(None), Outcome::Failed(CaptureFailure::Other("Nothing was captured".into())));
}

#[test]
fn the_hud_sits_below_the_area_or_above_it_and_stays_on_the_display() {
    let area = |rect: Rect| {
        let geometry = synthetic::golden_displays().remove(0).geometry;
        cornermark_core::selection::ScrollArea { rect, display: geometry }
    };
    // Room below: the card 32 pt under the area, centred on it (card x 30, y 44 in y-up points);
    // its window reaches 32 pt further out for the shadow, clamped to the display (x 0, y 12).
    assert_eq!(hud_rect(&area(Rect::new(100.0, 200.0, 200.0, 150.0))), [0.0, 200.0, 404.0, 188.0]);
    // No room below: above the area (card y 202). Past the right edge: card pulled to x 252,
    // its window to x 196 so it ends on the display.
    assert_eq!(hud_rect(&area(Rect::new(500.0, 20.0, 100.0, 150.0))), [196.0, 42.0, 404.0, 188.0]);
}
