//! The first launch after the Swift app (M1): its preferences are imported once, and its data is
//! left as it is.
//!
//! - Settings: the Swift `cornermark.settings` value (JSON as Data in the preferences file) is
//!   `settings.json` as is (learnings/S2.md).
//! - Editor: `cornermark.palette.favorites`, `cornermark.presets.style` and
//!   `cornermark.presets.background` go into `editor.json` under the same keys (`editor::prefs`).
//! - `cornermark.inputMonitoringAsked` true → an empty [`INPUT_MONITORING_ASKED_FILE`] beside
//!   `settings.json`, where the recording's input sources remember it (R5).
//! - History needs no copy: the Rust app keeps it in the Swift app's own folder, in the same
//!   format (`history::location`, learnings/C8.md).
//!
//! The preferences file is only read, straight from disk (`~/Library/Preferences/<bundle id>.plist`),
//! never through `UserDefaults`. Anything the Rust app already has wins. Windows has no Swift app,
//! so nothing is imported there.

use std::path::{Path, PathBuf};

use cornermark_core::document_json::to_swift_json;
use cornermark_core::plist::{self, Value};
use serde_json::{Map, Value as Json};

use crate::identity::Identity;

/// The Swift app's settings key.
pub const SETTINGS_KEY: &str = "cornermark.settings";
/// The Swift editor's keys, in the order they are imported.
pub const EDITOR_KEYS: [&str; 3] = ["cornermark.palette.favorites", "cornermark.presets.style", "cornermark.presets.background"];
/// Swift `RecordingSourceToggles.inputAskedKey`: Input Monitoring was asked for once.
pub const INPUT_MONITORING_ASKED_KEY: &str = "cornermark.inputMonitoringAsked";
/// The empty file that says Input Monitoring was asked for (R5's `InputServices::asked`).
pub const INPUT_MONITORING_ASKED_FILE: &str = "input-monitoring-asked";
/// The record that the import ran, in the app's data folder.
pub const RECORD: &str = "swift-import.json";

/// What [`import_once`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Import {
    /// An earlier launch imported already; nothing was read.
    AlreadyDone,
    /// The import ran (possibly finding nothing) and will not run again.
    Done(Imported),
}

/// What came across from the Swift app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// `settings.json` was written from the Swift settings.
    pub settings: bool,
    /// The editor keys written into `editor.json`.
    pub editor_keys: Vec<&'static str>,
    pub input_monitoring_asked: bool,
}

/// Imports the preferences file at `preferences` into the data folder `folder` (where
/// `settings.json` and `editor.json` live), unless that already happened. `preferences` is only read.
pub fn import_once(preferences: &Path, folder: &Path) -> Import {
    let record = folder.join(RECORD);
    if record.exists() {
        return Import::AlreadyDone;
    }
    let top = std::fs::read(preferences).ok().and_then(|bytes| plist::parse(&bytes));
    let data = |key: &str| match top.as_ref().and_then(|t| t.get(key)) {
        Some(Value::Data(d)) => Some(d.clone()),
        _ => None,
    };
    let mut imported = Imported {
        input_monitoring_asked: matches!(top.as_ref().and_then(|t| t.get(INPUT_MONITORING_ASKED_KEY)), Some(Value::Bool(true))),
        ..Imported::default()
    };

    let settings = folder.join("settings.json");
    if !settings.exists()
        && let Some(bytes) = data(SETTINGS_KEY)
    {
        match write(&settings, &bytes) {
            Ok(()) => imported.settings = true,
            Err(e) => eprintln!("cornermark: swift import: settings not written: {e}"),
        }
    }

    let editor = folder.join("editor.json");
    // An editor.json that is not an object is the Rust app's own business: left alone.
    let object = match std::fs::read(&editor) {
        Err(_) => Some(Map::new()),
        Ok(bytes) => match serde_json::from_slice::<Json>(&bytes) {
            Ok(Json::Object(o)) => Some(o),
            _ => None,
        },
    };
    if let Some(mut object) = object {
        let mut added = vec![];
        for key in EDITOR_KEYS {
            if object.contains_key(key) {
                continue;
            }
            if let Some(value) = data(key).and_then(|d| serde_json::from_slice::<Json>(&d).ok()) {
                object.insert(key.to_owned(), value);
                added.push(key);
            }
        }
        if !added.is_empty() {
            match write(&editor, to_swift_json(&Json::Object(object), false).as_bytes()) {
                Ok(()) => imported.editor_keys = added,
                Err(e) => eprintln!("cornermark: swift import: editor presets not written: {e}"),
            }
        }
    }

    let asked = folder.join(INPUT_MONITORING_ASKED_FILE);
    if imported.input_monitoring_asked
        && !asked.exists()
        && let Err(e) = write(&asked, b"")
    {
        eprintln!("cornermark: swift import: input monitoring flag not written: {e}");
    }

    let note = serde_json::json!({
        "settings": imported.settings,
        "editor": imported.editor_keys,
        INPUT_MONITORING_ASKED_KEY: imported.input_monitoring_asked,
    });
    if let Err(e) = write(&record, to_swift_json(&note, false).as_bytes()) {
        eprintln!("cornermark: swift import: not recorded, will run again: {e}");
    }
    Import::Done(imported)
}

/// The Swift build's preferences file for the same identity, under `home`.
pub fn swift_preferences(id: Identity, home: &Path) -> PathBuf {
    home.join("Library").join("Preferences").join(format!("{}.plist", id.bundle_id))
}

/// Runs the import for this Mac's Swift app before the settings are opened. Nothing on Windows,
/// and nothing for an isolated instance, which starts from its own seed (`settings::open_for`).
pub fn at_launch(id: Identity) -> Option<Import> {
    if !cfg!(target_os = "macos") || (cfg!(debug_assertions) && std::env::var_os(crate::settings::ISOLATED_ROOT).is_some()) {
        return None;
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let folder = crate::settings::location(id)?.parent()?.to_path_buf();
    let import = import_once(&swift_preferences(id, &home), &folder);
    if let Import::Done(i) = &import {
        eprintln!(
            "cornermark: swift import settings={} editor={} inputMonitoringAsked={}",
            i.settings,
            i.editor_keys.len(),
            i.input_monitoring_asked
        );
    }
    Some(import)
}

/// Written beside the file, then moved over it.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.import");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
