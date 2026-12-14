//! The screen eyedropper's sampling, over synthetic displays only: the real screen is never read.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use cornermark::editor::eyedropper::{ColorSampler, ScreenSampler, color_at};
use cornermark_capture::synthetic::pattern;
use cornermark_capture::{CaptureFailure, FakeScreenSource};
use cornermark_core::document::Rgba;
use cornermark_core::geometry::{Point, Rect};

fn rgba(r: u8, g: u8, b: u8) -> Rgba {
    Rgba::new(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0)
}

#[test]
fn the_colour_is_the_pixel_under_the_point_on_its_own_display() {
    // A 2× display at the origin, 300 × 200 points, and a 1× one to its right.
    let displays = vec![pattern(1, Rect::new(0.0, 0.0, 300.0, 200.0), 2.0), pattern(2, Rect::new(300.0, 0.0, 200.0, 100.0), 1.0)];
    // Global points are y up: (75, 148) is 52 points from the first display's top, pixel
    // (150, 104) of 600 × 400: red 150·255/600 = 63, green 104·255/400 = 66, blue 1·40.
    assert_eq!(color_at(&displays, Point::new(75.0, 148.0)), Some(rgba(63, 66, 40)));
    // (410, 70) is pixel (110, 30) of the 200 × 100 second display: 140, 76, blue 2·40.
    assert_eq!(color_at(&displays, Point::new(410.0, 70.0)), Some(rgba(140, 76, 80)));
    // A grid line (every 50 points) is dark.
    assert_eq!(color_at(&displays, Point::new(50.0, 150.0)), Some(rgba(20, 20, 20)));
    assert_eq!(color_at(&displays, Point::new(350.0, 150.0)), None, "off every display");
    assert_eq!(color_at(&displays, Point::new(-1.0, 10.0)), None);
}

#[test]
fn without_screen_recording_the_pick_ends_empty_and_asks_for_the_permission() {
    let source = FakeScreenSource::new(vec![pattern(1, Rect::new(0.0, 0.0, 300.0, 200.0), 1.0)]);
    source.fail(Some(CaptureFailure::PermissionDenied));
    let asked = Arc::new(AtomicU32::new(0));
    let a = asked.clone();
    let sampler = ScreenSampler::new(
        cornermark::app().handle(),
        Arc::new(source),
        Arc::new(move || {
            a.fetch_add(1, Ordering::SeqCst);
        }),
    );
    let (tx, rx) = std::sync::mpsc::channel();
    sampler.pick(Box::new(move |c| tx.send(c).unwrap()));
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), None);
    assert_eq!(asked.load(Ordering::SeqCst), 1, "the permission window opens");
}
