//! The golden seam for scrolling capture: the nine F1 scroll stitches (`fixtures/golden/stitch/`),
//! which Swift's `ScrollStitcher` built from PNG frames, are rebuilt by the Rust stitcher: every
//! frame's outcome, the line count after it, and the stitched page pixel for pixel.

use std::path::PathBuf;

use cornermark_capture::Bitmap;
use cornermark_capture::stitch::{Axis, ScrollStitcher, StitchOptions};
use cornermark_core::selection::ScrollOutcome;

fn dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/stitch"))
}

fn png(name: &str) -> Bitmap {
    let path = dir().join(name);
    Bitmap::decode_png(&std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).expect("an 8-bit PNG")
}

fn options(json: &serde_json::Value) -> StitchOptions {
    StitchOptions {
        axis: match json["axis"].as_str().unwrap() {
            "vertical" => Axis::Vertical,
            "horizontal" => Axis::Horizontal,
            other => panic!("axis {other}"),
        },
        sticky_start: json["stickyStart"].as_u64().map(|n| n as usize),
        sticky_end: json["stickyEnd"].as_u64().map(|n| n as usize),
        max_sticky_fraction: json["maxStickyFraction"].as_f64().unwrap(),
        min_overlap: json["minOverlap"].as_u64().unwrap() as usize,
        mismatch_tolerance: json["mismatchTolerance"].as_f64().unwrap(),
    }
}

fn outcome(json: &serde_json::Value) -> ScrollOutcome {
    match json["case"].as_str().unwrap() {
        "started" => ScrollOutcome::Started,
        "appended" => ScrollOutcome::Appended { lines: json["lines"].as_i64().unwrap() as i32 },
        "noMovement" => ScrollOutcome::NoMovement,
        "scrolledBackward" => ScrollOutcome::ScrolledBackward,
        "noOverlap" => ScrollOutcome::NoOverlap,
        "sizeMismatch" => ScrollOutcome::SizeMismatch,
        "unreadable" => ScrollOutcome::Unreadable,
        other => panic!("outcome {other}"),
    }
}

#[test]
fn every_f1_scroll_stitch_is_reproduced_exactly() {
    let mut names: Vec<String> = std::fs::read_dir(dir())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".json").map(str::to_owned))
        .collect();
    names.sort();
    assert_eq!(names.len(), 9, "the nine F1 scenarios");
    for name in names {
        let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir().join(format!("{name}.json"))).unwrap()).unwrap();
        let mut stitcher = ScrollStitcher::new(options(&json["options"]));
        let frames = json["frames"].as_array().unwrap();
        let outcomes = json["outcomes"].as_array().unwrap();
        let counts = json["lineCountAfterEachFrame"].as_array().unwrap();
        for (i, frame) in frames.iter().enumerate() {
            let got = stitcher.add(&png(frame.as_str().unwrap()));
            assert_eq!(got, outcome(&outcomes[i]), "{name}: outcome of frame {i}");
            assert_eq!(stitcher.line_count() as u64, counts[i].as_u64().unwrap(), "{name}: lines after frame {i}");
        }
        assert_eq!(stitcher.line_count() as u64, json["lineCount"].as_u64().unwrap(), "{name}: line count");
        let want = png(json["image"].as_str().unwrap());
        let page = stitcher.image().unwrap_or_else(|| panic!("{name}: no page"));
        assert_eq!((page.width(), page.height()), (want.width(), want.height()), "{name}: page size");
        let wrong = page.rgba().chunks(4).zip(want.rgba().chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{name}: {wrong} pixels differ from Swift's page");
    }
}

/// Swift `testBlankHeavyPagesStillMatchOnTheirContent`: a white page with one 20-row band of
/// content; blank margins lining up with blank margins must not beat the band's real offset.
#[test]
fn blank_heavy_pages_still_match_on_their_content() {
    let (w, h) = (80usize, 600usize);
    let mut px = vec![255u8; w * h * 4];
    for y in 230..250 {
        for x in 10..70 {
            let i = (y * w + x) * 4;
            px[i..i + 3].copy_from_slice(&[(y % 200) as u8, (x * 3) as u8, 40]);
        }
    }
    let slice = |o: usize| Bitmap::new(w as u32, 300, px[o * w * 4..(o + 300) * w * 4].to_vec());
    let mut s = ScrollStitcher::new(StitchOptions::default());
    s.add(&slice(0));
    s.add(&slice(100));
    s.add(&slice(200));
    assert_eq!(s.line_count(), 500);
    assert_eq!(s.image(), Some(Bitmap::new(w as u32, 500, px[..500 * w * 4].to_vec())));
}

#[test]
fn an_empty_frame_is_unreadable_and_changes_nothing() {
    let mut s = ScrollStitcher::new(StitchOptions::default());
    assert_eq!(s.add(&Bitmap::clear(0, 0)), ScrollOutcome::Unreadable);
    assert_eq!((s.line_count(), s.image()), (0, None));
}
