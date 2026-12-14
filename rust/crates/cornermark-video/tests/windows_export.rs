//! The video editor's export on Windows (W4): the compositor on Direct3D 12 (WARP on a GPU-less
//! runner), Media Foundation's H.264 encoder (a hardware one where the machine has it, Microsoft's
//! software encoder otherwise), and the file decoded back through Media Foundation. Synthetic
//! projects only; nothing is captured. Windows only: the same checks on macOS are `export.rs`.
#![cfg(windows)]

mod support;

use std::sync::atomic::AtomicBool;

use cornermark_core::project::{VideoAspect, VideoFill};
use cornermark_core::video_export::{ExportQuality, ExportResolution, ExportSettings};
use cornermark_platform::media::{self, BgraFrame};
use cornermark_video::export::{self, export};
use cornermark_video::{Gpu, Placement};

/// A framed look: gradient fill, padding, rounded corners and a shadow around the recording.
fn framed(folder: &std::path::Path, frames: u32) -> Option<cornermark_core::project::RecordingProject> {
    let mut project = support::project(folder, 320, 180, 30, frames, &[])?;
    project.edits.background.fill = VideoFill::Gradient(3);
    project.edits.background.padding = 24.0;
    project.edits.background.corner_radius = 12.0;
    project.edits.background.aspect = VideoAspect::Ratio { width: 16, height: 10 };
    Some(project)
}

/// Mean absolute difference per colour value between a decoded frame and the compositor's RGBA.
fn difference(decoded: &BgraFrame, drawn: &cornermark_render::Image) -> f64 {
    assert_eq!((decoded.width, decoded.height), (drawn.width(), drawn.height()));
    let mut sum = 0u64;
    for y in 0..decoded.height {
        for x in 0..decoded.width {
            let [b, g, r, _] = decoded.pixel(x, y);
            let i = ((y * drawn.width() + x) * 4) as usize;
            let want = &drawn.rgba()[i..i + 3];
            sum += u64::from(r.abs_diff(want[0])) + u64::from(g.abs_diff(want[1])) + u64::from(b.abs_diff(want[2]));
        }
    }
    sum as f64 / (u64::from(decoded.width) * u64::from(decoded.height) * 3) as f64
}

/// Exports `project` with `gpu` and checks every decoded frame: the right picture number, and
/// the same pixels the compositor draws for that moment (H.264 at High quality loses a little).
fn exports_what_the_compositor_draws(gpu: &Gpu, frames: u32) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(project) = framed(&folder, frames) else { return };
    let output = dir.path().join("out.mp4");
    let settings = ExportSettings { resolution: ExportResolution::Original, quality: ExportQuality::High };
    let report = export(gpu, &project, &folder, settings, &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    eprintln!(
        "exported {} frames {}×{} on {} in {:.2} s",
        report.frames_written, report.plan.width, report.plan.height, report.gpu, report.render_seconds
    );
    assert_eq!(report.frames_written, i64::from(frames));
    assert!((report.duration - f64::from(frames) / 30.0).abs() < 0.02, "duration {}", report.duration);

    let (w, h) = (report.plan.width as u32, report.plan.height as u32);
    let f = Placement::new(&project, w, h).frame();
    let area = (f.min_x(), f.min_y(), f.width(), f.height());
    let mut decoded = Vec::new();
    let info = media::read_video(&output, &mut |_, frame| decoded.push(frame.clone())).expect("the export decodes");
    assert_eq!((info.width, info.height), (w, h));
    let numbers: Vec<Option<u32>> = decoded.iter().map(|frame| support::number_in(frame, area)).collect();
    assert_eq!(numbers, (0..frames).map(Some).collect::<Vec<_>>(), "every picture once, in order");
    for n in [0, frames / 2, frames - 1] {
        let drawn = export::frame(gpu, &project, &folder, f64::from(n) / 30.0).expect("a frame");
        let d = difference(&decoded[n as usize], &drawn);
        assert!(d < 4.0, "frame {n}: the decoded picture differs from the drawn one by {d:.2} on average");
    }
}

#[test]
fn the_compositor_draws_with_direct3d_12() {
    let gpu = Gpu::new().expect("a Direct3D 12 adapter (hardware, or WARP)");
    assert!(gpu.name.contains("Dx12"), "{}", gpu.name);
}

#[test]
fn an_export_decodes_to_the_frames_the_compositor_drew() {
    exports_what_the_compositor_draws(&Gpu::new().expect("a GPU"), 20);
}

/// What a machine without a usable GPU does: the compositor on WARP, Microsoft's software
/// encoder behind the sink writer when there is no hardware one.
#[test]
fn the_software_adapter_exports_too() {
    let gpu = Gpu::software().expect("Direct3D 12 WARP");
    assert!(gpu.name.contains("Dx12"), "{}", gpu.name);
    exports_what_the_compositor_draws(&gpu, 12);
}
