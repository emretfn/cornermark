//! A capture's saved edit (Swift `ProjectFileTests`, `CaptureStore.openDocument`): History's Edit
//! opens `project.json` when the capture has one, else `image.png`; the editor writes the edit back
//! in Swift's format.

use cornermark::editor::project;
use cornermark_core::document::{Annotation, AnnotationKind, Rgba, Stroke, Uuid};
use cornermark_core::geometry::Point;
use cornermark_render::{Image, render};

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-editor-project-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn picture() -> Image {
    let rgba: Vec<u8> = (0..40 * 30).flat_map(|i| [(i % 251) as u8, 90, 200, 255]).collect();
    Image::new(40, 30, rgba)
}

#[test]
fn a_capture_without_a_project_opens_its_image() {
    let dir = folder("fresh");
    std::fs::write(dir.join("image.png"), picture().encode_png(None)).unwrap();
    let (doc, assets) = project::open(&dir, 2.0).unwrap();
    assert_eq!((doc.pixel_size.width, doc.pixel_size.height, doc.point_scale), (40.0, 30.0, 2.0));
    assert!(doc.annotations.is_empty());
    assert_eq!(assets.image(&doc.base).unwrap(), picture());
    assert!(project::valid_asset_id(&doc.base), "the base gets a UUID name, as Swift's AssetStore gives it");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_edit_is_written_in_swift_format_and_reopens_equal() {
    let dir = folder("saved");
    std::fs::write(dir.join("image.png"), picture().encode_png(None)).unwrap();
    let (mut doc, assets) = project::open(&dir, 1.0).unwrap();
    doc.annotations.push(Annotation {
        id: Uuid(0x1234),
        kind: AnnotationKind::Line { from: Point::new(1.0, 2.0), to: Point::new(30.0, 20.0) },
        stroke: Stroke { color: Rgba::from_hex(0xE5303A, 1.0), width: 5.0 },
    });
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/stale.png"), b"x").unwrap();
    project::write(&dir, &doc, &assets).unwrap();

    let json = std::fs::read_to_string(dir.join("project.json")).unwrap();
    assert!(json.starts_with("{\n  \"document\" : {"), "{json}");
    assert!(json.ends_with("\"version\" : 1\n}"), "{json}");
    assert!(dir.join(format!("assets/{}.png", doc.base)).exists());
    assert!(!dir.join("assets/stale.png").exists(), "assets the document no longer uses go");

    let (again, assets2) = project::open(&dir, 1.0).unwrap();
    // serde_json reads a double to within an ulp, so compare what it draws and where it sits.
    assert_eq!((again.base.as_str(), again.pixel_size, again.annotations.len()), (doc.base.as_str(), doc.pixel_size, 1));
    assert_eq!(again.annotations[0].kind, doc.annotations[0].kind);
    assert_eq!(render(&again, &assets2), render(&doc, &assets));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_newer_or_unsafe_project_is_refused() {
    let dir = folder("refused");
    std::fs::write(dir.join("project.json"), r#"{"document":{},"version":2}"#).unwrap();
    assert!(project::read(&dir).is_err());
    assert!(!project::valid_asset_id("../x") && !project::valid_asset_id(".hidden") && !project::valid_asset_id(""));
    std::fs::remove_dir_all(&dir).unwrap();
}
