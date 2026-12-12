//! Zooms and the camera that follows the pointer (Swift `Zoom.swift`, `ZoomFollow.swift`,
//! `MotionBlur.swift`), against the Swift app's own answers in `fixtures/golden/video` and the
//! behaviour its `ZoomTests`, `ZoomFollowTests` and `MotionBlurTests` pin.

use std::path::{Path, PathBuf};

use cornermark_core::frame_state::frame_state;
use cornermark_core::project::RecordingProject;
use cornermark_core::project_json::from_json_bytes;
use serde_json::Value;

fn golden(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden").join(path)
}

fn project(name: &str) -> RecordingProject {
    from_json_bytes(&std::fs::read(golden(&format!("video/projects/{name}.project.json"))).unwrap()).unwrap()
}

const TRACKS: [&str; 8] = [
    "clips-trimmed",
    "cursor-natural",
    "cursor-smooth",
    "cursor-step",
    "full-features",
    "overlays",
    "zoom-follow",
    "zoom-manual-and-adjacent",
];

#[test]
fn every_frames_crop_is_the_swift_zoom_follow_track() {
    for name in TRACKS {
        let p = project(name);
        let track: Value = serde_json::from_slice(&std::fs::read(golden(&format!("video/tracks/{name}.json"))).unwrap()).unwrap();
        let mut worst = 0.0f64;
        for sample in track["samples"].as_array().unwrap() {
            let t = sample["t"].as_f64().unwrap();
            let want = &sample["state"]["crop"];
            let got = frame_state(&p, t).crop;
            for (g, key) in [(got.x, "x"), (got.y, "y"), (got.width, "width"), (got.height, "height")] {
                let d = (g - want[key].as_f64().unwrap()).abs();
                worst = worst.max(d);
                assert!(d < 1e-9, "{name} t={t} {key}: {g} vs {}", want[key]);
            }
        }
        eprintln!("{name}: worst crop difference {worst:e}");
    }
}

mod motion_blur {
    use super::*;
    use cornermark_core::clip_timeline::Clip;
    use cornermark_core::motion_blur::frame_samples;
    use cornermark_core::project::{
        MotionBlur, MotionBlurScope, PointerSample, ProjectEdits, ProjectEvents, ProjectSource, Zoom, ZoomMode, ZoomPoint,
    };

    fn blur(scope: MotionBlurScope, shutter_angle: f64) -> MotionBlur {
        MotionBlur { scope, shutter_angle }
    }

    /// A zoom moving in from 1 s, and a pointer crossing the area from 4 s to 5 s, then resting.
    fn project(blur: MotionBlur) -> RecordingProject {
        let pointer = (0..=60).map(|i| PointerSample { t: 4.0 + f64::from(i) / 60.0, x: 10.0 + f64::from(i) * 3.0, y: 25.0 }).collect();
        let source = ProjectSource { point_width: 200.0, point_height: 100.0, fps: 60, duration: 8.0, ..ProjectSource::default() };
        let mut zoom = Zoom::new(1.0, 3.0);
        zoom.mode = ZoomMode::Manual;
        zoom.center = ZoomPoint { x: 0.3, y: 0.3 };
        let edits = ProjectEdits { zooms: vec![zoom], motion_blur: blur, ..ProjectEdits::default() };
        RecordingProject::new(source, ProjectEvents::new(pointer, vec![], vec![]), edits)
    }

    #[test]
    fn the_blurred_frames_average_as_many_drawings_as_the_swift_apps() {
        let frames: Value = serde_json::from_slice(&std::fs::read(golden("video/frames.json")).unwrap()).unwrap();
        for f in frames.as_array().unwrap() {
            let name = f["project"].as_str().unwrap();
            let t = f["t"].as_f64().unwrap();
            let p = super::project(name);
            let plan = cornermark_core::video_export::ExportPlan::new(
                &p,
                cornermark_core::video_export::ExportSettings {
                    resolution: cornermark_core::video_export::ExportResolution::ShortSide(360),
                    ..Default::default()
                },
                None,
            );
            let across = f64::from(f["width"].as_u64().unwrap() as u32) / cornermark_core::video_export::VideoCanvas::of(&p).width
                * cornermark_core::video_export::VideoCanvas::of(&p).frame.width();
            let samples = frame_samples(&p, t, plan.fps, across);
            assert_eq!(samples.len() as u64, f["blurSamples"].as_u64().unwrap(), "{name} t={t}");
        }
    }

