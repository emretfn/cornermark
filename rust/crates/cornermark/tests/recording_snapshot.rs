//! The recording control bar and the recording overlay's panel, rendered headless and compared
//! with their per-platform goldens (`tests/snapshots/<name>.macos.png`; a platform without goldens
//! says SKIPPED). Both are always dark.

mod common;

fn snapshot<S: 'static>(name: &str, app: impl FnOnce() -> rune::App<S>, args: &[&str]) {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("cornermark-snapshot-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join(format!("{name}.png"));
    let mut all = vec!["--snap", out.to_str().unwrap(), "--scale", "2"];
    all.extend_from_slice(args);
    app().args(all.into_iter().map(String::from)).try_run().unwrap();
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
fn the_bar_while_recording_paused_and_asking_to_discard() {
    for scene in ["bar-recording", "bar-paused", "bar-armed"] {
        snapshot(scene, cornermark::recording::controls::preview_app, &["--scene", scene]);
    }
}

#[test]
fn the_recording_overlay_shows_its_panel_in_the_middle_of_the_area() {
    snapshot("capture-recording", cornermark::capture::overlay::preview_app, &["--scene", "capture-recording", "--size", "600x400"]);
}
