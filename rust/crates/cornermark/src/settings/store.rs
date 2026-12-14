//! Where settings live (Swift `SettingsStore`): one JSON value, the one Swift keeps under
//! `cornermark.settings`, in a `settings.json` file in the app's data folder.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use super::Settings;
use crate::identity::Identity;

/// The settings and the file they persist to. A change that changes nothing writes nothing.
#[derive(Debug)]
pub struct SettingsStore {
    path: Option<PathBuf>,
    value: Settings,
}

impl Default for SettingsStore {
    fn default() -> SettingsStore {
        SettingsStore::memory()
    }
}

impl SettingsStore {
    /// A store that keeps nothing between runs (headless runs and tests).
    pub fn memory() -> SettingsStore {
        SettingsStore { path: None, value: Settings::default() }
    }

    /// The store saved at `path`. A missing file is the defaults; so is one that cannot be read,
    /// which stays as it is until the next change replaces it, as in Swift.
    pub fn open(path: impl Into<PathBuf>) -> SettingsStore {
        let path = path.into();
        let value = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let looks_like_settings = serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v.is_object());
                if !looks_like_settings {
                    crate::log::error("settings value unreadable, using defaults");
                }
                Settings::from_json(&text)
            }
            Err(_) => Settings::default(),
        };
        SettingsStore { path: Some(path), value }
    }

    pub fn value(&self) -> &Settings {
        &self.value
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Changes the settings and saves them. Returns the old and new value when anything changed.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> Option<(Settings, Settings)> {
        let mut next = self.value.clone();
        change(&mut next);
        let next = next.normalized();
        if next == self.value {
            return None;
        }
        let old = std::mem::replace(&mut self.value, next.clone());
        if let Some(path) = &self.path
            && let Err(e) = write(path, &next.to_json())
        {
            crate::log::error(&format!("settings not saved: {e}"));
        }
        Some((old, next))
    }
}

/// Written beside the file, then moved over it, so a crash never leaves half a file.
fn write(path: &Path, json: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

/// The store the app's windows share.
pub type SharedStore = Arc<Mutex<SettingsStore>>;

pub fn shared(store: SettingsStore) -> SharedStore {
    Arc::new(Mutex::new(store))
}

/// Locks a shared store, surviving a panic elsewhere.
pub fn lock(store: &SharedStore) -> MutexGuard<'_, SettingsStore> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where `id`'s settings live: `~/Library/Application Support/<name>/settings.json` on macOS,
/// `%APPDATA%\<name>\settings.json` on Windows, the XDG config folder elsewhere. In an isolated
/// instance ([`crate::places`]), `<root>/defaults/settings.json`.
pub fn location(id: Identity) -> Option<PathBuf> {
    if let Some(root) = crate::places::isolated_root() {
        return Some(root.join("defaults").join("settings.json"));
    }
    crate::places::data_folder(id).map(|d| d.join("settings.json"))
}

/// Opens the app's store. An isolated instance starts from a clean store each launch, seeded
/// from `<root>/settings.json` when the run provides one (Swift `AppEnvironment.live`).
pub fn open_for(id: Identity) -> SettingsStore {
    let Some(path) = location(id) else { return SettingsStore::memory() };
    if let Some(root) = crate::places::isolated_root() {
        let _ = std::fs::remove_file(&path);
        if let Ok(seed) = std::fs::read_to_string(root.join("settings.json")) {
            let _ = write(&path, &seed);
        }
    }
    SettingsStore::open(path)
}
