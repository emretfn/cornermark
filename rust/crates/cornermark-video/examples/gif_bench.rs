//! The GIF benchmark (docs/perf-report.md; Swift `HarnessExport gif`): converts a movie to a GIF
//! at the app's standard options (15 fps, longest side 960) and prints one line like Swift's.
//! Release build:
//!
//! `cargo run --release --locked -p cornermark-video --example gif_bench -- <movie> <out.gif>`

use std::path::Path;
use std::time::Instant;

use cornermark_record::gif::{self, GifOptions};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (movie, out) = (Path::new(&args[0]), Path::new(&args[1]));
    let (wall, cpu) = (Instant::now(), cornermark_platform::process_cpu_time().unwrap_or_default());
    let report = gif::convert(movie, out, &GifOptions::new(15, 960), None).expect("a GIF");
    let (wall, cpu) = (wall.elapsed().as_secs_f64(), (cornermark_platform::process_cpu_time().unwrap_or_default() - cpu).as_secs_f64());
    println!(
        "scenario=gif wall_s={wall:.3} cpu_s={cpu:.3} frames={} size={}x{} seconds={:.2} bytes={}",
        report.frames, report.width, report.height, report.duration, report.bytes
    );
}