    #[test]
    fn a_new_project_blurs_zooms_and_the_pointer_at_half_a_frame() {
        assert_eq!(RecordingProject::default().edits.motion_blur, blur(MotionBlurScope::ZoomsAndCursor, 180.0));
        assert_eq!(MotionBlur::default().sample_count(), 8);
        assert_eq!(blur(MotionBlurScope::ZoomsAndCursor, 360.0).sample_count(), 16);
        assert_eq!(blur(MotionBlurScope::ZoomsAndCursor, 30.0).sample_count(), 2);
    }

    #[test]
    fn the_shutter_window_is_centred_on_the_frame_and_evenly_spaced() {
        let times = MotionBlur::default().sample_times(2.0, 60, None);
        assert_eq!(times.len(), 8);
        assert!((times.iter().sum::<f64>() / 8.0 - 2.0).abs() < 1e-12);
        assert!((times[7] - times[0] - 0.5 / 60.0 * 7.0 / 8.0).abs() < 1e-12);
        assert!(*blur(MotionBlurScope::ZoomsAndCursor, 360.0).sample_times(2.0, 60, None).last().unwrap() < 2.0 + 0.5 / 60.0);
    }

    #[test]
    fn off_and_still_frames_are_the_sharp_frame() {
        let off = project(blur(MotionBlurScope::Off, 180.0));
        for t in [0.5, 1.2, 4.5] {
            assert_eq!(frame_samples(&off, t, 60, 400.0), vec![frame_state(&off, t)]);
        }
        let on = project(MotionBlur::default());
        assert_eq!(frame_samples(&on, 0.5, 60, 400.0), vec![frame_state(&on, 0.5)], "nothing moves before the zoom");
        assert_eq!(frame_samples(&on, 2.0, 60, 400.0), vec![frame_state(&on, 2.0)], "the zoom holds still between its moves");
    }

    #[test]
    fn a_zoom_move_spreads_the_crop_over_the_shutter() {
        let p = project(MotionBlur::default());
        let samples = frame_samples(&p, 1.3, 60, 400.0);
        assert_eq!(samples.len(), 8);
        for (sample, t) in samples.iter().zip(p.edits.motion_blur.sample_times(1.3, 60, None)) {
            assert_eq!(sample.crop, frame_state(&p, t).crop, "each sample takes the crop of its own moment");
            assert_eq!(sample.source_time, frame_state(&p, 1.3).source_time, "the recording's picture is the frame's own");
        }
        assert!(samples[0].crop.scale() < samples[7].crop.scale(), "the camera is closing in");
        let wide = frame_samples(&project(blur(MotionBlurScope::ZoomsAndCursor, 360.0)), 1.3, 60, 400.0);
        let spread = |s: &[cornermark_core::frame_state::FrameState]| s[s.len() - 1].crop.scale() - s[0].crop.scale();
        assert!(spread(&wide) > spread(&samples));
    }

    #[test]
    fn a_faster_pointer_gets_more_samples_and_a_still_camera_keeps_it_sharp_without_the_pointer_scope() {
        let p = project(MotionBlur::default());
        assert_eq!(frame_samples(&p, 4.5, 60, 400.0).len(), 8, "a slow move keeps the angle's own count");
        // 3 points per 1/60 s over a 200-point area drawn 4000 wide, inside half a frame: 30 px → 21 samples.
        assert_eq!(frame_samples(&p, 4.5, 60, 4000.0).len(), 21);
        assert_eq!(frame_samples(&p, 4.5, 60, 400_000.0).len(), MotionBlur::MAX_SAMPLES);
        let zooms = project(blur(MotionBlurScope::Zooms, 180.0));
        assert_eq!(frame_samples(&zooms, 4.5, 60, 400.0), vec![frame_state(&zooms, 4.5)], "a pointer moving under a still camera is sharp");
    }

