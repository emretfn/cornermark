//! A `cornermark-dev://` link the system opens with the app reaches it. Driven through Rune's
//! headless script (`{"open_url": …}`, what `App::on_open_url` receives from the OS), then read
//! back from the rendered element tree. No window, no permission.

use std::path::PathBuf;

/// Runs the app headless with `links` opened by the system, returns the element tree as JSON.
fn tree_after_opening(links: &[&str], name: &str) -> String {
    let dir = scratch(name);
    let (script, tree) = (dir.join("script.json"), dir.join("tree.json"));
    let events: Vec<String> =
        links.iter().enumerate().map(|(i, l)| format!(r#"{{"t": {}, "open_url": "{l}"}}"#, 0.05 * (i + 1) as f32)).collect();
    std::fs::write(&script, format!("[{}]", events.join(","))).unwrap();
    cornermark::app().args(["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap()].map(String::from)).try_run().unwrap();
    let json = std::fs::read_to_string(&tree).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    json
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-links-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_dev_link_reaches_the_running_app() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let tree = tree_after_opening(&["cornermark-dev://capture-area"], "dev");
    assert!(tree.contains("cornermark-dev://capture-area"), "the link is not in the app's state: {tree}");
}

#[test]
fn a_link_on_another_scheme_is_ignored() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let tree = tree_after_opening(&["https://example.com/capture-area"], "other");
    assert!(!tree.contains("example.com"), "a foreign link reached the app: {tree}");
}

#[test]
fn a_link_to_a_feature_not_ported_yet_says_so_and_the_app_keeps_running() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let tree = tree_after_opening(&["cornermark-dev://capture-area", "cornermark-dev://record/camera?mirror=1"], "later");
    assert!(tree.contains("Not available yet: camera"), "the outcome is not in the app's state: {tree}");
}

#[test]
fn a_link_the_app_does_not_understand_is_ignored_with_its_reason() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let tree = tree_after_opening(&["cornermark-dev://record?window=0"], "refused");
    assert!(tree.contains(r#"Ignored: invalidRecording(\"window\")"#), "the refusal is not in the app's state: {tree}");
}
