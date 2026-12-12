//! The one-minute export benchmark (docs/perf-baseline.md; Swift `HarnessExport run heavy`):
//! exports a 60 s 2560 × 1440 60 fps movie (`scripts/perf/make-movie.swift`) with the `heavy`
//! project's look and prints one line like Swift's. Release build:
//!
//! `cargo run --release --locked -p cornermark-video --example export_bench -- <movie> <out dir>`
//!
//! The `heavy` project's pointer (scale 1.4, pressed at each click) and clicks are drawn (V4);
//! its zooms and motion blur are V3's: until they land, the rest is background, padding, shadow
//! and rounded corners.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use cornermark_core::input::ClickEvent;
use cornermark_core::project::{
    CursorSettings, PointerSample, ProjectEdits, ProjectEvents, ProjectSource, RecordingProject, VideoBackground, VideoFill,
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
    // Swift `makeProject(heavy:)`: a pointer sample every 1/60 s, a click every 2.5 s.
    let (pw, ph) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    let at = |t: f64| (pw * (0.5 + 0.38 * (t * 1.3).sin()), ph * (0.5 + 0.35 * (t * 2.1 + 1.0).sin()));
    let pointer = (0..=(duration * 60.0) as usize)
        .map(|k| {
            let t = k as f64 / 60.0;
            let (x, y) = at(t);
            PointerSample { t, x, y }
        })
        .collect();
    let clicks = (0..)
        .map(|k| 1.0 + 2.5 * f64::from(k))
        .take_while(|&t| t < duration)
        .map(|t| {
            let (x, y) = at(t);
            ClickEvent { t, x, y }
        })
        .collect();
    let edits = ProjectEdits {
        cursor: CursorSettings { scale: 1.4, presses_on_click: true, ..CursorSettings::default() },
        clips: vec![cornermark_core::clip_timeline::Clip { start: 0.0, end: duration }],
        background: VideoBackground {
            fill: VideoFill::Gradient(2),
            padding: 64.0,
            shadow: 50.0,
            corner_radius: 14.0,
            ..VideoBackground::default()
        },
        ..ProjectEdits::default()
    };
    let project = RecordingProject::new(source, ProjectEvents::new(pointer, clicks, Vec::new()), edits);
    std::fs::create_dir_all(out).unwrap();
    let output = out.join("out-heavy-rust.mp4");
    let (wall, cpu) = (Instant::now(), cornermark_platform::process_cpu_time().unwrap_or_default());
    let gpu = Gpu::new().expect("a GPU");
    let report =
        export::export(&gpu, &project, movie.parent().unwrap(), ExportSettings::default(), &output, &|_| {}, &AtomicBool::new(false))
            .expect("exported");
    let (wall, cpu) = (wall.elapsed().as_secs_f64(), (cornermark_platform::process_cpu_time().unwrap_or_default() - cpu).as_secs_f64());
    println!(
        "scenario=heavy-v4 wall_s={wall:.3} rt_factor={:.3} cpu_s={cpu:.3} avg_cores={:.2} frames={} size={}x{} bytes={} audio={} gpu=\"{}\" out={}",
        duration / wall,
        cpu / wall,
        report.frames_written,
        report.plan.width,
        report.plan.height,
        report.bytes,
        report.has_audio,
        report.gpu,
        output.display()
    );
}
