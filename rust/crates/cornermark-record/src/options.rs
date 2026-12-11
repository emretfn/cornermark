//! What a recording is asked to make (Swift `RecordingTypes.swift`, `StreamGeometry.swift`).

use cornermark_core::geometry::Rect;

use crate::exclusion::ContentExclusion;

/// The pixel size a source delivers. Both sides are even, because H.264 needs it (Swift `FrameFormat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFormat {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl FrameFormat {
    pub fn new(width: i64, height: i64, fps: i64) -> FrameFormat {
        let even = |v: i64| (v & !1).max(2) as u32;
        FrameFormat { width: even(width), height: even(height), fps: fps.max(1) as u32 }
    }

    /// One frame's length in nanoseconds.
    pub fn frame_ns(&self) -> i64 {
        1_000_000_000 / i64::from(self.fps)
    }
}

/// Pixels per point. Retina keeps every pixel the display has; standard records one per point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PixelDensity {
    #[default]
    Retina,
    Standard,
}

/// How a recording is made (Swift `RecordingOptions`). The shell builds it from the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingOptions {
    pub fps: u32,
    /// The pointer is part of the picture. A project keeps it out, as its own track.
    pub shows_cursor: bool,
    /// The average bits the encoder spends on each pixel of each frame (Swift `VideoQuality.bitsPerPixel`:
    /// high 0.2, medium 0.1, low 0.05).
    pub bits_per_pixel: f64,
    pub density: PixelDensity,
    /// The box a frame must fit, long side by short side (Swift `SizeLimit.box`); `None` is no limit.
    pub limit: Option<(f64, f64)>,
    /// What a display recording leaves out.
    pub exclusion: ContentExclusion,
}

impl Default for RecordingOptions {
    /// Swift `RecordingOptions.standard`.
    fn default() -> RecordingOptions {
        RecordingOptions {
            fps: 60,
            shows_cursor: false,
            bits_per_pixel: 0.2,
            density: PixelDensity::Retina,
            limit: None,
            exclusion: ContentExclusion::default(),
        }
    }
}

/// Average bits a second for `format` (Swift `RecordingWriter.init`): the floor keeps a small area
/// legible and shrinks with the quality, so each step still costs less.
pub fn bit_rate(format: FrameFormat, bits_per_pixel: f64) -> u64 {
    let floor = 10_000_000.0 * bits_per_pixel;
    let wanted = f64::from(format.width) * f64::from(format.height) * f64::from(format.fps) * bits_per_pixel;
    floor.max(wanted) as u64
}

/// `area` and `display_frame` in global points (y up). The result is display-local with a top-left
/// origin, clipped to the display; `None` when the area misses it (Swift `StreamGeometry.sourceRect`).
pub fn source_rect(area: &Rect, display_frame: &Rect) -> Option<Rect> {
    let clipped = area.standardized().intersection(display_frame);
    if clipped.is_null() || clipped.width() < 1.0 || clipped.height() < 1.0 {
        return None;
    }
    Some(Rect::new(
        clipped.min_x() - display_frame.min_x(),
        display_frame.max_y() - clipped.max_y(),
        clipped.width(),
        clipped.height(),
    ))
}

/// Where a display-local rect (top-left origin) lies in global points (y up).
pub fn global_area(source: &Rect, display_frame: &Rect) -> Rect {
    Rect::new(source.min_x() + display_frame.min_x(), display_frame.max_y() - source.max_y(), source.width(), source.height())
}

/// Pixels for a point rect on a display with `scale` pixels per point, after the density and the
/// size limit, rounded to even sides (Swift `StreamGeometry.format`).
pub fn frame_format(rect: &Rect, scale: f64, options: &RecordingOptions) -> FrameFormat {
    let density = if options.density == PixelDensity::Standard { 1.0 } else { scale };
    let (mut w, mut h) = (rect.width() * density, rect.height() * density);
    if let Some((long, short)) = options.limit
        && w > 0.0
        && h > 0.0
    {
        let (bw, bh) = if w >= h { (long, short) } else { (short, long) };
        let f = 1f64.min(bw / w).min(bh / h);
        w *= f;
        h *= f;
    }
    FrameFormat::new(w.round() as i64, h.round() as i64, i64::from(options.fps))
}
