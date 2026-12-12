//! The finished video's shape and the export plan (Swift `VideoCanvas`, `ExportPlan`), against the
//! Swift app's answers in `fixtures/golden/video/export-plans.json`.

use std::path::{Path, PathBuf};

use cornermark_core::project::{ProjectSource, RecordingProject, VideoAspect, VideoBackground, VideoFill};
use cornermark_core::project_json::from_json_bytes;
use cornermark_core::video_export::{ExportPlan, ExportQuality, ExportResolution, ExportSettings, VideoCanvas};
use serde_json::Value;

fn golden(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden").join(path)
}

fn project(name: &str) -> RecordingProject {
    from_json_bytes(&std::fs::read(golden(&format!("video/projects/{name}.project.json"))).unwrap()).unwrap()
}

fn settings(name: &str) -> ExportSettings {
    let (size, quality) = name.split_once('-').unwrap();
    let resolution = if size == "original" { ExportResolution::Original } else { ExportResolution::ShortSide(size.parse().unwrap()) };
    let quality = match quality {
        "low" => ExportQuality::Low,
        "medium" => ExportQuality::Medium,
        _ => ExportQuality::High,
    };
    ExportSettings { resolution, quality }
}

#[test]
fn every_export_plan_is_the_swift_apps() {
    let rows: Value = serde_json::from_slice(&std::fs::read(golden("video/export-plans.json")).unwrap()).unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 264);
    for row in rows {
        let name = row["project"].as_str().unwrap();
        let p = project(name);
        let plan = ExportPlan::new(&p, settings(row["settings"].as_str().unwrap()), row["sourceBytes"].as_i64());
        let got = (plan.width, plan.height, plan.fps, plan.frame_count, plan.bit_rate, plan.estimated_bytes);
        let want = (
            row["width"].as_i64().unwrap(),
            row["height"].as_i64().unwrap(),
            row["fps"].as_i64().unwrap(),
            row["frameCount"].as_i64().unwrap(),
            row["bitRate"].as_i64().unwrap(),
            row["estimatedBytes"].as_i64().unwrap(),
        );
        assert_eq!(got, want, "{name} {} {:?}", row["settings"], row["sourceBytes"]);
        assert_eq!(plan.duration(), row["duration"].as_f64().unwrap(), "{name}");
    }
}

fn source(w: f64, h: f64) -> ProjectSource {
    ProjectSource {
        point_width: w,
        point_height: h,
        pixel_width: (w * 2.0) as i64,
        pixel_height: (h * 2.0) as i64,
        ..ProjectSource::default()
    }
}

#[test]
fn without_a_fill_the_recording_fills_the_video_and_the_frame_settings_do_nothing() {
    let canvas = VideoCanvas::new(&source(640.0, 360.0), &VideoBackground::default());
    assert_eq!((canvas.width, canvas.height), (640.0, 360.0));
    assert_eq!((canvas.frame.origin.x, canvas.frame.origin.y), (0.0, 0.0));
    assert_eq!((canvas.corner_radius, canvas.shadow), (0.0, 0.0));
    assert!(!canvas.has_backdrop());
}

#[test]
fn a_ratio_grows_the_video_around_the_padded_recording_and_centres_it() {
    let background = VideoBackground {
        fill: VideoFill::Gradient(2),
        padding: 40.0,
        aspect: VideoAspect::Ratio { width: 1, height: 1 },
        corner_radius: 500.0,
        shadow: 30.0,
        ..VideoBackground::default()
    };
    let canvas = VideoCanvas::new(&source(640.0, 360.0), &background);
    // 720 × 440 padded, squared to 720 × 720, recording centred at (40, 180).
    assert_eq!((canvas.width, canvas.height), (720.0, 720.0));
    assert_eq!((canvas.frame.origin.x, canvas.frame.origin.y), (40.0, 180.0));
    // The radius stops at 64 and at half the short side; the shadow is 0…1.
    assert_eq!(canvas.corner_radius, 64.0);
    assert_eq!(canvas.shadow, 0.3);
}

#[test]
fn resolution_choices_offer_only_sizes_below_the_canvas() {
    let p = project("plan-1280x720");
    assert_eq!(ExportResolution::choices(&p), vec![ExportResolution::Original, ExportResolution::ShortSide(480)]);
}

#[test]
fn a_custom_shape_keeps_its_sides_and_its_ratio_in_range() {
    assert_eq!(VideoAspect::custom(0, 50_000), VideoAspect::Custom { width: 2500, height: 9999 });
    assert_eq!(VideoAspect::custom(1000, 100), VideoAspect::Custom { width: 1000, height: 250 });
    assert_eq!(VideoAspect::custom(1920, 1080), VideoAspect::Custom { width: 1920, height: 1080 });
    assert_eq!(VideoAspect::Ratio { width: 9, height: 16 }.value(), Some(9.0 / 16.0));
    assert_eq!(VideoAspect::Auto.value(), None);
}

#[test]
fn each_frame_shows_the_source_moment_the_clips_name_as_in_the_swift_tracks() {
    use cornermark_core::frame_state::{ZoomRect, frame_state};
    for name in ["clips-trimmed", "cursor-smooth", "overlays", "full-features", "zoom-follow", "zoom-manual-and-adjacent"] {
        let p = project(name);
        let track: Value = serde_json::from_slice(&std::fs::read(golden(&format!("video/tracks/{name}.json"))).unwrap()).unwrap();
        for s in track["samples"].as_array().unwrap() {
            let t = s["t"].as_f64().unwrap();
            let state = frame_state(&p, t);
            let want = s["state"]["sourceTime"].as_f64().unwrap();
            assert!((state.source_time - want).abs() < 1e-9, "{name} t={t}: {} vs {want}", state.source_time);
            // V1 has no zooms yet (V3): a project without any shows the whole picture.
            if p.edits.zooms.is_empty() {
                let c = &s["state"]["crop"];
                assert_eq!(c["width"].as_f64(), Some(1.0), "{name} t={t}");
                assert_eq!(state.crop, ZoomRect::FULL);
            }
        }
    }
}
