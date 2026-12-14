//! The Voice cleanup benchmark (docs/perf-report.md; Swift `HarnessExport voice`): cleans a
//! microphone file with a new recording's Voice cleanup (Low cut, Noise removal, Noise gate,
//! Leveling, as `VoiceCleanupRenderer.render`) into an AAC `.m4a` and prints one line like Swift's.
//! `--no-noise-removal` turns Noise removal off. Release build:
//!
//! `cargo run --release --locked -p cornermark-video --example voice_bench -- <mic file> <out.m4a> [--no-noise-removal]`

use std::path::Path;
use std::time::Instant;

use cornermark_record::voice;
use cornermark_video::voice_cache;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, out) = (Path::new(&args[0]), Path::new(&args[1]));
    let mut settings = voice::recording_cleanup();
    settings.noise_removal_on = !args.iter().any(|a| a == "--no-noise-removal");
    let (wall, cpu) = (Instant::now(), cornermark_platform::process_cpu_time().unwrap_or_default());
    let track = cornermark_platform::audio::read_audio(input).expect("a sound file");
    let cleaned = voice::render(&track.channels, track.rate, &settings, voice::system_noise_removal(), &|| false).expect("cleaned");
    voice_cache::write(out, &cleaned.channels, track.rate).expect("written");
    let (wall, cpu) = (wall.elapsed().as_secs_f64(), (cornermark_platform::process_cpu_time().unwrap_or_default() - cpu).as_secs_f64());
    let seconds = track.channels.first().map_or(0, Vec::len) as f64 / track.rate;
    println!(
        "scenario=voice noise_removal={} unavailable={} wall_s={wall:.3} cpu_s={cpu:.3} seconds={seconds:.2} rate={} channels={}",
        settings.noise_removal_on,
        cleaned.report.noise_removal_unavailable,
        track.rate,
        track.channels.len()
    );
}
