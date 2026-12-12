//! The editor window rendered headless in light and dark (Swift `takeSnapshots`' editor views):
//! Select, the crop frame, the background panel and a blur. The text falls back to each
//! platform's fonts, so the goldens are per platform (`<name>.macos.png`); a platform without
//! one says SKIPPED and passes. Update with `CORNERMARK_UPDATE_SNAPSHOTS=1`.

mod common;

use cornermark::editor::Services;
use cornermark::editor::window;
use cornermark_render::Image;

fn picture() -> Image {
    let (w, h) = (960u32, 600u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let band = (x / 120 + y / 100) % 2 == 0;
            rgba.extend_from_slice(&if band { [236, 240, 245, 255] } else { [40 + (x % 200) as u8, 90, 160 + (y % 90) as u8, 255] });
        }
    }
    Image::new(w, h, rgba)
}

fn snapshot(name: &str, scene: &str, theme: &str) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    cornermark_l10n::set_language_in(cornermark_l10n::Language::En, "en_US");
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let args = ["--snap", out.to_str().unwrap(), "--scene", scene, "--scale", "1", "--theme", theme, "--size", "1280x860"];
    window::app(picture(), 2.0, Services::inert()).args(args.map(String::from)).try_run().unwrap();
    common::assert_platform_matches_golden(&out, name);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_editor_matches_its_goldens_in_light_and_dark() {
    for theme in ["light", "dark"] {
        for scene in ["editor", "editor-crop", "editor-background", "editor-blur"] {
            snapshot(&format!("{scene}-{theme}"), scene, theme);
        }
    }
}
