//! Golden-image helpers for the gallery snapshots (the same rule as `crates/cornermark/tests/common`:
//! at most 2% of pixels may differ by more than 48 on a channel, for Metal against D3D12 WARP).
//!
//! To create or update a golden, run with `CORNERMARK_UPDATE_SNAPSHOTS=1`, then look at the PNG
//! before committing it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

const PIXEL_SHARE_TOLERANCE: f64 = 0.02;
const CHANNEL_TOLERANCE: u8 = 48;

/// Renders the gallery headless with `args` (such as `--theme dark`) to `<name>.png` and
/// compares it with its golden in `tests/snapshots`.
pub fn assert_gallery_matches_golden(name: &str, args: &[&str]) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-design-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let mut all = vec!["--snap".to_owned(), out.to_str().unwrap().to_owned(), "--scale".to_owned(), "2".to_owned()];
    all.extend(args.iter().map(|a| (*a).to_owned()));
    cornermark_design::gallery::app().args(all).try_run().unwrap();
    assert_matches_golden(&out, name);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Text is Inter and IBM Plex Mono everywhere, but what they lack (Arabic, key symbols such as
/// ⌥) falls back to each platform's own fonts, so each platform has its own goldens:
/// `<name>.macos.png`, `<name>.windows.png`.
fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.{}.png", std::env::consts::OS))
}

pub fn assert_matches_golden(actual: &Path, name: &str) {
    let golden = golden(name);
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_some() {
        std::fs::copy(actual, &golden).unwrap();
        return;
    }
    if !golden.exists() {
        // No approved image for this platform yet (Windows goldens are made on a Windows machine:
        // run with CORNERMARK_UPDATE_SNAPSHOTS=1 there and look at them). Say so loudly.
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden.display());
        return;
    }
    let (aw, ah, a) = decode(actual);
    let (gw, gh, g) = decode(&golden);
    assert_eq!((aw, ah), (gw, gh), "{name}: size differs from {}", golden.display());
    let differing =
        a.chunks(4).zip(g.chunks(4)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE)).count();
    let share = differing as f64 / (aw * ah) as f64;
    assert!(
        share <= PIXEL_SHARE_TOLERANCE,
        "{name}: {:.2}% of pixels differ from {} (allowed {:.2}%)",
        share * 100.0,
        golden.display(),
        PIXEL_SHARE_TOLERANCE * 100.0
    );
}

/// RGBA8 pixels of a PNG.
pub fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let buf = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf.to_vec(),
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        other => panic!("{}: unsupported PNG color type {other:?}", path.display()),
    };
    (info.width, info.height, rgba)
}
