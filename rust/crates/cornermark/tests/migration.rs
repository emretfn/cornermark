//! The one-time import of the Swift app's data (M1), against copies of what the Swift app wrote
//! (fixtures/golden/migration) in a scratch folder. Nothing here reads or writes this machine's
//! real preferences or history.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cornermark::editor::prefs::Prefs;
use cornermark::migration::{self, Import};
use cornermark::settings::{Settings, SettingsStore};
use cornermark_core::capture_store::{CaptureFilter, CaptureStore};
use serde_json::Value;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/migration");
const PLIST: &str = "local.emretufan.cornermark.plist";

fn expected() -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{FIXTURES}/expected.json")).unwrap()).unwrap()
}

/// Equal as JSON values, numbers by value.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// A scratch copy of the Swift app's world: `Preferences/<id>.plist` and
/// `Application Support/Cornermark/History`, with the Rust app's data folder beside the history
/// as on a real Mac.
struct Mac {
    root: PathBuf,
}

impl Mac {
    fn new(name: &str) -> Mac {
        let root = std::env::temp_dir().join(format!("cornermark-migration-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        copy_tree(Path::new(FIXTURES), &root.join("fixture"));
        std::fs::create_dir_all(root.join("Preferences")).unwrap();
        std::fs::rename(root.join("fixture").join(PLIST), root.join("Preferences").join(PLIST)).unwrap();
        std::fs::create_dir_all(root.join("Application Support/Cornermark")).unwrap();
        std::fs::rename(root.join("fixture/History"), root.join("Application Support/Cornermark/History")).unwrap();
        std::fs::remove_dir_all(root.join("fixture")).unwrap();
        Mac { root }
    }
    fn preferences(&self) -> PathBuf {
        self.root.join("Preferences").join(PLIST)
    }
    fn folder(&self) -> PathBuf {
        self.root.join("Application Support/Cornermark")
    }
    fn history(&self) -> PathBuf {
        self.folder().join("History")
    }
    fn import(&self) -> Import {
        migration::import_once(&self.preferences(), &self.folder())
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every file under `dir` with its bytes and modification time.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
                out.insert(path.clone(), (std::fs::read(&path).unwrap(), modified));
            }
        }
    }
    out
}

#[test]
fn imports_the_swift_apps_settings_as_swift_reads_them() {
    let mac = Mac::new("settings");
    let expected = expected();
    let Import::Done(imported) = mac.import() else { panic!("first launch imports") };
    assert!(imported.settings);
    let path = mac.folder().join("settings.json");
    // The Swift `cornermark.settings` value, byte for byte.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected["settings"].as_str().unwrap());
    let store = SettingsStore::open(&path);
    let ours: Value = serde_json::from_str(&store.value().to_json()).unwrap();
    let swift: Value = serde_json::from_str(expected["settingsRead"].as_str().unwrap()).unwrap();
    assert!(same(&ours, &swift), "ours:  {ours}\nswift: {swift}");
    assert_ne!(store.value(), &Settings::default());
}

#[test]
fn imports_the_editors_favourites_and_presets() {
    let mac = Mac::new("editor");
    let expected = expected();
    let Import::Done(imported) = mac.import() else { panic!("first launch imports") };
    assert_eq!(imported.editor_keys.len(), 3);
    let editor: Value = serde_json::from_str(&std::fs::read_to_string(mac.folder().join("editor.json")).unwrap()).unwrap();
    for (key, raw) in expected["editor"].as_object().unwrap() {
        let swift: Value = serde_json::from_str(raw.as_str().unwrap()).unwrap();
        assert!(same(&editor[key], &swift), "{key}: {} vs {swift}", editor[key]);
    }
    let names: Vec<String> = Prefs::open(mac.folder().join("editor.json")).background_presets().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Dusk", "Plain"]);
    assert!(imported.input_monitoring_asked);
    let asked = mac.folder().join(migration::INPUT_MONITORING_ASKED_FILE);
    assert_eq!(std::fs::read(asked).unwrap(), b"");
}

