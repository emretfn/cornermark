//! `cornermark --record-self-test <report>`: the real recording pipeline (ScreenCaptureKit stream →
//! VideoToolbox) checked against a window this process opens itself (spec #64's permission rules).
//! Run it as the bundled app (`rust/scripts/check-real-recording.sh`), so Screen Recording is the
//! one granted to Cornermark Dev.
//!
//! - Without Screen Recording (or with it not in effect: no display shared) it writes `SKIPPED …`
//!   and films nothing. The permission is only read, never asked for, so no prompt opens.
//! - Otherwise it opens a window of four known colours and the recording control bar's kind of
//!   overlay (excluded from capture), records the window alone through a single-window stream for
//!   about a second into a scratch MP4, decodes it, checks the frames' size and colours and the
//!   CPU this process used while recording, then deletes the file. Only the verdict is written.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cornermark_platform::media;
use cornermark_record::{Recorder, RecordingOptions, RecordingTarget, ScreenFrameSource, SystemEncoders};
use rune::{App, AppSpec, Color, Cx, El, OverlayOptions, OverlayPlacement, OverlaySpec, OverlaySupport, col, el, row};

const TITLE: &str = "Cornermark recording self-test";
const SIZE: (f32, f32) = (320.0, 200.0);
/// Top left, top right, bottom left, bottom right.
const QUADRANTS: [[u8; 3]; 4] = [[200, 60, 60], [60, 160, 80], [50, 90, 200], [230, 230, 230]];
/// H.264 and its colour conversion move a flat colour a little more than a still capture does.
const TOLERANCE: u8 = 16;
/// How long the window is recorded.
const RECORDED: Duration = Duration::from_millis(1200);

fn color(c: [u8; 3]) -> Color {
    Color { r: f32::from(c[0]) / 255.0, g: f32::from(c[1]) / 255.0, b: f32::from(c[2]) / 255.0, a: 1.0 }
}

fn view(_: &(), _: &mut Cx<()>) -> El {
    let half = |c| el().grow(1.0).h_full().fill(color(c));
    col()
        .w_full()
        .h_full()
        .child(row().w_full().grow(1.0).child(half(QUADRANTS[0])).child(half(QUADRANTS[1])))
        .child(row().w_full().grow(1.0).child(half(QUADRANTS[2])).child(half(QUADRANTS[3])))
}

fn bar_view(_: &(), _: &mut Cx<()>) -> El {
    el().w_full().h_full().fill(Color { r: 1.0, g: 0.0, b: 1.0, a: 1.0 })
}

/// Runs the check and writes its verdict to `report`. Returns when the window has closed.
pub fn run(report: PathBuf) {
    let write = |text: &str| {
        let _ = std::fs::write(&report, text);
        eprintln!("{}", text.trim_end());
    };
    if !cornermark_platform::screen_capture_allowed() {
        return write("SKIPPED: Screen Recording is not granted to this app. Nothing was recorded and nothing was asked.\n");
    }
    let mut app = App::new(AppSpec::new(TITLE, SIZE, || (), view));
    let bar = app.overlay(
        OverlaySpec::new("Cornermark recording self-test bar", (80.0, 36.0), bar_view).options(OverlayOptions {
            placement: Some(OverlayPlacement::Rect { x: 40.0, y: 40.0, width: 80.0, height: 36.0 }),
            ..super::controls::overlay_options()
        }),
        (),
    );
    bar.show();
    let handle = app.handle();
    let app = app.on_ready(move |_| {
        let (handle, bar, report) = (handle.clone(), bar.clone(), report.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            let (number, exclusion) = (bar.window_number(), bar.capture_exclusion());
            let verdict =
                std::panic::catch_unwind(move || check(number, exclusion)).unwrap_or_else(|_| "FAIL: the check panicked\n".to_owned());
            let _ = std::fs::write(&report, &verdict);
            eprintln!("{}", verdict.trim_end());
            handle.quit();
        });
    });
    app.run();
}

/// This process's CPU time so far (user + system).
fn cpu_time() -> Option<Duration> {
    cornermark_platform::process_cpu_time()
}