    #[test]
    fn each_sample_carries_the_pointer_of_its_own_moment_only_when_the_scope_covers_it() {
        let both = frame_samples(&project(MotionBlur::default()), 4.5, 60, 400.0);
        assert_eq!(both.len(), 8);
        let xs: Vec<f64> = both.iter().map(|s| s.cursor.as_ref().unwrap().x).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "the pointer moves right through the shutter: {xs:?}");
        let fast = frame_samples(&project(MotionBlur::default()), 4.5, 60, 4000.0);
        let gap = fast.windows(2).map(|w| (w[1].cursor.as_ref().unwrap().x - w[0].cursor.as_ref().unwrap().x) * 4000.0 / 200.0);
        assert!(gap.fold(0.0, f64::max) <= MotionBlur::SAMPLE_SPACING + 0.01, "neighbouring drawings land at most 1.5 px apart");
        let zoomed = frame_samples(&project(blur(MotionBlurScope::Zooms, 180.0)), 1.3, 60, 400.0);
        assert!(zoomed.len() > 1 && zoomed.iter().all(|s| s.cursor == zoomed[0].cursor), "Zooms keeps the frame's own pointer");
    }

    #[test]
    fn the_pointer_does_not_smear_across_a_cut() {
        let mut p = project(MotionBlur::default());
        p.edits.zooms.clear();
        p.edits.clips = vec![Clip::new(0.0, 4.5), Clip::new(6.0, 8.0)];
        let t = 4.5 - 1.0 / 480.0;
        assert_eq!(frame_samples(&p, t, 60, 400.0).len(), 8, "the pointer is moving in the frame's own clip");
        // Right after the cut the pointer rests far away: the jump is no movement.
        p.edits.clips = vec![Clip::new(0.0, 4.2), Clip::new(6.0, 8.0)];
        assert_eq!(frame_samples(&p, 4.2 + 1.0 / 480.0, 60, 400.0).len(), 1);
    }
}

mod curve_and_lane {
    use cornermark_core::frame_state::ZoomRect;
    use cornermark_core::project::{Zoom, ZoomAnimation, ZoomMode, ZoomPoint};
    use cornermark_core::zoom::{ZoomEdge, ZoomLane, camera_rect_of, target};

    fn zoom(start: f64, end: f64, scale: f64, center: (f64, f64)) -> Zoom {
        Zoom { scale, center: ZoomPoint { x: center.0, y: center.1 }, ..Zoom::new(start, end) }
    }

    fn rect(zooms: &[Zoom], t: f64) -> ZoomRect {
        camera_rect_of(zooms, t, &ZoomAnimation::default())
    }

    #[test]
    fn the_move_in_mirrors_the_move_out_and_takes_exactly_its_duration() {
        let z = [zoom(1.0, 5.0, 2.0, (0.3, 0.6))];
        let d = ZoomAnimation::default().duration;
        for k in 0..=68 {
            let u = f64::from(k) / 68.0 * d;
            assert!((rect(&z, 1.0 + u).scale() - rect(&z, 5.0 - u).scale()).abs() < 1e-12);
        }
        assert_eq!(rect(&z, 1.0).scale(), 1.0);
        assert!((rect(&z, 1.0 + d).scale() - 2.0).abs() < 1e-12);
        assert!(rect(&z, 1.0 + d - 1.0 / 600.0).scale() < 2.0);
        assert_eq!(rect(&z, 5.0), ZoomRect::FULL);
        assert_eq!(rect(&z, 0.99), ZoomRect::FULL);
        let held = rect(&z, 3.0);
        assert!((held.x - 0.05).abs() < 1e-12 && (held.y - 0.35).abs() < 1e-12 && held.width == 0.5);
        let corner = target(&zoom(0.0, 1.0, 4.0, (1.0, 0.0)), None);
        assert_eq!(corner, ZoomRect { x: 0.75, y: 0.0, width: 0.25, height: 0.25 }, "an edge center stops inside the picture");
    }

    #[test]
    fn close_zooms_hand_over_without_leaving_the_zoom_and_far_ones_return_whole() {
        let a = zoom(0.0, 2.0, 2.0, (0.25, 0.25));
        let b = zoom(2.5, 5.0, 3.0, (0.75, 0.75));
        let d = ZoomAnimation::default().duration;
        let mut lowest = f64::INFINITY;
        let mut t = 1.0;
        while t <= 3.5 {
            lowest = lowest.min(rect(&[a.clone(), b.clone()], t).scale());
            t += 1.0 / 120.0;
        }
        assert!((lowest - 2.0).abs() < 1e-9);
        assert_eq!(rect(&[a.clone(), b.clone()], 2.2), target(&a, None));
        assert!((rect(&[a.clone(), b.clone()], 2.5 + d / 2.0).scale() - 6f64.sqrt()).abs() < 1e-12);
        let apart = zoom(3.6, 6.0, 3.0, (0.5, 0.5));
        assert_eq!(rect(&[a.clone(), apart], 2.9), ZoomRect::FULL, "1.6 s apart is more than two moves");
        let joined = zoom(3.5, 6.0, 3.0, (0.5, 0.5));
        assert_eq!(rect(&[a.clone(), joined], 2.9), target(&a, None), "1.5 s apart hands over");
    }

