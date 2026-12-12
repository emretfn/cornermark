//! The export pipeline end to end (spec #64 seam 2): a synthetic project through the GPU
//! compositor and the system's real H.264 encoder into an MP4, decoded back and checked.

mod support;

use std::sync::atomic::AtomicBool;

use cornermark_core::project::{VideoAspect, VideoFill};
use cornermark_core::video_export::{ExportPlan, ExportQuality, ExportResolution, ExportSettings};
use cornermark_platform::media;
use cornermark_video::export::{ExportError, export};
use cornermark_video::{Gpu, Placement};

fn gpu() -> Gpu {
    Gpu::new().expect("a GPU (Metal, D3D12 or WARP)")
}

#[test]
fn an_exported_project_plays_the_kept_clips_in_order_on_its_background() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    // 2 s at 30 fps; the clips keep 0–0.5 s and 1.0–1.5 s, so the video is 1 s, 30 frames.
    let Some(mut project) = support::project(&folder, 320, 180, 30, 60, &[(0.0, 0.5), (1.0, 1.5)]) else { return };
    project.edits.background.fill = VideoFill::Gradient(5);
    project.edits.background.padding = 24.0;
    project.edits.background.aspect = VideoAspect::Ratio { width: 1, height: 1 };
    let output = dir.path().join("out.mp4");
    let settings = ExportSettings { resolution: ExportResolution::Original, quality: ExportQuality::High };
    let report = export(&gpu(), &project, &folder, settings, &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    let plan = ExportPlan::new(&project, settings, None);
    assert_eq!((plan.width, plan.height, plan.frame_count), (368, 368, 30));
    assert_eq!(report.frames_written, 30);
    assert!(output.exists() && report.bytes > 0);
    assert!((report.duration - 1.0).abs() < 0.02, "{}", report.duration);

    let placement = Placement::new(&project, 368, 368);
    let f = placement.frame();
    let area = (f.min_x(), f.min_y(), f.width(), f.height());
    let mut numbers = Vec::new();
    let mut corner = None;
    let info = media::read_video(&output, &mut |_, frame| {
        numbers.push(support::number_in(frame, area));
        corner.get_or_insert(frame.pixel(4, 4));
    })
    .unwrap();
    assert_eq!((info.width, info.height), (368, 368));
    let want: Vec<Option<u32>> = (0..15).chain(30..45).map(Some).collect();
    assert_eq!(numbers, want);
    // The corner shows the gradient, not black, and the frame shows the source's colour.
    let corner = corner.unwrap();
    assert!(corner[0..3].iter().any(|&c| c > 60), "corner {corner:?}");
}

#[test]
fn a_smaller_size_scales_the_video_and_keeps_the_frames() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(project) = support::project(&folder, 640, 360, 30, 15, &[]) else { return };
    let output = dir.path().join("small.mp4");
    let settings = ExportSettings { resolution: ExportResolution::ShortSide(180), quality: ExportQuality::Low };
    let report = export(&gpu(), &project, &folder, settings, &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    assert_eq!((report.plan.width, report.plan.height), (320, 180));
    let mut numbers = Vec::new();
    media::read_video(&output, &mut |_, frame| numbers.push(support::number_in(frame, (0.0, 0.0, 320.0, 180.0)))).unwrap();
    assert_eq!(numbers, (0..15).map(Some).collect::<Vec<_>>());
}

#[test]
fn the_recorded_sound_is_mixed_in_and_cut_like_the_picture() {
    use cornermark_platform::audio::{AacWriter, AudioSettings, read_audio};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut project) = support::project(&folder, 320, 180, 30, 60, &[(1.0, 2.0)]) else { return };
    // A Microphone track: silence for the first second, a 440 Hz tone for the second.
    let settings = AudioSettings { rate: 48_000, channels: 1, bit_rate: 96_000, real_time: false, fragment_seconds: None };
    let mut mic = AacWriter::create(&folder.join("mic.m4a"), &settings).unwrap();
    let samples: Vec<f32> =
        (0..96_000).map(|i| if i < 48_000 { 0.0 } else { (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5 }).collect();
    mic.append(&samples).unwrap();
    mic.finish().unwrap();
    project.source.microphone = Some("mic.m4a".into());
    let output = dir.path().join("sound.mp4");
    let report = export(&gpu(), &project, &folder, ExportSettings::default(), &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    assert!(report.has_audio);
    let sound = read_audio(&output).expect("a sound track");
    let left = &sound.channels[0];
    assert!((left.len() as f64 / sound.rate - 1.0).abs() < 0.05, "{} s", left.len() as f64 / sound.rate);
    // The clip kept the tone's second, so the export is loud from start to end.
    let rms = |s: &[f32]| (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
    let n = left.len();
    assert!(rms(&left[n / 10..n / 2]) > 0.1 && rms(&left[n / 2..n * 9 / 10]) > 0.1, "rms {}", rms(left));
}

#[test]
fn a_cancelled_export_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(project) = support::project(&folder, 320, 180, 30, 30, &[]) else { return };
    let output = dir.path().join("cancelled.mp4");
    let cancel = AtomicBool::new(false);
    let result = export(&gpu(), &project, &folder, ExportSettings::default(), &output, &|f| {
        if f > 0.2 {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }, &cancel);
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    assert!(!output.exists());
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "only the project is left: {left:?}");
}

#[test]
fn a_project_without_its_video_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let project = cornermark_core::project::RecordingProject::default();
    let result = export(&gpu(), &project, dir.path(), ExportSettings::default(), &dir.path().join("x.mp4"), &|_| {}, &AtomicBool::new(false));
    assert!(matches!(result, Err(ExportError::NoVideo)), "{result:?}");
}
