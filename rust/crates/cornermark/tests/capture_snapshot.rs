//! The capture overlay's states and the permission window, rendered headless and compared with
//! their per-platform goldens (`tests/snapshots/<name>.macos.png`; a platform without goldens
//! says SKIPPED). The overlay is always dark; the window follows the theme.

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
fn the_overlay_before_a_drag_shows_the_crosshair_and_loupe() {
    snapshot("capture-armed", cornermark::capture::overlay::preview_app, &["--scene", "capture-armed", "--size", "600x400"]);
}

#[test]
fn a_drag_dims_around_the_selection_and_shows_its_size() {
    snapshot("capture-dragging", cornermark::capture::overlay::preview_app, &["--scene", "capture-dragging", "--size", "600x400"]);
}

#[test]
fn a_selection_running_onto_another_display_ends_at_this_one_s_edge() {
    snapshot("capture-across", cornermark::capture::overlay::preview_app, &["--scene", "capture-across", "--size", "600x400"]);
}

#[test]
fn the_permission_window_in_light_and_dark() {
    snapshot("permission-light", cornermark::permission::app, &["--theme", "light"]);
    snapshot("permission-dark", cornermark::permission::app, &["--theme", "dark"]);
}

#[test]
fn a_window_capture_highlights_and_names_the_window_under_the_pointer() {
    snapshot("capture-window", cornermark::capture::overlay::preview_app, &["--scene", "capture-window", "--size", "600x400"]);
}

#[test]
fn the_window_highlight_moves_to_the_window_the_pointer_is_over() {
    snapshot(
        "capture-window-behind",
        cornermark::capture::overlay::preview_app,
        &["--scene", "capture-window-behind", "--size", "600x400"],
    );
}
