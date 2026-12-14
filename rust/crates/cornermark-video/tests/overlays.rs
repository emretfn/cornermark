//! The pointer and the camera bubble in what the editor writes (V4): an exported frame (Swift
//! `VideoExporter.frame`, Export Current Frame as Image) and a whole export, through the real
//! decoders and encoder. The overlays' looks are matched to Swift's in `golden_frames.rs`.

mod support;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use cornermark_core::project::{CursorStyle, PointerSample, ProjectFile, RecordingProject, VideoFill};
use cornermark_core::video_export::ExportSettings;
use cornermark_platform::media::{self, BgraFrame, Mp4Writer, Pixels, VideoSettings};
use cornermark_video::Gpu;
use cornermark_video::export::{ExportError, export, frame};

fn gpu() -> Gpu {
    Gpu::new().expect("a GPU (Metal, D3D12 or WARP)")
}

/// A 320 × 180 project of 1 s at 30 fps whose recording fills the video, with the pointer still
/// at (100, 20): a black arrow at twice the size.
fn project(folder: &Path) -> Option<RecordingProject> {
    let mut p = support::project(folder, 320, 180, 30, 30, &[])?;
    p.edits.background.fill = VideoFill::None;
    p.events.pointer = vec![PointerSample { t: 0.0, x: 100.0, y: 20.0 }];
    p.edits.cursor.style = CursorStyle::Black;
    p.edits.cursor.scale = 2.0;
    Some(p)
}

/// A camera file of 30 plain red frames, 160 × 90.
fn camera_file(folder: &Path) {
    let settings = VideoSettings { width: 160, height: 90, fps: 30, bit_rate: 1_000_000, real_time: false, fragment_seconds: None };
    let mut writer = Mp4Writer::create(&folder.join(ProjectFile::CAMERA), &settings).unwrap();
    let red: Vec<u8> = [0u8, 0, 255, 255].repeat(160 * 90);
    for n in 0..30i64 {
        while !writer.is_ready() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        writer.append(&Pixels::Bgra(BgraFrame::packed(160, 90, red.clone())), n * 33_333_333).unwrap();
    }
    writer.finish(1_000_000_000).unwrap();
}

fn rgba_at(image: &cornermark_render::Image, x: u32, y: u32) -> [u8; 4] {
    image.pixel(x, y)
}

fn near(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tolerance)
}

/// Inside the arrow drawn at (100, 20) twice the size: (2, 9) points of its outline.
const IN_ARROW: (u32, u32) = (104, 38);
/// The middle of the default bubble (bottom left, medium circle: 54 points, 7 in).
const IN_BUBBLE: (u32, u32) = (34, 146);
/// The source's plain colour, RGB.
const SOURCE: [u8; 3] = [support::COLOUR[2], support::COLOUR[1], support::COLOUR[0]];

#[test]
fn an_exported_frame_is_the_sharp_frame_at_the_original_size_with_the_pointer() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut p) = project(&folder) else { return };
    let image = frame(&gpu(), &p, &folder, 0.5).expect("a frame");
    assert_eq!((image.width(), image.height()), (320, 180));
    let arrow = rgba_at(&image, IN_ARROW.0, IN_ARROW.1);
    assert!(near([arrow[0], arrow[1], arrow[2]], [20, 20, 20], 12), "the black arrow's fill: {arrow:?}");
    // The picture is frame 15 of the recording (the band of blocks names it).
    let bgra: Vec<u8> = image.rgba().as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let decoded = BgraFrame::packed(320, 180, bgra);
    assert_eq!(support::number_in(&decoded, (0.0, 0.0, 320.0, 180.0)), Some(15));

    p.edits.cursor.is_visible = false;
    let hidden = frame(&gpu(), &p, &folder, 0.5).unwrap();
    let under = rgba_at(&hidden, IN_ARROW.0, IN_ARROW.1);
    assert!(near([under[0], under[1], under[2]], SOURCE, 12), "no pointer when hidden: {under:?}");
    // A moment past the end is the last frame.
    assert!(frame(&gpu(), &p, &folder, 99.0).is_ok());
}

#[test]
fn a_frame_without_its_video_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(p) = project(&folder) else { return };
    std::fs::remove_file(folder.join(ProjectFile::VIDEO)).unwrap();
    assert_eq!(frame(&gpu(), &p, &folder, 0.5).err(), Some(ExportError::NoVideo));
}

#[test]
fn the_camera_file_shows_in_its_bubble_in_a_frame_and_in_the_export() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p.cornermarkvideo");
    let Some(mut p) = project(&folder) else { return };
    camera_file(&folder);
    p.source.camera = Some(ProjectFile::CAMERA.into());
    let image = frame(&gpu(), &p, &folder, 0.5).unwrap();
    let bubble = rgba_at(&image, IN_BUBBLE.0, IN_BUBBLE.1);
    assert!(near([bubble[0], bubble[1], bubble[2]], [255, 0, 0], 24), "the camera's red in the bubble: {bubble:?}");
    let corner = rgba_at(&image, 2, 178);
    assert!(near([corner[0], corner[1], corner[2]], SOURCE, 24), "outside the bubble the recording: {corner:?}");

    let output = dir.path().join("out.mp4");
    export(&gpu(), &p, &folder, ExportSettings::default(), &output, &|_| {}, &AtomicBool::new(false)).expect("exported");
    let mut seen = Vec::new();
    media::read_video(&output, &mut |_, f| {
        let [b, g, r, _] = f.pixel(IN_BUBBLE.0, IN_BUBBLE.1);
        let [ab, ag, ar, _] = f.pixel(IN_ARROW.0, IN_ARROW.1);
        seen.push((near([r, g, b], [255, 0, 0], 40), near([ar, ag, ab], [20, 20, 20], 30)));
    })
    .unwrap();
    assert_eq!(seen.len(), 30);
    assert!(seen.iter().all(|&(camera, pointer)| camera && pointer), "every frame has the bubble and the pointer: {seen:?}");

    // Hidden, or its file gone: no bubble, and the export still works.
    p.edits.camera.is_visible = false;
    let hidden = frame(&gpu(), &p, &folder, 0.5).unwrap();
    let under = rgba_at(&hidden, IN_BUBBLE.0, IN_BUBBLE.1);
    assert!(!near([under[0], under[1], under[2]], [255, 0, 0], 60), "{under:?}");
    p.edits.camera.is_visible = true;
    std::fs::remove_file(folder.join(ProjectFile::CAMERA)).unwrap();
    let gone = frame(&gpu(), &p, &folder, 0.5).unwrap();
    let under = rgba_at(&gone, IN_BUBBLE.0, IN_BUBBLE.1);
    assert!(!near([under[0], under[1], under[2]], [255, 0, 0], 60), "{under:?}");
}
