//! One area capture as the overlay runs it, without windows (Swift `CaptureSession` and
//! `CaptureController` for the area flow): input goes through the selection machine, and its end
//! becomes a picture cut from what the displays showed when the overlay opened.

use cornermark::capture::session::{Outcome, Session};
use cornermark_capture::{area, synthetic};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{Input, Key, Modifiers, OverlayState};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn releasing_a_drag_captures_the_frozen_pixels_under_it() {
    let displays = synthetic::golden_displays();
    let mut session = Session::area(displays.clone(), p(50.0, 50.0));
    assert_eq!(session.machine().state, OverlayState::Armed);
    for input in [
        Input::Down(p(100.0, 250.0), Modifiers::NONE),
        Input::Drag(p(200.0, 180.0), Modifiers::NONE),
        Input::Drag(p(300.0, 100.0), Modifiers::NONE),
    ] {
        assert!(session.send(input).is_none(), "{input:?} does not end the capture");
    }
    let finish = session.send(Input::Up(p(300.0, 100.0), Modifiers::NONE)).expect("releasing ends it");
    let Outcome::Captured(shot) = session.resolve(&finish) else { panic!("not captured") };
    assert_eq!(shot.kind, CaptureKind::Area);
    assert_eq!(shot.point_scale, 1.0);
    let rect = Rect::new(100.0, 100.0, 200.0, 150.0);
    assert_eq!(shot.image, area::composite(&rect, &displays).unwrap().image);
    assert_eq!(session.last_selection(), Some(rect));
}

#[test]
fn a_drag_across_displays_takes_the_larger_scale() {
    let mut session = Session::area(synthetic::golden_displays(), p(10.0, 10.0));
    session.send(Input::Down(p(500.0, 200.0), Modifiers::NONE));
    session.send(Input::Drag(p(700.0, 100.0), Modifiers::NONE));
    let finish = session.send(Input::Up(p(700.0, 100.0), Modifiers::NONE)).unwrap();
    let Outcome::Captured(shot) = session.resolve(&finish) else { panic!("not captured") };
    assert_eq!(shot.point_scale, 2.0);
    assert_eq!((shot.image.width(), shot.image.height()), (400, 200));
}

#[test]
fn escape_cancels_and_a_click_without_a_drag_selects_nothing() {
    let mut session = Session::area(synthetic::golden_displays(), p(10.0, 10.0));
    let finish = session.send(Input::KeyDown(Key::Escape, Modifiers::NONE)).unwrap();
    assert_eq!(session.resolve(&finish), Outcome::Cancelled);
    assert!(session.send(Input::Move(p(20.0, 20.0))).is_none(), "nothing after the end");

    let mut session = Session::area(synthetic::golden_displays(), p(10.0, 10.0));
    session.send(Input::Down(p(100.0, 100.0), Modifiers::NONE));
    assert!(session.send(Input::Up(p(100.0, 100.0), Modifiers::NONE)).is_none(), "a click keeps the overlay open");
    assert_eq!(session.machine().state, OverlayState::Armed);
}
