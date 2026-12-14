//! The finished video's shape and what an export writes (Swift `VideoCanvas`, `ExportResolution`,
//! `ExportQuality`, `ExportSettings`, `ExportPlan`). Pure arithmetic: the compositor
//! (`cornermark-video`) draws the canvas, the export pipeline encodes the plan.

use crate::geometry::Rect;
use crate::project::{ProjectSource, RecordingProject, VideoAspect, VideoBackground, VideoFill};

impl VideoAspect {
    /// Presets in panel order (Swift `VideoAspect.presets`).
    pub const PRESETS: [VideoAspect; 9] = [
        VideoAspect::Auto,
        VideoAspect::Ratio { width: 1, height: 1 },
        VideoAspect::Ratio { width: 5, height: 4 },
        VideoAspect::Ratio { width: 4, height: 3 },
        VideoAspect::Ratio { width: 3, height: 2 },
        VideoAspect::Ratio { width: 16, height: 9 },
        VideoAspect::Ratio { width: 4, height: 5 },
        VideoAspect::Ratio { width: 3, height: 4 },
        VideoAspect::Ratio { width: 9, height: 16 },
    ];
    /// Width over height. Past it a video would be a sliver.
    pub const LIMIT: (f64, f64) = (0.25, 4.0);
    pub const SIDES: (i64, i64) = (1, 9999);

    /// Sides kept in [`Self::SIDES`] and the shape in [`Self::LIMIT`], the short side raised to
    /// meet it (Swift `VideoAspect.custom(_:_:)`).
    pub fn custom(width: i64, height: i64) -> VideoAspect {
        let mut w = width.clamp(Self::SIDES.0, Self::SIDES.1);
        let mut h = height.clamp(Self::SIDES.0, Self::SIDES.1);
        if w as f64 / h as f64 > Self::LIMIT.1 {
            h = (w as f64 / Self::LIMIT.1).ceil() as i64;
        }
        if (w as f64 / h as f64) < Self::LIMIT.0 {
            w = (h as f64 * Self::LIMIT.0).ceil() as i64;
        }
        VideoAspect::Custom { width: w, height: h }
    }

    /// Width over height, `None` for Auto.
    pub fn value(&self) -> Option<f64> {
        match *self {
            VideoAspect::Auto => None,
            VideoAspect::Ratio { width, height } | VideoAspect::Custom { width, height } => {
                Some((width.max(1) as f64 / height.max(1) as f64).clamp(Self::LIMIT.0, Self::LIMIT.1))
            }
        }
    }
}

/// Where the recording lands on the finished video, in points with the origin at the top-left
/// corner (Swift `VideoCanvas`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoCanvas {
    pub width: f64,
    pub height: f64,
    /// The recording's rectangle.
    pub frame: Rect,
    pub corner_radius: f64,
    /// 0…1.
    pub shadow: f64,
    pub fill: VideoFill,
}

impl VideoCanvas {
    /// Without a fill the frame settings do nothing, since a video has no transparency: the
    /// recording fills the video, or with a ratio sits in its middle between black bars. A ratio
    /// grows the video around the recording and its padding, never cuts it.
    pub fn new(source: &ProjectSource, background: &VideoBackground) -> VideoCanvas {
        let (cw, ch) = (source.point_width.max(1.0), source.point_height.max(1.0));
        let framed = background.fill != VideoFill::None;
        let range = (VideoBackground::PADDING_RANGE, VideoBackground::SHADOW_RANGE, VideoBackground::CORNER_RANGE);
        let pad = if framed { background.padding.clamp(range.0.0, range.0.1).round() } else { 0.0 };
        let (mut w, mut h) = (cw + 2.0 * pad, ch + 2.0 * pad);
        if let Some(ratio) = background.aspect.value() {
            if w / h < ratio {
                w = (h * ratio).ceil();
            } else {
                h = (w / ratio).ceil();
            }
        }
        let frame = Rect::new(((w - cw) / 2.0).round(), ((h - ch) / 2.0).round(), cw, ch);
        let corner_radius = if framed { background.corner_radius.max(0.0).min(range.2.1).min(cw.min(ch) / 2.0) } else { 0.0 };
        let shadow = if framed { background.shadow.max(0.0).min(range.1.1) / range.1.1 } else { 0.0 };
        VideoCanvas { width: w, height: h, frame, corner_radius, shadow, fill: background.fill }
    }

    pub fn of(project: &RecordingProject) -> VideoCanvas {
        VideoCanvas::new(&project.source, &project.edits.background)
    }

    pub fn has_backdrop(&self) -> bool {
        self.fill != VideoFill::None
    }
}

/// How big the exported picture is, named by its short side. Export never enlarges a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportResolution {
    Original,
    ShortSide(i64),
}

impl ExportResolution {
    pub const SHORT_SIDES: [i64; 5] = [2160, 1440, 1080, 720, 480];

