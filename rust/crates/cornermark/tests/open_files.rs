//! Files the system opens with the app: Finder's Open With on macOS, Explorer's on Windows (which
//! starts the app with the file as an argument, as the installer registers it). Each one runs as
//! Swift's `perform(.openFile(url))`. Headless: no window, no permission.

use std::ffi::OsString;
use std::path::Path;

use cornermark::launch;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn a_launch_argument_that_is_a_path_is_a_file_to_open() {
    let cwd = std::env::temp_dir();
    let file = cwd.join("shot.png");
    assert_eq!(launch::files(&args(&[file.to_str().unwrap()]), None), vec![file]);
}

#[test]
fn a_relative_path_is_taken_from_the_launching_process_folder() {
    let cwd = std::env::temp_dir().join("captures");
    assert_eq!(launch::files(&args(&["shot.png"]), Some(&cwd)), vec![cwd.join("shot.png")]);
}

#[test]
fn links_flags_and_empty_arguments_are_not_files() {
    let got = launch::files(&args(&["cornermark-dev://settings", "--snap", "-x", "", "cornermark://capture-area"]), None);
    assert!(got.is_empty(), "{got:?}");
}

#[cfg(windows)]
#[test]
fn a_windows_drive_path_is_a_file_not_a_link() {
    assert_eq!(
        launch::files(&args(&[r"C:\Users\me\Desktop\shot.png"]), None),
        vec![std::path::PathBuf::from(r"C:\Users\me\Desktop\shot.png")]
    );
}

/// Runs the app headless with `files` opened by the system, returns the element tree as JSON.
fn tree_after_opening(files: &[&Path], name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("cornermark-open-files-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (script, tree) = (dir.join("script.json"), dir.join("tree.json"));
    let list = serde_json::to_string(&files.iter().map(|f| f.to_str().unwrap()).collect::<Vec<_>>()).unwrap();
    std::fs::write(&script, format!(r#"[{{"t": 0.05, "open_files": {list}}}]"#)).unwrap();
    cornermark::app().args(["--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap()].map(String::from)).try_run().unwrap();
    let json = std::fs::read_to_string(&tree).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    json
}

#[test]
fn an_opened_image_goes_to_the_image_editor() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    // A real picture: the open-file action reads it. A bare headless app keeps no History, so
    // the editor (which opens pictures from History) is not there.
    let file = std::env::temp_dir().join(format!("cornermark-open-files-shot-{}.png", std::process::id()));
    std::fs::write(&file, cornermark_render::Image::filled(4, 4, [10, 20, 30, 255]).encode_png(None)).unwrap();
    let tree = tree_after_opening(&[&file], "image");
    std::fs::remove_file(&file).unwrap();
    assert!(tree.contains("Not available yet: image editor"), "the file did not reach the open-file action: {tree}");
}
