//! Links that name files (`open`, `edit-recording`, `record/test-window?editor=`) succeed only for
//! files that exist; F1 could not record these, so they are checked here on a scratch folder.

use std::path::{Path, PathBuf};

use cornermark::url_action::{AppAction, UrlCommandError, parse};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("cornermark-url-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // The path the parser answers with is the resolved one (`/private/var/…` on macOS). Windows
        // would resolve to a verbatim `\\?\` path, which no link writes.
        Scratch(if cfg!(windows) { dir } else { std::fs::canonicalize(&dir).unwrap() })
    }
    fn file(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        p
    }
    #[cfg_attr(windows, allow(dead_code))]
    fn project(&self, name: &str) -> PathBuf {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("project.json"), b"{}").unwrap();
        folder
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A path as a link writes it: percent-encoded except `/._-` and alphanumerics (the verify skill's encoding).
fn encode(p: &Path) -> String {
    let s = p.to_str().unwrap().replace('\\', "/");
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"/._-:".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn open(path: &str) -> Result<AppAction, UrlCommandError> {
    parse(&format!("cornermark-dev://open?path={path}"), "cornermark-dev", 5)
}

#[cfg(unix)]
#[test]
fn an_existing_image_opens_by_absolute_path_or_file_url() {
    let s = Scratch::new("image");
    let png = s.file("shot one.png");
    assert_eq!(open(&encode(&png)), Ok(AppAction::OpenFile(png.clone())));
    assert_eq!(open(&format!("file://{}", encode(&png))), Ok(AppAction::OpenFile(png.clone())));
    let upper = s.file("photo.JPEG");
    assert_eq!(open(&encode(&upper)), Ok(AppAction::OpenFile(upper)));
}

#[cfg(unix)]
#[test]
fn a_file_that_is_no_image_or_video_is_refused() {
    let s = Scratch::new("notimage");
    let txt = s.file("notes.txt");
    let raw = txt.to_str().unwrap().to_owned();
    assert_eq!(open(&encode(&txt)), Err(UrlCommandError::InvalidFile(raw)));
    let folder = s.0.join("folder.png");
    std::fs::create_dir_all(&folder).unwrap();
    assert!(matches!(open(&encode(&folder)), Err(UrlCommandError::InvalidFile(_))));
}

#[cfg(unix)]
#[test]
fn a_video_opens_as_a_new_project_and_a_project_folder_opens_in_the_editor() {
    let s = Scratch::new("video");
    let mov = s.file("take.mov");
    assert_eq!(open(&encode(&mov)), Ok(AppAction::OpenFile(mov)));
    let project = s.project("Clip.cornermarkvideo");
    assert_eq!(open(&encode(&project)), Ok(AppAction::OpenRecording(project.clone())));
    // A folder without project.json is not a project.
    let empty = s.0.join("Empty.cornermarkvideo");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(matches!(open(&encode(&empty)), Err(UrlCommandError::InvalidFile(_))));
}

#[cfg(unix)]
#[test]
fn a_symlink_resolves_to_the_file_it_points_at() {
    let s = Scratch::new("link");
    let png = s.file("real.png");
    let link = s.0.join("alias.png");
    std::os::unix::fs::symlink(&png, &link).unwrap();
    assert_eq!(open(&encode(&link)), Ok(AppAction::OpenFile(png)));
}

#[cfg(unix)]
#[test]
fn edit_recording_opens_or_exports_a_project() {
    let s = Scratch::new("edit");
    let project = s.project("Rec.cornermarkvideo");
    let p = encode(&project);
    let link = |q: &str| parse(&format!("cornermark-dev://edit-recording?{q}"), "cornermark-dev", 5);
    assert_eq!(link(&format!("path={p}")), Ok(AppAction::OpenRecording(project.clone())));
    assert_eq!(link(&format!("path={p}&export=1")), Ok(AppAction::ExportRecording(project.clone())));
    assert_eq!(link(&format!("path={p}&export=yes")), Ok(AppAction::OpenRecording(project.clone())));
    // An image is not a project.
    let png = s.file("a.png");
    assert!(matches!(link(&format!("path={}", encode(&png))), Err(UrlCommandError::InvalidProject(_))));
}

#[cfg(unix)]
#[test]
fn the_test_window_can_film_a_project_in_the_editor() {
    let s = Scratch::new("film");
    let project = s.project("Film.cornermarkvideo");
    let link = format!("cornermark-dev://record/test-window?editor={}&scene=E2", encode(&project));
    assert_eq!(parse(&link, "cornermark-dev", 5), Ok(AppAction::FilmVideoEditor { folder: project.clone(), scene: "E2".into() }));
    let no_scene = format!("cornermark-dev://record/test-window?editor={}", encode(&project));
    assert_eq!(parse(&no_scene, "cornermark-dev", 5), Ok(AppAction::FilmVideoEditor { folder: project, scene: String::new() }));
    assert_eq!(
        parse("cornermark-dev://record/test-window?editor=", "cornermark-dev", 5),
        Err(UrlCommandError::InvalidProject(String::new()))
    );
}

/// Windows paths are absolute with a drive letter, which Swift never saw (docs/windows-deviations.md).
#[cfg(windows)]
#[test]
fn a_drive_path_opens_on_windows() {
    let s = Scratch::new("drive");
    let png = s.file("shot.png");
    let resolved = cornermark::url_action::validated_image(png.to_str().unwrap()).unwrap();
    assert_eq!(open(&encode(&png)), Ok(AppAction::OpenFile(resolved.clone())));
    assert_eq!(open(&format!("file:///{}", encode(&png))), Ok(AppAction::OpenFile(resolved)));
}
