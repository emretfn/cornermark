//! The Quick Access card rendered headless and compared with its per-platform goldens
//! (`tests/snapshots/<name>.macos.png`; a platform without goldens says SKIPPED): at rest, and
//! hovered with its buttons, at the medium and large sizes, light and dark.

mod common;

fn snapshot(name: &str, args: &[&str]) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let mut all = vec!["--snap", out.to_str().unwrap(), "--scale", "2"];
    all.extend_from_slice(args);
    cornermark::quick_access::card::preview_app().args(all.into_iter().map(String::from)).try_run().unwrap();
    let platform_name = format!("{name}.{}", std::env::consts::OS);
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{platform_name}.png"));
    if std::env::var_os("CORNERMARK_UPDATE_SNAPSHOTS").is_none() && !golden.exists() {
        eprintln!("SKIPPED {name}: no golden {} on this platform", golden.display());
    } else {
        common::assert_matches_golden(&out, &platform_name);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_card_at_rest_shows_the_picture_and_its_size() {
    snapshot("quick-access-card-light", &["--scene", "card", "--theme", "light"]);
    snapshot("quick-access-card-dark", &["--scene", "card", "--theme", "dark"]);
}

#[test]
fn a_hovered_card_shows_its_buttons_over_a_scrim() {
    snapshot("quick-access-card-hover-light", &["--scene", "card-hover", "--theme", "light"]);
}

#[test]
fn a_large_card_has_larger_buttons() {
    snapshot("quick-access-card-large-hover-dark", &["--scene", "card-large-hover", "--theme", "dark", "--size", "380x284"]);
}
