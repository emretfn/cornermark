//! A capture's saved edit (Swift `ProjectFile`, `AppCoordinator.currentImage`): History's Copy
//! and Show Overlay use the edited picture when the capture has one, and the editor's background
//! presets survive in `editor.json` in Swift's `UserDefaults` format.

use std::sync::{Arc, Mutex};

use cornermark::editor::prefs::{BACKGROUND_PRESETS_KEY, Prefs};
use cornermark::editor::project;
use cornermark::history::{History, HistoryActions, Services};
use cornermark::settings::{self, SettingsStore};
use cornermark_capture::Bitmap;
use cornermark_core::capture_store::CaptureStore;
use cornermark_core::document::{BackgroundFill, BackgroundStyle, CaptureKind, Document, EditCommand};
use cornermark_core::geometry::{Rect, Size};
use cornermark_render::{Assets, Image, render};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-saved-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn history_copy_uses_the_saved_edit_and_falls_back_to_the_original() {
    let root = temp("history");
    let copied = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let sink = copied.clone();
    let services = Services {
        clock: Arc::new(|| 1_800_000_000.0),
        local: Arc::new(|_| [2027, 1, 15, 8, 0, 0]),
        copy_png: Arc::new(move |png| {
            sink.lock().unwrap().push(png.to_vec());
            true
        }),
        copy_file: Arc::new(|_| true),
        actions: HistoryActions::unconnected(),
    };
    let history =
        History::new(CaptureStore::open(root.join("History")).unwrap(), settings::shared(SettingsStore::memory()), services, None, None);
    let record = history.add(&Bitmap::filled(200, 300, [30, 160, 90, 255]), CaptureKind::Area, 2.0, None).unwrap();

    history.copy(&record);
    let original = Image::decode_png(&copied.lock().unwrap()[0]).unwrap();
    assert_eq!((original.width(), original.height()), (200, 300), "no edit: the capture itself");

    // An edit saved beside image.png (the editor's or the Swift app's): rotated and cropped.
    let folder = history.store().paths(&record).directory;
    let assets = Assets::new();
    assets.insert("base", Image::filled(200, 300, [30, 160, 90, 255]));
    let doc = Document::new("base", Size::new(200.0, 300.0), 2.0)
        .applying(&EditCommand::SetCrop(Some(Rect::new(0.0, 0.0, 200.0, 120.0))))
        .applying(&EditCommand::RotateClockwise);
    project::write(&doc, &assets, &folder).unwrap();
    assert!(history.store().has_project(&record));

    history.copy(&record);
    let edited = Image::decode_png(&copied.lock().unwrap()[1]).unwrap();
    assert_eq!((edited.width(), edited.height()), (120, 200), "the edited, rotated render");
    assert_eq!(edited, render(&doc, &assets));

    // An unreadable edit falls back to the original, as Swift's `try?` does.
    std::fs::write(folder.join("project.json"), b"{").unwrap();
    history.copy(&record);
    assert_eq!(Image::decode_png(&copied.lock().unwrap()[2]).unwrap(), original);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_project_round_trips_its_document_and_assets() {
    let dir = temp("project");
    let assets = Assets::new();
    assets.insert("base", Image::filled(4, 3, [1, 2, 3, 255]));
    assets.insert("backdrop", Image::filled(2, 2, [200, 100, 0, 255]));
    let mut doc = Document::new("base", Size::new(4.0, 3.0), 1.0);
    doc.background = Some(BackgroundStyle { fill: BackgroundFill::Image { asset: "backdrop".into() }, ..BackgroundStyle::default() });
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/stale.png"), b"x").unwrap();
    project::write(&doc, &assets, &dir).unwrap();
    assert!(!dir.join("assets/stale.png").exists(), "assets no longer used go");
    let json = std::fs::read_to_string(dir.join("project.json")).unwrap();
    assert!(json.starts_with("{\n  \"document\" : {"), "Swift's sorted, pretty JSON: {json}");
    assert!(json.contains("\"version\" : 1"));
    let (back, read_assets) = project::read(&dir).unwrap();
    assert_eq!(back, doc);
    assert_eq!(read_assets.image("backdrop").unwrap(), Image::filled(2, 2, [200, 100, 0, 255]));

    std::fs::write(dir.join("project.json"), json.replace("\"version\" : 1", "\"version\" : 2")).unwrap();
    assert!(project::read(&dir).is_err(), "a newer format is refused");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn background_presets_persist_in_swifts_format() {
    let dir = temp("prefs");
    let path = dir.join("editor.json");
    let prefs = Prefs::open(&path);
    assert!(!prefs.save_background_preset("  ", Some(&BackgroundStyle::default())), "a blank name saves nothing");
    assert!(!prefs.save_background_preset("Brand", None), "no background, nothing to save");
    let style = BackgroundStyle { padding: 96.0, fill: BackgroundFill::Builtin { index: 7 }, ..BackgroundStyle::default() };
    assert!(prefs.save_background_preset(" Brand ", Some(&style)));
    assert!(prefs.save_background_preset("Brand", Some(&BackgroundStyle::default())), "the same name replaces");

    let reopened = Prefs::open(&path);
    let presets = reopened.background_presets();
    assert_eq!(presets.len(), 1);
    assert_eq!((presets[0].name.as_str(), &presets[0].style), ("Brand", &BackgroundStyle::default()));
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let entry = &json[BACKGROUND_PRESETS_KEY][0];
    assert_eq!(entry["style"]["fill"]["builtin"]["index"], 0, "Swift's Codable enum shape");
    assert!(entry["id"].as_str().unwrap().len() == 36);

    reopened.delete_background_preset(presets[0].id);
    assert!(Prefs::open(&path).background_presets().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}
