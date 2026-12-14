//! One capture as the overlay runs it (Swift `CaptureSession` and
//! `CaptureController`): input goes through the selection machine, and its end becomes a picture
//! cut from what the displays showed when the overlay opened, or, for a window, the window by itself.

use std::sync::Arc;

use cornermark::capture::session::{Outcome, Session, fullscreen};
use cornermark_capture::{CaptureFailure, FakeScreenSource, ScreenSource, WindowCaptureOptions, WindowSnapshot, area, synthetic};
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

fn windows() -> Vec<WindowSnapshot> {
    // Front to back: Terminal overlaps Notes on display 1; Clock sits on the 2x display.
    vec![
        WindowSnapshot { id: 12, title: "Terminal".into(), app_name: "Terminal".into(), frame: Rect::new(200.0, 120.0, 300.0, 200.0) },
        WindowSnapshot { id: 11, title: "Notes".into(), app_name: "Notes".into(), frame: Rect::new(40.0, 60.0, 260.0, 200.0) },
        WindowSnapshot { id: 13, title: "Clock".into(), app_name: "Clock".into(), frame: Rect::new(650.0, 50.0, 120.0, 80.0) },
    ]
}

fn window_session(source: Arc<FakeScreenSource>, shadow_setting: bool) -> Session {
    Session::window(synthetic::golden_displays(), windows(), p(5.0, 5.0)).with_source(source, shadow_setting)
}

#[test]
fn the_window_highlight_follows_the_window_under_the_pointer() {
    let source = Arc::new(synthetic::golden_source().with_windows(windows()));
    let mut session = window_session(source, true);
    assert_eq!(session.machine().state, OverlayState::WindowHover(None), "no window under the pointer yet");
    session.send(Input::Move(p(100.0, 100.0)));
    assert_eq!(session.machine().state, OverlayState::WindowHover(Some(windows()[1].clone())), "only Notes is here");
    session.send(Input::Move(p(250.0, 200.0)));
    assert_eq!(session.machine().state, OverlayState::WindowHover(Some(windows()[0].clone())), "Terminal is in front of Notes");
    session.send(Input::Move(p(700.0, 100.0)));
    assert_eq!(session.machine().state, OverlayState::WindowHover(Some(windows()[2].clone())), "across displays");
    session.send(Input::Move(p(580.0, 380.0)));
    assert_eq!(session.machine().state, OverlayState::WindowHover(None), "empty desktop");
}

#[test]
fn clicking_a_window_captures_it_by_itself_with_the_shadow_the_settings_ask_for() {
    let source = Arc::new(synthetic::golden_source().with_windows(windows()));
    let clock = windows()[2].clone();
    for (setting, option, shadow) in [(true, false, true), (true, true, false), (false, false, false), (false, true, true)] {
        let mut session = window_session(source.clone(), setting);
        let mods = if option { Modifiers::OPTION } else { Modifiers::NONE };
        session.send(Input::Move(p(700.0, 100.0)));
        let finish = session.send(Input::Down(p(700.0, 100.0), mods)).expect("pressing on a window ends the capture");
        let Outcome::Captured(shot) = session.resolve(&finish) else { panic!("not captured") };
        assert_eq!(shot.kind, CaptureKind::Window);
        assert_eq!(shot.point_scale, 2.0, "the scale of the display under the window's centre");
        let want = source.window_image(&clock, WindowCaptureOptions { include_shadow: shadow }).unwrap();
        assert_eq!(shot.image, want, "setting {setting}, option {option}");
    }
    assert!(source.calls().iter().all(|c| c == "window_image 13"), "{:?}", source.calls());
}

#[test]
fn clicking_empty_space_keeps_the_window_overlay_open() {
    let source = Arc::new(synthetic::golden_source().with_windows(windows()));
    let mut session = window_session(source.clone(), true);
    session.send(Input::Down(p(580.0, 380.0), Modifiers::NONE));
    assert!(session.send(Input::Up(p(580.0, 380.0), Modifiers::NONE)).is_none());
    assert_eq!(session.machine().state, OverlayState::WindowHover(None));
    let finish = session.send(Input::KeyDown(Key::Escape, Modifiers::NONE)).unwrap();
    assert_eq!(session.resolve(&finish), Outcome::Cancelled);
    assert!(source.calls().is_empty(), "no window was pictured");
}

#[test]
fn a_window_that_can_no_longer_be_pictured_fails_the_capture() {
    let source = Arc::new(synthetic::golden_source().with_windows(windows()));
    let mut session = window_session(source.clone(), true);
    session.send(Input::Move(p(100.0, 100.0)));
    let finish = session.send(Input::Down(p(100.0, 100.0), Modifiers::NONE)).unwrap();
    source.fail(Some(CaptureFailure::Other("gone".into())));
    assert_eq!(session.resolve(&finish), Outcome::Failed(CaptureFailure::Other("gone".into())));
}

#[test]
fn a_full_display_capture_takes_the_display_under_the_pointer() {
    let displays = synthetic::golden_displays();
    let Outcome::Captured(shot) = fullscreen(&displays, p(700.0, 100.0)) else { panic!("not captured") };
    assert_eq!((shot.kind, shot.point_scale), (CaptureKind::Fullscreen, 2.0));
    assert_eq!(shot.image, displays[1].image);
    let Outcome::Captured(shot) = fullscreen(&displays, p(5000.0, 5000.0)) else { panic!("not captured") };
    assert_eq!(shot.image, displays[0].image, "off every display: the first one (Swift)");
    assert_eq!(fullscreen(&[], p(0.0, 0.0)), Outcome::Failed(CaptureFailure::NoDisplay));
}

#[test]
fn a_recording_finish_pictures_nothing_the_recorder_films_it() {
    let displays = synthetic::golden_displays();
    let mut session = Session::recording(displays.clone(), Vec::new(), p(50.0, 50.0), None);
    let target = cornermark_core::selection::Target::Fullscreen(displays[0].geometry.clone());
    let finish = cornermark_core::selection::Finish::Record(target, cornermark_core::selection::RecordingStyle::Video);
    assert_eq!(session.resolve(&finish), Outcome::Cancelled, "no failure: a recording is no capture");
}
