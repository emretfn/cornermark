//! A scrolling capture's polling, without windows (Swift `ScrollCapture.poll`): picture the
//! display afresh, cut the scrolling area out of it, and feed the stitcher.
//!
//! Nothing here scrolls anything: the person scrolls the view under the area, and each poll
//! sees how far it moved. Tests drive it with [`crate::FakeScreenSource`] live frames.

use std::time::{Duration, Instant};

use cornermark_core::selection::{ScrollArea, ScrollOutcome};

use crate::stitch::{ScrollStitcher, StitchOptions};
use crate::{Bitmap, CaptureFailure, ScreenSource, area};

/// How often the display is pictured (Swift `CaptureController.scrollPollInterval`).
pub const POLL_INTERVAL: Duration = Duration::from_millis(150);
/// Stops runaway capture well under the stitcher's pixel ceiling (Swift `lineLimit`).
pub const LINE_LIMIT: usize = 40_000;
/// The HUD's preview is redrawn at most this often while lines are appended.
pub const PREVIEW_INTERVAL: Duration = Duration::from_millis(400);

/// What one poll did.
#[derive(Clone, Debug, PartialEq)]
pub struct Polled {
    pub outcome: ScrollOutcome,
    /// Lines on the page after it.
    pub lines: usize,
    /// The page so far, when the preview is due.
    pub preview: Option<Bitmap>,
    /// The page reached [`LINE_LIMIT`]: the capture should finish (Swift sends Done).
    pub at_limit: bool,
}

/// One scrolling capture's stitcher over one area of one display.
#[derive(Debug)]
pub struct ScrollCapture {
    area: ScrollArea,
    stitcher: ScrollStitcher,
    last_preview: Option<Instant>,
}

impl ScrollCapture {
    pub fn new(area: ScrollArea) -> ScrollCapture {
        ScrollCapture { area, stitcher: ScrollStitcher::new(StitchOptions::default()), last_preview: None }
    }

    pub fn area(&self) -> &ScrollArea {
        &self.area
    }

    /// Pictures the area's display through `source` and stitches the area. `Ok(None)` when the
    /// area could not be cut from the picture (Swift skips that poll).
    pub fn poll(&mut self, source: &dyn ScreenSource, now: Instant) -> Result<Option<Polled>, CaptureFailure> {
        Ok(ScrollCapture::picture(source, &self.area)?.map(|frame| self.add(&frame, now)))
    }

    /// The area as its display shows it now: the first half of [`ScrollCapture::poll`], for a
    /// caller that pictures the display without holding the stitcher.
    pub fn picture(source: &dyn ScreenSource, scroll: &ScrollArea) -> Result<Option<Bitmap>, CaptureFailure> {
        let snap = source.display(scroll.display.id)?;
        Ok(area::crop(&snap, &scroll.rect))
    }

    /// Stitches one frame of the area.
    pub fn add(&mut self, frame: &Bitmap, now: Instant) -> Polled {
        let outcome = self.stitcher.add(frame);
        let lines = self.stitcher.line_count();
        let due = self.last_preview.is_none_or(|at| now.duration_since(at) > PREVIEW_INTERVAL);
        let preview = if matches!(outcome, ScrollOutcome::Appended { .. }) && due {
            self.last_preview = Some(now);
            self.stitcher.image()
        } else {
            None
        };
        Polled { outcome, lines, preview, at_limit: lines >= LINE_LIMIT }
    }

    /// The stitched page so far, `None` before the first frame.
    pub fn image(&self) -> Option<Bitmap> {
        self.stitcher.image()
    }

    /// Pixels per point of the page: the display's.
    pub fn point_scale(&self) -> f64 {
        self.area.display.scale
    }
}
