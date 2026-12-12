//! What the editor remembers between windows (Swift `EditorPreferences`, the background presets
//! part): named background styles. Swift keeps them in `UserDefaults` under
//! `cornermark.presets.background` as a JSON array of `{id, name, style}`; the port keeps the
//! same array in `editor.json` beside `settings.json`, under that key.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark_core::document::{BackgroundStyle, Uuid};
use cornermark_core::document_json::{background_from_json, background_to_json, to_swift_json};
use serde_json::{Value, json};

/// Swift's `UserDefaults` key, also the key in `editor.json`.
pub const BACKGROUND_PRESETS_KEY: &str = "cornermark.presets.background";

/// A named background style (Swift `BackgroundPreset`).
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundPreset {
    pub id: Uuid,
    pub name: String,
    pub style: BackgroundStyle,
}

/// The editor's remembered presets, shared by every editor window. Cloning shares the store.
#[derive(Clone, Default)]
pub struct Prefs(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    path: Option<PathBuf>,
    background_presets: Vec<BackgroundPreset>,
}

impl std::fmt::Debug for Prefs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prefs").finish_non_exhaustive()
    }
}

impl Prefs {
    /// Kept in memory only (tests, tools).
    pub fn memory() -> Prefs {
        Prefs::default()
    }

    /// Read from and written to `path`; a missing or unreadable file starts empty.
    pub fn open(path: impl Into<PathBuf>) -> Prefs {
        let path = path.into();
        let background_presets = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(|v| parse_presets(&v[BACKGROUND_PRESETS_KEY]))
            .unwrap_or_default();
        Prefs(Arc::new(Mutex::new(Inner { path: Some(path), background_presets })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn background_presets(&self) -> Vec<BackgroundPreset> {
        self.lock().background_presets.clone()
    }

    /// Replaces the presets and writes them out.
    pub fn set_background_presets(&self, presets: Vec<BackgroundPreset>) {
        let mut inner = self.lock();
        inner.background_presets = presets;
        let Some(path) = inner.path.clone() else { return };
        let value = json!({ BACKGROUND_PRESETS_KEY: presets_json(&inner.background_presets) });
        drop(inner);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let partial = path.with_extension("json.partial");
        let written = std::fs::write(&partial, to_swift_json(&value, false)).and_then(|()| std::fs::rename(&partial, &path));
        if let Err(e) = written {
            eprintln!("cornermark: editor presets not saved: {e}");
        }
    }

    /// Saves the current background under `name`, replacing a preset of that name (Swift
    /// `saveBackgroundPreset`). A blank name or no background saves nothing.
    pub fn save_background_preset(&self, name: &str, style: Option<&BackgroundStyle>) -> bool {
        let name = name.trim();
        let Some(style) = style else { return false };
        if name.is_empty() {
            return false;
        }
        let mut all = self.background_presets();
        all.retain(|p| p.name != name);
        all.push(BackgroundPreset { id: super::model::new_id(), name: name.to_owned(), style: style.clone() });
        self.set_background_presets(all);
        true
    }

    pub fn delete_background_preset(&self, id: Uuid) {
        let mut all = self.background_presets();
        all.retain(|p| p.id != id);
        self.set_background_presets(all);
    }
}

fn presets_json(presets: &[BackgroundPreset]) -> Value {
    Value::Array(presets.iter().map(|p| json!({ "id": p.id.to_string(), "name": p.name, "style": background_to_json(&p.style) })).collect())
}

/// Presets Swift would read; an entry it would refuse is skipped.
fn parse_presets(v: &Value) -> Vec<BackgroundPreset> {
    let Some(items) = v.as_array() else { return vec![] };
    items
        .iter()
        .filter_map(|p| {
            Some(BackgroundPreset {
                id: Uuid::parse(p["id"].as_str()?)?,
                name: p["name"].as_str()?.to_owned(),
                style: background_from_json(&p["style"]).ok()?,
            })
        })
        .collect()
}