    fn lane(zooms: Vec<Zoom>) -> ZoomLane {
        ZoomLane::new(zooms, 10.0)
    }

    fn span(z: &Zoom) -> [f64; 2] {
        [z.start, z.end]
    }

    #[test]
    fn a_click_or_a_drag_adds_a_zoom_inside_its_gap() {
        let mid = ZoomPoint::MIDDLE;
        assert_eq!(span(&lane(vec![]).adding(3.0, None, mid).unwrap().1), [3.0, 5.0]);
        assert_eq!(span(&lane(vec![]).adding(9.5, None, mid).unwrap().1), [8.0, 10.0]);
        let squeezed = lane(vec![Zoom::new(0.0, 4.0), Zoom::new(5.0, 9.0)]).adding(4.2, None, mid).unwrap().1;
        assert_eq!(span(&squeezed), [4.0, 5.0]);
        assert!(lane(vec![Zoom::new(0.0, 4.0), Zoom::new(4.3, 9.0)]).adding(4.1, None, mid).is_none());
        assert!(lane(vec![Zoom::new(0.0, 4.0)]).adding(2.0, None, mid).is_none());
        let l = lane(vec![Zoom::new(6.0, 8.0)]);
        assert_eq!(span(&l.adding(4.0, Some(1.0), mid).unwrap().1), [1.0, 4.0]);
        assert_eq!(span(&l.adding(2.0, Some(9.0), mid).unwrap().1), [2.0, 6.0]);
        assert!((l.adding(2.0, Some(2.1), mid).unwrap().1.duration() - Zoom::MINIMUM_DURATION).abs() < 1e-12);
    }

    #[test]
    fn move_resize_split_duplicate_and_remove_keep_zooms_apart_and_inside() {
        let (a, b) = (Zoom::new(1.0, 3.0), Zoom::new(5.0, 7.0));
        let l = lane(vec![a.clone(), b.clone()]);
        assert_eq!(span(l.moving(b.id, 2.0).zoom(b.id).unwrap()), [3.0, 5.0]);
        assert_eq!(span(l.moving(b.id, 9.0).zoom(b.id).unwrap()), [8.0, 10.0]);
        assert_eq!(l.moving(a.id, -4.0).zoom(a.id).unwrap().start, 0.0);
        assert_eq!(l.resizing(a.id, ZoomEdge::End, 6.0).zoom(a.id).unwrap().end, 5.0);
        assert_eq!(l.resizing(a.id, ZoomEdge::End, 0.0).zoom(a.id).unwrap().end, 1.5);
        assert_eq!(l.resizing(b.id, ZoomEdge::Start, 0.0).zoom(b.id).unwrap().start, 3.0);
        assert_eq!(l.resizing(b.id, ZoomEdge::End, 20.0).zoom(b.id).unwrap().end, 10.0);

        let a = Zoom { scale: 3.0, mode: ZoomMode::Manual, ..Zoom::new(1.0, 4.0) };
        let b = Zoom::new(6.0, 7.0);
        let l = lane(vec![a.clone(), b.clone()]);
        let (split, second) = l.splitting(a.id, 2.0).unwrap();
        assert_eq!(split.zooms().iter().map(span).collect::<Vec<_>>(), [[1.0, 2.0], [2.0, 4.0], [6.0, 7.0]]);
        assert_eq!((split.zooms()[1].scale, split.zooms()[1].mode), (3.0, ZoomMode::Manual));
        assert_ne!(second.id, a.id);
        assert!(l.splitting(a.id, 1.2).is_none());
        assert_eq!(span(&l.duplicating(a.id).unwrap().1), [7.0, 10.0]);
        let full = lane(vec![Zoom::new(0.0, 6.0)]);
        assert!(full.duplicating(full.zooms()[0].id).is_none());
        assert_eq!(l.removing(a.id).zooms(), [b]);
        assert_eq!(l.setting_scale(9.0).zooms().iter().map(|z| z.scale).collect::<Vec<_>>(), [4.0, 4.0]);
        let short = ZoomLane::new(vec![Zoom::new(1.0, 4.0), Zoom::new(5.0, 9.0)], 7.0);
        assert_eq!(short.zooms().iter().map(span).collect::<Vec<_>>(), [[1.0, 4.0], [5.0, 7.0]]);
        assert!(ZoomLane::new(vec![Zoom::new(6.8, 8.0)], 7.0).zooms().is_empty());
    }
}
