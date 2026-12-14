//! The Capture boundary's contract, over the synthetic-display fake. (The system source is
//! checked against a window it opens itself by `cornermark --capture-self-test`, never here:
//! a test process may hold Screen Recording through its terminal, and must not picture a display.)

use cornermark_capture::{Bitmap, CaptureFailure, FakeScreenSource, ScreenSource, WindowCaptureOptions, WindowSnapshot, area, synthetic};
use cornermark_core::geometry::Rect;

#[test]
fn a_window_is_cut_from_the_display_under_its_centre_unless_it_has_its_own_picture() {
    let window = WindowSnapshot { id: 7, title: "Notes".into(), app_name: "Notes".into(), frame: Rect::new(650.0, 50.0, 100.0, 80.0) };
    let mut source = synthetic::golden_source().with_windows(vec![window.clone()]);
    assert_eq!(source.windows().unwrap(), vec![window.clone()]);

    let cut = source.window_image(&window, WindowCaptureOptions { include_shadow: false }).unwrap();
    let displays = source.displays().unwrap();
    assert_eq!(cut, area::crop(&displays[1], &window.frame).unwrap());
    assert_eq!((cut.width(), cut.height()), (200, 160), "display 2 is 2x");
    let shadowed = source.window_image(&window, WindowCaptureOptions::default()).unwrap();
    assert_eq!((shadowed.width(), shadowed.height()), (200 + 96, 160 + 96), "a 24 pt margin for the shadow on each side");
    assert_eq!(shadowed.pixel(48, 48), cut.pixel(0, 0), "the window sits in the margin");
    assert_eq!(shadowed.pixel(0, 0)[3], 0, "the corner is clear");

    let own = Bitmap::filled(3, 2, [1, 2, 3, 255]);
    source.window_images.insert(7, own.clone());
    assert_eq!(source.window_image(&window, WindowCaptureOptions { include_shadow: false }).unwrap(), own);
}

#[test]
fn a_fresh_display_capture_shows_what_the_screen_shows_by_then() {
    let red = Bitmap::filled(600, 400, [255, 0, 0, 255]);
    let frame = red.clone();
    let source = synthetic::golden_source().with_live_frames(Box::new(move |id, call| (id == 1 && call >= 1).then(|| frame.clone())));
    let first = source.display(1).unwrap();
    assert_ne!(first.image, red, "the first fresh capture is still the frozen picture");
    assert_eq!(source.display(1).unwrap().image, red);
    assert_eq!(source.display(9), Err(CaptureFailure::NoDisplay));
}

#[test]
fn a_failing_source_answers_its_failure_to_every_call_until_healed() {
    let source = FakeScreenSource::new(vec![synthetic::pattern(1, Rect::new(0.0, 0.0, 100.0, 50.0), 2.0)]);
    source.fail(Some(CaptureFailure::PermissionDenied));
    assert_eq!(source.displays(), Err(CaptureFailure::PermissionDenied));
    assert_eq!(source.windows(), Err(CaptureFailure::PermissionDenied));
    source.fail(None);
    let displays = source.displays().unwrap();
    assert_eq!((displays[0].image.width(), displays[0].image.height()), (200, 100));
    assert_eq!(source.calls(), ["displays", "windows", "displays"]);
}

#[test]
fn a_png_round_trips_its_pixels() {
    let picture = synthetic::pattern(3, Rect::new(0.0, 0.0, 40.0, 30.0), 1.5).image;
    assert_eq!(Bitmap::decode_png(&picture.encode_png()).unwrap(), picture);
}
