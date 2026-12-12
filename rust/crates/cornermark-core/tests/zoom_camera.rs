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

const TRACKS: [&str; 8] =
    ["clips-trimmed", "cursor-natural", "cursor-smooth", "cursor-step", "full-features", "overlays", "zoom-follow", "zoom-manual-and-adjacent"];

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