#[test]
fn the_swift_history_is_read_in_place_and_left_untouched() {
    let mac = Mac::new("history");
    let before = snapshot(&mac.history());
    let preferences_before = snapshot(&mac.root.join("Preferences"));
    assert!(matches!(mac.import(), Import::Done(_)));
    let store = CaptureStore::open(mac.history()).unwrap();
    let ids: Vec<String> = store.list(&CaptureFilter::default()).iter().map(|r| r.id.to_string()).collect();
    let swift: Vec<String> = expected()["history"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
    assert_eq!(ids, swift);
    for record in store.list(&CaptureFilter::default()) {
        assert!(store.paths(&record).image.is_file(), "{}", record.directory_name);
    }
    assert_eq!(snapshot(&mac.history()), before, "history files changed");
    assert_eq!(snapshot(&mac.root.join("Preferences")), preferences_before, "the Swift preferences changed");
}

#[test]
fn the_import_runs_once() {
    let mac = Mac::new("once");
    assert!(matches!(mac.import(), Import::Done(_)));
    // The user changes a setting in the Rust app, then removes editor.json.
    let path = mac.folder().join("settings.json");
    let mut store = SettingsStore::open(&path);
    store.update(|s| s.timer_seconds = 3);
    std::fs::remove_file(mac.folder().join("editor.json")).unwrap();
    let after = std::fs::read(&path).unwrap();
    assert_eq!(mac.import(), Import::AlreadyDone);
    assert_eq!(std::fs::read(&path).unwrap(), after);
    assert!(!mac.folder().join("editor.json").exists());
}

#[test]
fn settings_the_rust_app_already_has_are_kept() {
    let mac = Mac::new("kept");
    let path = mac.folder().join("settings.json");
    std::fs::write(&path, r#"{"timerSeconds":4}"#).unwrap();
    std::fs::write(mac.folder().join("editor.json"), r#"{"cornermark.presets.background":[]}"#).unwrap();
    let Import::Done(imported) = mac.import() else { panic!("imports what is missing") };
    assert!(!imported.settings);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"timerSeconds":4}"#);
    let editor: Value = serde_json::from_str(&std::fs::read_to_string(mac.folder().join("editor.json")).unwrap()).unwrap();
    assert_eq!(editor["cornermark.presets.background"], serde_json::json!([]));
    assert!(editor["cornermark.palette.favorites"].is_array());
    assert_eq!(imported.editor_keys, ["cornermark.palette.favorites", "cornermark.presets.style"]);
}

#[test]
fn without_the_swift_app_nothing_is_imported_and_it_is_not_tried_again() {
    let mac = Mac::new("none");
    std::fs::remove_file(mac.preferences()).unwrap();
    let Import::Done(imported) = mac.import() else { panic!("done, with nothing") };
    assert!(!imported.settings && imported.editor_keys.is_empty() && !imported.input_monitoring_asked);
    assert!(!mac.folder().join("settings.json").exists());
    assert!(!mac.folder().join("editor.json").exists());
    assert!(!mac.folder().join(migration::INPUT_MONITORING_ASKED_FILE).exists());
    // The Swift app installed later does not override the Rust app's settings.
    std::fs::copy(format!("{FIXTURES}/{PLIST}"), mac.preferences()).unwrap();
    assert_eq!(mac.import(), Import::AlreadyDone);
}

#[test]
fn a_damaged_preferences_file_imports_nothing() {
    let mac = Mac::new("damaged");
    std::fs::write(mac.preferences(), b"bplist00 not really").unwrap();
    let Import::Done(imported) = mac.import() else { panic!("done, with nothing") };
    assert!(!imported.settings);
    assert!(!mac.folder().join("settings.json").exists());
    assert_eq!(std::fs::read(mac.preferences()).unwrap(), b"bplist00 not really");
}

#[test]
fn the_swift_preferences_file_is_the_bundles_own() {
    let id = cornermark::identity::RELEASE;
    let home = Path::new("/Users/me");
    assert_eq!(migration::swift_preferences(id, home), Path::new("/Users/me/Library/Preferences/local.emretufan.cornermark.plist"));
    let dev = cornermark::identity::DEV;
    assert_eq!(migration::swift_preferences(dev, home), Path::new("/Users/me/Library/Preferences/local.emretufan.cornermark.dev.plist"));
}
