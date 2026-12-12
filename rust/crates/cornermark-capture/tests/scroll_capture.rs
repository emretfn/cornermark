//! Scrolling capture's polling through the Capture boundary: a test-owned window scrolls on a
//! fake display, each poll pictures the display afresh, and the area under the window is
//! stitched into one page. Nothing real is scrolled or pictured.

use std::time::{Duration, Instant};

use cornermark_capture::scroll::{LINE_LIMIT, PREVIEW_INTERVAL, ScrollCapture};
use cornermark_capture::synthetic::{self, ScrollingWindow};
use cornermark_capture::{Bitmap, CaptureFailure, FakeScreenSource, ScreenSource};
use cornermark_core::geometry::Rect;
use cornermark_core::selection::{ScrollArea, ScrollOutcome, Selection};

/// Display 1 (600×400 @1x at the origin) with a 200×150 pt window at x 100, top 50.
fn window(step: u32) -> ScrollingWindow {
    let display = synthetic::pattern(1, Rect::new(0.0, 0.0, 600.0, 400.0), 1.0);
    ScrollingWindow { display, frame: Rect::new(100.0, 200.0, 200.0, 150.0), page: synthetic::page(200, 600, 7), step }
}

fn area(w: &ScrollingWindow) -> ScrollArea {
    ScrollArea::clipping(&Selection { rect: w.frame }, std::slice::from_ref(&w.display.geometry), None).unwrap()
}

#[test]
fn polling_a_scrolling_window_stitches_its_whole_page() {
    let w = window(100);
    let source = FakeScreenSource::new(vec![w.display.clone()]).with_live_frames(w.clone().live());
    let mut capture = ScrollCapture::new(area(&w));
    let start = Instant::now();
    let mut outcomes = Vec::new();
    for i in 0..7 {
        let polled = capture.poll(&source, start + Duration::from_secs(i)).unwrap().expect("the area is on the display");
        outcomes.push(polled.outcome);
        assert!(!polled.at_limit);
    }
    let appended = ScrollOutcome::Appended { lines: 100 };
    assert_eq!(
        outcomes,
        [ScrollOutcome::Started, appended, appended, appended, appended, ScrollOutcome::Appended { lines: 50 }, ScrollOutcome::NoMovement],
        "the page moves 100 px a poll and stops at its end (450 px)"
    );
    assert_eq!(capture.image(), Some(w.page.clone()), "the stitched page is the window's whole page");
    assert_eq!(capture.point_scale(), 1.0);
    assert_eq!(source.calls(), vec!["display 1"; 7], "only the area's display is pictured");
}

#[test]
fn the_preview_comes_with_appended_lines_at_most_every_400_ms() {
    let w = window(40);
    let source = FakeScreenSource::new(vec![w.display.clone()]).with_live_frames(w.clone().live());
    let mut capture = ScrollCapture::new(area(&w));
    let t0 = Instant::now();
    let first = capture.poll(&source, t0).unwrap().unwrap();
    assert_eq!((first.outcome, first.preview), (ScrollOutcome::Started, None), "no preview before anything is appended");
    let second = capture.poll(&source, t0 + Duration::from_millis(150)).unwrap().unwrap();
    assert_eq!(second.preview.as_ref().map(Bitmap::height), Some(190), "the first appended lines bring a preview");
    let third = capture.poll(&source, t0 + Duration::from_millis(300)).unwrap().unwrap();
    assert_eq!(third.preview, None, "too soon after the last preview");
    let fourth = capture.poll(&source, t0 + Duration::from_millis(150) + PREVIEW_INTERVAL + Duration::from_millis(1)).unwrap().unwrap();
    assert_eq!(fourth.preview.as_ref().map(Bitmap::height), Some(270));
}

#[test]
fn a_failed_picture_is_reported_and_a_page_past_the_limit_asks_to_finish() {
    let w = window(100);
    let source = FakeScreenSource::new(vec![w.display.clone()]);
    source.fail(Some(CaptureFailure::PermissionDenied));
    let mut capture = ScrollCapture::new(area(&w));
    assert_eq!(capture.poll(&source, Instant::now()), Err(CaptureFailure::PermissionDenied));

    let tall = Bitmap::filled(4, LINE_LIMIT as u32, [9, 9, 9, 255]);
    let polled = capture.add(&tall, Instant::now());
    assert_eq!((polled.outcome, polled.lines, polled.at_limit), (ScrollOutcome::Started, LINE_LIMIT, true));
    assert!(source.displays().is_err());
}