fn check(bar_number: Option<u32>, exclusion: OverlaySupport) -> String {
    let mut lines = Vec::new();
    let mut ok = true;
    let windows = match cornermark_platform::screen::windows() {
        Ok(w) => w,
        Err(e) => return format!("FAIL: the window list could not be read: {e:?}\n"),
    };
    let Some(own) = windows.iter().find(|w| w.own && w.title == TITLE) else {
        return format!("FAIL: the self-test window is not in the system's list ({} windows)\n", windows.len());
    };
    let mut skipped = false;
    if cornermark_platform::screen::shared_display_count().unwrap_or(0) == 0 {
        skipped = true;
        lines.push("SKIPPED window recording: ScreenCaptureKit shares no display with this app, so Screen Recording is not in effect for Cornermark Dev. Nothing was recorded.".into());
    } else {
        let dir = std::env::temp_dir().join(format!("cornermark-record-self-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("window.mp4");
        let options = RecordingOptions { fps: 60, ..RecordingOptions::default() };
        let source = ScreenFrameSource::new(RecordingTarget::Window(own.id), options);
        let mut recorder = Recorder::new(Box::new(source), Arc::new(SystemEncoders), &path, 0.2);
        let (cpu_before, wall) = (cpu_time(), Instant::now());
        let result = recorder.start(Arc::new(|e| crate::log::error(&format!("self-test stream ended: {e}")))).and_then(|()| {
            std::thread::sleep(RECORDED);
            recorder.stop()
        });
        let cpu = cpu_before.zip(cpu_time()).map(|(a, b)| (b - a).as_secs_f64() / wall.elapsed().as_secs_f64() * 100.0);
        match result {
            Err(e) => {
                ok = false;
                lines.push(format!("FAIL window recording: {e}"));
            }
            Ok(report) => {
                let mut first = None;
                let decoded = media::read_video(&path, &mut |_, f| {
                    first.get_or_insert_with(|| f.clone());
                });
                match (decoded, first) {
                    (Ok(info), Some(frame)) => {
                        let (w, h) = (f64::from(frame.width), f64::from(frame.height));
                        let content_h = f64::from(SIZE.1) * w / f64::from(SIZE.0);
                        let points = [(0.25, 0.75), (0.75, 0.75), (0.25, 0.25), (0.75, 0.25)];
                        let mut wrong = Vec::new();
                        for (i, (fx, fy)) in points.iter().enumerate() {
                            let (x, y) = ((w * fx) as u32, ((h - content_h * fy) as u32).min(frame.height - 1));
                            let [b, g, r, _] = frame.pixel(x, y);
                            let want = QUADRANTS[i];
                            if [r, g, b].iter().zip(want).any(|(got, want)| got.abs_diff(want) > TOLERANCE) {
                                wrong.push(format!("quadrant {i}: {:?} instead of {want:?}", [r, g, b]));
                            }
                        }
                        if wrong.is_empty() && !info.frame_times_ns.is_empty() {
                            lines.push(format!(
                                "PASS window recording: {} frames, {}x{}, {:.2} s, dropped {}; all four colours match",
                                info.frame_times_ns.len(),
                                info.width,
                                info.height,
                                info.duration_ns as f64 / 1e9,
                                report.video.frames_dropped
                            ));
                        } else {
                            ok = false;
                            lines.push(format!("FAIL window recording: {}", wrong.join("; ")));
                        }
                    }
                    (Err(e), _) => {
                        ok = false;
                        lines.push(format!("FAIL window recording: the file does not decode: {e}"));
                    }
                    (Ok(_), None) => {
                        ok = false;
                        lines.push("FAIL window recording: the file has no frames".into());
                    }
                }
            }
        }
        if let Some(cpu) = cpu {
            lines.push(format!(
                "INFO recording CPU: {cpu:.1}% of one core for this process while a {}x{} window was recorded",
                own.frame[2], own.frame[3]
            ));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    match bar_number {
        Some(n) if windows.iter().any(|w| w.id == n && w.own) => lines
            .push(format!("PASS exclusion: the control bar's window {n} belongs to this app, which every display recording leaves out")),
        _ => {
            ok = false;
            lines.push("FAIL exclusion: the control bar is not listed as this app's own window".into());
        }
    }
    if matches!(exclusion, OverlaySupport::Requested | OverlaySupport::Supported) {
        lines.push(format!("PASS exclusion: the control bar asked the system to stay out of captures ({exclusion:?})"));
    } else {
        ok = false;
        lines.push(format!("FAIL exclusion: capture exclusion is {exclusion:?}"));
    }
    let head = if !ok {
        "FAIL"
    } else if skipped {
        "SKIPPED"
    } else {
        "PASS"
    };
    format!("{head}\n{}\n", lines.join("\n"))
}
