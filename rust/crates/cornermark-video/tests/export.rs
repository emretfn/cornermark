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
    let result = export(
        &gpu(),
        &project,
        &folder,
        ExportSettings::default(),
        &output,
        &|f| {
            if f > 0.2 {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
        &cancel,
    );
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    assert!(!output.exists());
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "only the project is left: {left:?}");
}

#[test]
fn a_project_without_its_video_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let project = cornermark_core::project::RecordingProject::default();
    let result =
        export(&gpu(), &project, dir.path(), ExportSettings::default(), &dir.path().join("x.mp4"), &|_| {}, &AtomicBool::new(false));
    assert!(matches!(result, Err(ExportError::NoVideo)), "{result:?}");
}

/// A screen recording gets a frame only when the screen changes, so a clip can start long after
/// the frame it shows (Swift `testAClipStartingInAStillStretchShowsTheFrameBeforeIt`).
#[test]
fn a_clip_starting_in_a_still_stretch_shows_the_frame_before_it() {
    use cornermark_core::clip_timeline::Clip;
    use cornermark_core::project::{ProjectFile, ProjectSource, RecordingProject};
    use cornermark_platform::media::{BgraFrame, Mp4Writer, Pixels, VideoSettings};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("still.cornermarkvideo");
    std::fs::create_dir_all(&folder).unwrap();
    let settings = VideoSettings { width: 320, height: 180, fps: 30, bit_rate: 2_000_000, real_time: false, fragment_seconds: None };
    let Ok(mut writer) = Mp4Writer::create(&folder.join(ProjectFile::VIDEO), &settings) else { return };
    for (t, level) in [(0.0, 0u8), (0.1, 80), (0.9, 160)] {
        while !writer.is_ready() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        writer.append(&Pixels::Bgra(BgraFrame::packed(320, 180, vec![level; 320 * 180 * 4])), (t * 1e9) as i64).unwrap();
    }
    writer.finish(1_000_000_000).unwrap();
    let mut project = RecordingProject::new(
        ProjectSource {
            pixel_width: 320,
            pixel_height: 180,
            point_width: 160.0,
            point_height: 90.0,
            fps: 30,
            duration: 1.0,
            ..ProjectSource::default()
        },
        Default::default(),
        Default::default(),
    );
    project.edits.clips = vec![Clip { start: 0.5, end: 1.0 }];
    let out = dir.path().join("still.mp4");
    export(&gpu(), &project, &folder, ExportSettings::default(), &out, &|_| {}, &AtomicBool::new(false)).expect("exported");
    let mut shown = Vec::new();
    media::read_video(&out, &mut |_, f| shown.push(i32::from(f.pixel(160, 90)[1]))).unwrap();
    assert_eq!(shown.len(), 15);
    assert!((shown[0] - 80).abs() <= 4, "at 0.5 s the screen still shows the frame from 0.1 s: {shown:?}");
    assert!((shown[11] - 80).abs() <= 4, "source 0.867 s is still the 0.1 s frame: {shown:?}");
    assert!((shown[12] - 160).abs() <= 4, "source 0.9 s is the new frame: {shown:?}");
}

/// Swift `VideoImport`: a video file becomes a project beside nothing it changes, and exports.
#[test]
fn a_video_file_becomes_a_project_that_exports() {
    use cornermark_core::project::{Origin, ProjectFile};
    use cornermark_video::import::{ImportError, make_project};
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.cornermarkvideo");
    if support::project(&made, 320, 180, 30, 15, &[]).is_none() {
        return;
    }
    let movie = dir.path().join("Clip.mp4");
    std::fs::copy(made.join(ProjectFile::VIDEO), &movie).unwrap();
    let saves = dir.path().join("saves");
    let (folder, project) = make_project(&movie, &saves).expect("imported");
    assert_eq!(folder, saves.join("Clip.cornermarkvideo"));
    assert_eq!(project.source.origin, Origin::File);
    assert_eq!((project.source.pixel_width, project.source.pixel_height, project.source.fps), (320, 180, 30));
    assert!((project.source.duration - 0.5).abs() < 0.02, "{}", project.source.duration);
    assert_eq!(ProjectFile::read(&folder).unwrap(), project);
    assert!(movie.exists(), "the original stays");
    let (second, _) = make_project(&movie, &saves).unwrap();
    assert_eq!(second, saves.join("Clip 2.cornermarkvideo"));
    let out = dir.path().join("clip-export.mp4");
    export(&gpu(), &project, &folder, ExportSettings::default(), &out, &|_| {}, &AtomicBool::new(false)).expect("exported");
    assert_eq!(make_project(&dir.path().join("notes.txt"), &saves), Err(ImportError::NotAVideo));

    // Stored turned on its side (the track's matrix a quarter turn): refused, as the preview and
    // the export would show it sideways (Swift `VideoImportError.turned`).
    let turned = dir.path().join("Turned.mov");
    let mut bytes = std::fs::read(&movie).unwrap();
    let at = bytes.windows(4).position(|w| w == b"tkhd").expect("a track header");
    let times = if bytes[at + 4] == 1 { 32 } else { 20 };
    let matrix = at + 8 + times + 16;
    for (i, v) in [0u32, 0x0001_0000, 0, 0xFFFF_0000, 0].into_iter().enumerate() {
        bytes[matrix + i * 4..matrix + i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    std::fs::write(&turned, bytes).unwrap();
    assert_eq!(make_project(&turned, &saves), Err(ImportError::Turned));
    assert!(!saves.join("Turned.cornermarkvideo").exists(), "nothing is made");
}

#[test]
fn a_zoom_closes_in_on_the_picture_and_its_moves_are_motion_blurred() {
    use cornermark_core::project::{MotionBlurScope, Zoom, ZoomMode, ZoomPoint};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    // 2 s at 30 fps; a manual zoom over the source's left half from 0.2 s to 1.8 s.
    let Some(mut project) = support::project(&folder, 320, 180, 30, 60, &[]) else { return };
    project.edits.zooms = vec![Zoom { mode: ZoomMode::Manual, center: ZoomPoint { x: 0.25, y: 0.5 }, ..Zoom::new(0.2, 1.8) }];
    let settings = ExportSettings { resolution: ExportResolution::Original, quality: ExportQuality::High };
    let output = dir.path().join("zoom.mp4");
    let report = export(&gpu(), &project, &folder, settings, &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    // Moves of 0.78 s each way at 30 fps: about 23 frames in, 23 out, the hold between them sharp.
    assert!((40..=50).contains(&report.blurred_frames), "{} blurred", report.blurred_frames);
    // Output x = 200 shows source block 6 whole, and source block 3 at 2× on the left half.
    // Frame 30 (1.0 s, the hold) is 0b0000011110: block 6 white, block 3 black. Frame 59
    // (after the zoom) is 0b0000111011: block 6 white.
    let mut probe = Vec::new();
    media::read_video(&output, &mut |_, frame| probe.push(frame.pixel(200, 90))).unwrap();
    assert!(probe[30][0..3].iter().all(|&c| c < 60), "zoomed in: {:?}", probe[30]);
    assert!(probe[59][0..3].iter().all(|&c| c > 200), "whole again: {:?}", probe[59]);

    project.edits.motion_blur.scope = MotionBlurScope::Off;
    let sharp = export(&gpu(), &project, &folder, settings, &dir.path().join("sharp.mp4"), &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(sharp.blurred_frames, 0);
}
