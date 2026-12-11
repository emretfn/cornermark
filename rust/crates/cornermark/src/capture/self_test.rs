//! `cornermark --capture-self-test <report>`: the real Capture boundary checked against a window
//! this process opens itself (spec #64's permission rules). Run it as the bundled app
//! (`rust/scripts/check-real-capture.sh`), so Screen Recording is the one granted to Cornermark Dev.
//!
//! - Without Screen Recording it writes `SKIPPED …` and stops: the permission is only read
//!   (`CGPreflightScreenCaptureAccess`), never asked for, so no prompt opens.
//! - Otherwise it opens a window of four known colours and an overlay excluded from capture,
//!   pictures the window alone through a single-window filter, and checks its pixels; it checks
//!   that the overlay asked to stay out of captures and that the system lists it as this
//!   process's own window, which every display capture filters out. No display is pictured.
//!   The picture stays in memory: only the verdict is written.

use std::path::PathBuf;
use std::time::Duration;

use cornermark_capture::{ScreenSource, SystemSource, WindowCaptureOptions, WindowSnapshot};
use cornermark_core::geometry::Rect;
use rune::{App, AppSpec, Color, Cx, El, OverlayOptions, OverlayPlacement, OverlaySpec, OverlaySupport, col, el, row};

const TITLE: &str = "Cornermark capture self-test";
const SIZE: (f32, f32) = (320.0, 200.0);
/// Top left, top right, bottom left, bottom right; inside sRGB on any display.
const QUADRANTS: [[u8; 3]; 4] = [[200, 60, 60], [60, 160, 80], [50, 90, 200], [230, 230, 230]];
const TOLERANCE: u8 = 8;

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

fn overlay_view(_: &(), _: &mut Cx<()>) -> El {
    el().w_full().h_full().fill(Color { r: 1.0, g: 0.0, b: 1.0, a: 1.0 })
}

/// Runs the check and writes its verdict to `report`. Returns when the window has closed.
pub fn run(report: PathBuf) {
    let write = |text: &str| {
        let _ = std::fs::write(&report, text);
        eprintln!("{}", text.trim_end());
    };
    if !cornermark_platform::screen_capture_allowed() {
        write("SKIPPED: Screen Recording is not granted to this app. Nothing was captured and nothing was asked.\n");
        return;
    }
    let mut app = App::new(AppSpec::new(TITLE, SIZE, || (), view));
    let overlay = app.overlay(
        OverlaySpec::new("Cornermark self-test overlay", (80.0, 40.0), overlay_view).options(OverlayOptions {
            placement: Some(OverlayPlacement::Rect { x: 40.0, y: 40.0, width: 80.0, height: 40.0 }),
            exclude_from_capture: true,
            ..Default::default()
        }),
        (),
    );
    overlay.show();
    let handle = app.handle();
    let app = app.on_ready(move |_| {
        let (handle, overlay, report) = (handle.clone(), overlay.clone(), report.clone());
        std::thread::spawn(move || {
            // Let the window and overlay reach the window server.
            std::thread::sleep(Duration::from_millis(1200));
            let (number, exclusion) = (overlay.window_number(), overlay.capture_exclusion());
            let verdict =
                std::panic::catch_unwind(move || check(number, exclusion)).unwrap_or_else(|_| "FAIL: the check panicked\n".to_owned());
            let _ = std::fs::write(&report, &verdict);
            eprintln!("{}", verdict.trim_end());
            handle.quit();
        });
    });
    app.run();
}

fn check(overlay_number: Option<u32>, exclusion: OverlaySupport) -> String {
    let mut lines = Vec::new();
    let mut ok = true;
    let windows = match cornermark_platform::screen::windows() {
        Ok(w) => w,
        Err(e) => return format!("FAIL: the window list could not be read: {e:?}\n"),
    };
    let Some(own) = windows.iter().find(|w| w.own && w.title == TITLE) else {
        return format!("FAIL: the self-test window is not in the system's list ({} windows)\n", windows.len());
    };
    let target = WindowSnapshot {
        id: own.id,
        title: own.title.clone(),
        app_name: own.app_name.clone(),
        frame: Rect::new(own.frame[0], own.frame[1], own.frame[2], own.frame[3]),
    };
    // macOS lists a process's own windows even when it may not capture; with no display shared,
    // Screen Recording is not in effect for this process, whatever the preflight read said.
    let shared = cornermark_platform::screen::shared_display_count().unwrap_or(0);
    let mut skipped = false;
    let capture = if shared == 0 {
        skipped = true;
        Err(cornermark_capture::CaptureFailure::PermissionDenied)
    } else {
        SystemSource.window_image(&target, WindowCaptureOptions { include_shadow: false })
    };
    match capture {
        Err(cornermark_capture::CaptureFailure::PermissionDenied) => {
            skipped = true;
            lines.push("SKIPPED window capture: ScreenCaptureKit shares no display with this app, so Screen Recording is not in effect for Cornermark Dev (the preflight read said granted). Nothing was pictured.".into());
        }
        Err(e) => {
            ok = false;
            lines.push(format!("FAIL window capture: {e}"));
        }
        Ok(image) => {
            let (w, h) = (f64::from(image.width()), f64::from(image.height()));
            let scale = w / f64::from(SIZE.0);
            let content_h = f64::from(SIZE.1) * scale;
            // The title bar is on top; the content's quadrants are measured from the bottom.
            let points = [(0.25, 0.75), (0.75, 0.75), (0.25, 0.25), (0.75, 0.25)];
            let mut wrong = Vec::new();
            for (i, (fx, fy)) in points.iter().enumerate() {
                let x = (w * fx) as u32;
                let y = (h - content_h * fy) as u32;
                let px = image.pixel(x, y.min(image.height() - 1));
                let want = QUADRANTS[i];
                if (0..3).any(|c| px[c].abs_diff(want[c]) > TOLERANCE) || px[3] != 255 {
                    wrong.push(format!("quadrant {i}: {:?} instead of {want:?}", &px[..3]));
                }
            }
            if wrong.is_empty() {
                lines.push(format!("PASS window capture: {}x{} pixels at {scale}x, all four colours match", image.width(), image.height()));
            } else {
                ok = false;
                lines.push(format!("FAIL window capture: {}", wrong.join("; ")));
            }
        }
    }
    match overlay_number {
        Some(n) if windows.iter().any(|w| w.id == n && w.own) => {
            lines.push(format!("PASS exclusion: overlay window {n} is listed as this app's own, so display captures filter it out"))
        }
        Some(n) => {
            ok = false;
            lines.push(format!("FAIL exclusion: overlay window {n} is not listed as this app's own"));
        }
        None => {
            ok = false;
            lines.push("FAIL exclusion: the overlay has no window number".into());
        }
    }
    if matches!(exclusion, OverlaySupport::Requested | OverlaySupport::Supported) {
        lines.push(format!("PASS exclusion: the overlay asked the system to stay out of captures ({exclusion:?})"));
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
