//! Golden-image helpers shared by the snapshot tests.
//!
//! To create or update a golden, run with `CORNERMARK_UPDATE_SNAPSHOTS=1`, then look at the PNG
//! before committing it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// The largest share of pixels allowed to differ by more than `CHANNEL_TOLERANCE` on any
/// channel. Text rasterizes slightly differently across GPUs and OSes (Metal, D3D12 WARP).
const PIXEL_SHARE_TOLERANCE: f64 = 0.02;
const CHANNEL_TOLERANCE: u8 = 48;

/// Renders the app headless to `<name>.png` in a temp folder and compares it with its golden.
pub fn assert_app_matches_golden(name: &str) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    cornermark::app().args(["--snap", out.to_str().unwrap(), "--scale", "2"].map(String::from)).try_run().unwrap();
    assert_matches_golden(&out, name);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Renders the menu panel's `scene` headless in `theme` to `<name>.png` and compares it with its
/// golden. The panel's text falls back to each platform's fonts for what Inter and IBM Plex Mono
/// lack (⌃⌥⇧, Arabic), so its goldens are per platform: `<name>.macos.png`, `<name>.windows.png`;
/// a platform without one says SKIPPED and passes.
pub fn assert_menu_matches_golden(name: &str, scene: &str, theme: &str) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut probe = cornermark::menu::MenuPanel::default();
    let scenes = cornermark::menu::scenes::ALL;
    (scenes.iter().find(|(n, _)| *n == scene).expect("a scene").1)(&mut probe);
    let (w, h) = cornermark::menu::view::overlay_size(&probe.model);
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let args = ["--snap", out.to_str().unwrap(), "--scene", scene, "--scale", "2", "--theme", theme, "--size", &format!("{w}x{h}")];
    cornermark::menu::preview_app().args(args.map(String::from)).try_run().unwrap();
    let platform_name = format!("{name}.{}", std::env::consts::OS);
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_none() && !golden(&platform_name).exists() {
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden(&platform_name).display());
    } else {
        assert_matches_golden(&out, &platform_name);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Renders the Settings window's `scene` (`settings-general`, …) headless in `theme` over a fake
/// system and default settings, and compares it with its per-platform golden, as the menu does.
pub fn assert_settings_matches_golden(name: &str, scene: &str, theme: &str) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let store = cornermark::settings::shared(cornermark::settings::SettingsStore::memory());
    let system = std::sync::Arc::new(cornermark::settings::system::Fake::default());
    let args = ["--snap", out.to_str().unwrap(), "--scene", scene, "--scale", "2", "--theme", theme, "--size", "760x560"];
    cornermark::settings::window::app(store, system).args(args.map(String::from)).try_run().unwrap();
    let platform_name = format!("{name}.{}", std::env::consts::OS);
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_none() && !golden(&platform_name).exists() {
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden(&platform_name).display());
    } else {
        assert_matches_golden(&out, &platform_name);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Compares `actual` with the golden `<name>.<os>.png`; a platform without one says SKIPPED.
pub fn assert_platform_matches_golden(actual: &Path, name: &str) {
    let platform_name = format!("{name}.{}", std::env::consts::OS);
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_none() && !golden(&platform_name).exists() {
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden(&platform_name).display());
    } else {
        assert_matches_golden(actual, &platform_name);
    }
}

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.png"))
}

pub fn assert_matches_golden(actual: &Path, name: &str) {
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
