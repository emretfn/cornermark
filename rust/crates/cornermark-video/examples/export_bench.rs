//! The one-minute export benchmark (docs/perf-baseline.md; Swift `HarnessExport run heavy`):
//! exports a 60 s 2560 × 1440 60 fps movie (`scripts/perf/make-movie.swift`) with the `heavy`
//! project's look and prints one line like Swift's. Release build:
//!
//! `cargo run --release --locked -p cornermark-video --example export_bench -- <movie> <out dir>`
//!
//! The `heavy` project as Swift's `makeProject(heavy:)`: three follow-cursor zooms (2.2×, 3×, 1.8×),
//! a moving pointer with clicks, motion blur at 180° over zooms and pointer, and the gradient,
//! padding, shadow and corners. The pointer and click layers themselves are V4's: until it lands,
//! the pointer only steers the zooms and the blur's sample counts.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use cornermark_core::input::ClickEvent;
use cornermark_core::project::{
    CursorSettings, MotionBlur, MotionBlurScope, PointerSample, ProjectEdits, ProjectEvents, ProjectSource, RecordingProject,
    VideoBackground, VideoFill, Zoom,
};
use cornermark_core::video_export::ExportSettings;
use cornermark_video::{Gpu, export};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (movie, out) = (Path::new(&args[0]), Path::new(&args[1]));
    let info = cornermark_platform::media::video_info(movie).expect("a movie");
    let (w, h) = (info.width, info.height);
    let duration = info.duration_ns as f64 / 1e9;
    let source = ProjectSource {
        video: movie.file_name().unwrap().to_string_lossy().into_owned(),
        pixel_width: i64::from(w),
        pixel_height: i64::from(h),
        point_width: f64::from(w) / 2.0,
        point_height: f64::from(h) / 2.0,
        fps: 60,
        duration,
        ..ProjectSource::default()
    };
    let edits = ProjectEdits {
        clips: vec![cornermark_core::clip_timeline::Clip { start: 0.0, end: duration }],
        background: VideoBackground {
            fill: VideoFill::Gradient(2),
            padding: 64.0,
            shadow: 50.0,
            corner_radius: 14.0,
            ..VideoBackground::default()
        },
        zooms: vec![
            Zoom { scale: 2.2, ..Zoom::new(2.0, 5.0) },
            Zoom { scale: 3.0, ..Zoom::new(7.0, 10.0) },
            Zoom { scale: 1.8, ..Zoom::new(11.0, 13.5_f64.min(duration - 0.5)) },
        ],
        cursor: CursorSettings { scale: 1.4, presses_on_click: true, ..CursorSettings::default() },
        motion_blur: MotionBlur { scope: MotionBlurScope::ZoomsAndCursor, shutter_angle: 180.0 },
        ..ProjectEdits::default()
    };
    let (pw, ph) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    let at = |t: f64| (pw * (0.5 + 0.38 * (t * 1.3).sin()), ph * (0.5 + 0.35 * (t * 2.1 + 1.0).sin()));
    // Swift's `stride(from: 0, through: duration, by: 1/60)` and `stride(from: 1, to: duration, by: 2.5)`.
    let pointer = (0..).map(|k| f64::from(k) * (1.0 / 60.0)).take_while(|t| *t <= duration).map(|t| {
        let (x, y) = at(t);
        PointerSample { t, x, y }
    });
    let clicks = (0..).map(|k| 1.0 + 2.5 * f64::from(k)).take_while(|t| *t < duration).map(|t| {
        let (x, y) = at(t);
        ClickEvent { t, x, y }
    });
    let project = RecordingProject::new(source, ProjectEvents::new(pointer.collect(), clicks.collect(), vec![]), edits);
    std::fs::create_dir_all(out).unwrap();
    let output = out.join("out-heavy-rust.mp4");
    let (wall, cpu) = (Instant::now(), cornermark_platform::process_cpu_time().unwrap_or_default());
    let gpu = Gpu::new().expect("a GPU");
    let report =
        export::export(&gpu, &project, movie.parent().unwrap(), ExportSettings::default(), &output, &|_| {}, &AtomicBool::new(false))
            .expect("exported");
    let (wall, cpu) = (wall.elapsed().as_secs_f64(), (cornermark_platform::process_cpu_time().unwrap_or_default() - cpu).as_secs_f64());
    println!(
        "scenario=heavy-v3 wall_s={wall:.3} rt_factor={:.3} cpu_s={cpu:.3} avg_cores={:.2} frames={} size={}x{} bytes={} audio={} blurred={} gpu=\"{}\" out={}",
        duration / wall,
        cpu / wall,
        report.frames_written,
        report.plan.width,
        report.plan.height,
        report.bytes,
        report.has_audio,
        report.blurred_frames,
        report.gpu,
        output.display()
    );
}
