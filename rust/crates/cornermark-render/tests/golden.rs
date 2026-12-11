//! The golden seam (spec #64): every document F1 rendered with Swift's `Renderer.render`
//! (`fixtures/golden/render`) renders here to the same size and, within the tolerance its class
//! states, the same pixels. Pixels compare premultiplied, so a colour under zero alpha is not a
//! difference.
//!
//! Tolerance classes (`tolerance` below), from what differs between the two rasterizers:
//! - **exact**: the base copy and the integer effects (blur, pixelate): no channel may differ
//!   by more than 1. (Turns, flips and crop carry shapes here; `tests/layout.rs` checks they
//!   move pixels losslessly.)
//! - **shapes**: CoreGraphics and tiny-skia cover edges a little differently, so only edge
//!   pixels may differ: at most 1.5% of the pixels by more than 24/255, mean difference ≤ 1.0.
//! - **resampled**: gradients, scaled images and shadows (CG's "high" filter, gradient dither and
//!   shadow blur are not specified). Shrinking (output scale ½) samples about half an output
//!   pixel apart from CG, so edges there differ: at most 6% of the pixels by more than 24/255,
//!   mean ≤ 3.0. Gradients and shadows alone stay under 0.4 mean, 0% over.
//! - **text**: Swift drew SF Pro/Menlo; the port draws Inter/IBM Plex Mono (#64 decision), so
//!   glyph shapes differ while placement, size, colour and box match: at most 12% of the pixels
//!   by more than 24/255, mean ≤ 6.0.

use std::path::{Path, PathBuf};

use cornermark_core::document_json::document_from_json;
use cornermark_render::{Assets, Image, render};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/render")
}

fn assets() -> Assets {
    let assets = Assets::new();
    for entry in std::fs::read_dir(dir().join("inputs")).unwrap() {
        let path = entry.unwrap().path();
        let id = path.file_stem().unwrap().to_string_lossy().into_owned();
        assets.insert(id, Image::decode_png(&std::fs::read(&path).unwrap()).unwrap());
    }
    assets
}

#[derive(Debug, Clone, Copy)]
struct Tolerance {
    over: f64,
    mean: f64,
    max: u8,
}

fn tolerance(name: &str) -> (&'static str, Tolerance) {
    let exact = Tolerance { over: 0.0, mean: 0.05, max: 1 };
    let shapes = Tolerance { over: 0.015, mean: 1.0, max: 255 };
    let resampled = Tolerance { over: 0.06, mean: 3.0, max: 255 };
    let text = Tolerance { over: 0.12, mean: 6.0, max: 255 };
    if name.starts_with("annotation-text") || name == "annotation-counter" || name == "annotation-stacked" {
        ("text", text)
    } else if matches!(
        name,
        "base-detail" | "annotation-blur-smooth" | "annotation-blur-secure" | "annotation-pixelate" | "annotation-pixelate-edge"
    ) {
        ("exact", exact)
    } else if name.contains("shadow")
        || name.contains("scale")
        || name == "background-default"
        || name.starts_with("background-builtin")
        || name.starts_with("background-aspect")
        || name.starts_with("background-auto")
        || name == "background-gradient"
        || name == "background-image"
        || name == "flip-v-crop-background"
        || name == "annotation-image"
    {
        ("resampled", resampled)
    } else {
        ("shapes", shapes)
    }
}

fn premultiplied(p: &[u8]) -> [i32; 4] {
    let a = i32::from(p[3]);
    [0, 1, 2].map(|c| (i32::from(p[c]) * a + 127) / 255).into_iter().chain([a]).collect::<Vec<_>>().try_into().unwrap()
}

/// (fraction of pixels off by more than 24, mean channel difference, largest difference).
fn compare(a: &Image, b: &Image) -> (f64, f64, u8) {
    let (mut over, mut sum, mut max) = (0usize, 0u64, 0u8);
    for (p, q) in a.rgba().as_chunks::<4>().0.iter().zip(b.rgba().as_chunks::<4>().0) {
        let (p, q) = (premultiplied(p), premultiplied(q));
        let d = (0..4).map(|c| (p[c] - q[c]).unsigned_abs()).max().unwrap() as u8;
        sum += (0..4).map(|c| u64::from((p[c] - q[c]).unsigned_abs())).sum::<u64>();
        max = max.max(d);
        if d > 24 {
            over += 1;
        }
    }
    let n = (a.width() * a.height()) as f64;
    (over as f64 / n, sum as f64 / (n * 4.0), max)
}

#[test]
fn every_swift_render_fixture_matches_within_its_tolerance() {
    let assets = assets();
    let out = std::env::var_os("CORNERMARK_RENDER_OUT").map(PathBuf::from);
    let mut failures = vec![];
    let mut checked = 0;
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir()).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    for path in names {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(name) = file.strip_suffix(".document.json") else { continue };
        let json = std::fs::read_to_string(&path).unwrap();
        let doc = document_from_json(&serde_json::from_str(&json).unwrap()).unwrap();
        let expected = Image::decode_png(&std::fs::read(dir().join(format!("{name}.png"))).unwrap()).unwrap();
        let actual = render(&doc, &assets);
        if let Some(out) = &out {
            std::fs::create_dir_all(out).unwrap();
            std::fs::write(out.join(format!("{name}.png")), actual.encode_png(None)).unwrap();
        }
        checked += 1;
        if (actual.width(), actual.height()) != (expected.width(), expected.height()) {
            failures.push(format!(
                "{name}: size {}×{} instead of {}×{}",
                actual.width(),
                actual.height(),
                expected.width(),
                expected.height()
            ));
            continue;
        }
        let (class, tol) = tolerance(name);
        let (over, mean, max) = compare(&actual, &expected);
        let ok = over <= tol.over && mean <= tol.mean && max <= tol.max;
        println!("{:<6} {class:<9} {name:<34} over {:>6.3}% mean {mean:>6.3} max {max:>3}", if ok { "ok" } else { "FAIL" }, over * 100.0);
        if !ok {
            failures.push(format!("{name} ({class}): {:.3}% over, mean {mean:.3}, max {max}", over * 100.0));
        }
    }
    assert_eq!(checked, 71, "F1 rendered 71 documents");
    assert!(failures.is_empty(), "{} fixtures differ:\n{}", failures.len(), failures.join("\n"));
}
