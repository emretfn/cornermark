//! Headless Rune snapshots: the app's view rendered offscreen to PNG and compared with a
//! golden image in tests/snapshots/. Nothing touches the real screen.
//!
//! To add one: render a scene with `--snap`, compare with `assert_matches_golden`. To create or
//! update a golden, run with `CORNERMARK_UPDATE_SNAPSHOTS=1`, then look at the PNG before
//! committing it.

use std::path::{Path, PathBuf};

/// The largest share of pixels allowed to differ by more than `CHANNEL_TOLERANCE` on any
/// channel. Text rasterizes slightly differently across GPUs and OSes (Metal, D3D12 WARP).
const PIXEL_SHARE_TOLERANCE: f64 = 0.02;
const CHANNEL_TOLERANCE: u8 = 48;

#[test]
fn the_app_view_matches_its_golden() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("app.png");
    cornermark::app().args(["--snap", out.to_str().unwrap(), "--scale", "2"].map(String::from)).try_run().unwrap();
    assert_matches_golden(&out, "app");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.png"))
}

fn assert_matches_golden(actual: &Path, name: &str) {
    let golden = golden(name);
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_some() {
        std::fs::copy(actual, &golden).unwrap();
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
fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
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