    pub fn choices(project: &RecordingProject) -> Vec<ExportResolution> {
        let (w, h) = ExportPlan::canvas_pixels(project);
        let short = w.min(h).round() as i64;
        std::iter::once(ExportResolution::Original)
            .chain(Self::SHORT_SIDES.iter().filter(|&&s| s < short).map(|&s| ExportResolution::ShortSide(s)))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportQuality {
    Low,
    Medium,
    High,
}

impl ExportQuality {
    pub const ALL: [ExportQuality; 3] = [ExportQuality::Low, ExportQuality::Medium, ExportQuality::High];

    /// The English title (look it up with `tr` where it is shown).
    pub fn title(self) -> &'static str {
        match self {
            ExportQuality::Low => "Low",
            ExportQuality::Medium => "Medium",
            ExportQuality::High => "High",
        }
    }

    fn bits_per_pixel(self) -> f64 {
        match self {
            ExportQuality::Low => 0.05,
            ExportQuality::Medium => 0.1,
            ExportQuality::High => 0.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExportSettings {
    pub resolution: ExportResolution,
    pub quality: ExportQuality,
}

impl Default for ExportSettings {
    fn default() -> ExportSettings {
        ExportSettings { resolution: ExportResolution::Original, quality: ExportQuality::High }
    }
}

/// What an export will write, worked out before a frame is drawn (Swift `ExportPlan`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportPlan {
    pub width: i64,
    pub height: i64,
    pub fps: i64,
    pub frame_count: i64,
    /// Bits per second the encoder aims at on average.
    pub bit_rate: i64,
    pub estimated_bytes: i64,
}

impl ExportPlan {
    /// A small video still needs enough bits for one sharp frame, whatever its pixel count.
    pub const MINIMUM_BIT_RATE: i64 = 1_000_000;

    /// `source_bytes` is the size of the recording's video; without it the estimate is the bit
    /// rate's ceiling (see Swift for the reasoning).
    pub fn new(project: &RecordingProject, settings: ExportSettings, source_bytes: Option<i64>) -> ExportPlan {
        let source = &project.source;
        let w = if source.pixel_width > 0 { source.pixel_width } else { source.point_width.round() as i64 } as f64;
        let h = if source.pixel_height > 0 { source.pixel_height } else { source.point_height.round() as i64 } as f64;
        let canvas = VideoCanvas::of(project);
        let (fw, fh) = Self::canvas_pixels(project);
        let scale = match settings.resolution {
            ExportResolution::Original => 1.0,
            ExportResolution::ShortSide(side) => (side as f64 / fw.min(fh).max(1.0)).min(1.0),
        };
        let mut width = even(fw * scale);
        let mut height = even(fh * scale);
        // The canvas is whole points, so its shape is a hair off a picked ratio; the short side
        // sets the long one, so 1080 at 9:16 is 1080 × 1920.
        if let Some(ratio) = project.edits.background.aspect.value() {
            if ratio >= 1.0 {
                width = even(height as f64 * ratio);
            } else {
                height = even(width as f64 / ratio);
            }
        }
        let fps = source.fps.max(1);
        let frame_count = ((project.output_duration() * fps as f64).round() as i64).max(1);
        let bit_rate = Self::MINIMUM_BIT_RATE.max(((width * height * fps) as f64 * settings.quality.bits_per_pixel()) as i64);
        let ceiling = (bit_rate as f64 * frame_count as f64 / fps as f64 / 8.0).round() as i64;
        let estimated_bytes = match source_bytes {
            Some(bytes) if bytes > 0 && source.duration > 0.0 => {
                let share = canvas.frame.size.width * canvas.frame.size.height / (canvas.width * canvas.height);
                let pixels = ((width * height) as f64 * share / (w * h).max(1.0)).sqrt();
                let lengths = frame_count as f64 / fps as f64 / source.duration;
                ceiling.min((bytes as f64 * pixels * lengths).round() as i64)
            }
            _ => ceiling,
        };
        ExportPlan { width, height, fps, frame_count, bit_rate, estimated_bytes }
    }

    /// The whole canvas at the recording's own pixel density: the recording's pixel size when
    /// there is no background.
    pub fn canvas_pixels(project: &RecordingProject) -> (f64, f64) {
        let (source, canvas) = (&project.source, VideoCanvas::of(project));
        let kx = if source.pixel_width > 0 { source.pixel_width as f64 / source.point_width.max(1.0) } else { 1.0 };
        let ky = if source.pixel_height > 0 { source.pixel_height as f64 / source.point_height.max(1.0) } else { 1.0 };
        (canvas.width * kx, canvas.height * ky)
    }

    /// The finished video's length: whole frames at `fps`.
    pub fn duration(&self) -> f64 {
        self.frame_count as f64 / self.fps as f64
    }

    /// Seconds into the finished video where frame `index` starts.
    pub fn time_of_frame(&self, index: i64) -> f64 {
        index as f64 / self.fps as f64
    }
}

/// H.264 with 4:2:0 colour needs even sides.
fn even(value: f64) -> i64 {
    (((value / 2.0).round() as i64) * 2).max(2)
}
