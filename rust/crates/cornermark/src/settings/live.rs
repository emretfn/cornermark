//! The Settings window in the running app (Swift `AppCoordinator.showSettings`), and the debug
//! build's `debug/language` and `debug/snapshot` links that drive it (Swift `handleDebug`).

use std::sync::{Arc, OnceLock};

use cornermark_l10n::Language;
use rune::{App, AppHandle, WindowHandle};

use super::system::Live;
use super::{SettingsWindow, SharedStore, window};
use crate::hot_keys::SharedHotKeys;

static WINDOW: OnceLock<(AppHandle<SettingsWindow>, WindowHandle)> = OnceLock::new();

/// Adds the Settings window to `app`, hidden until opened, on the app's settings `store`.
/// The window re-applies and reads the app's global shortcut registrations, `hot_keys`.
pub(crate) fn install<S: 'static>(app: &mut App<S>, store: SharedStore, hot_keys: SharedHotKeys) {
    let handles = app.window(window::spec(store, Arc::new(Live), hot_keys));
    WINDOW.set(handles).ok();
}

/// Shows the Settings window in front, as it was left (pane, scroll). False when the app has no
/// Settings window (headless runs).
pub fn open() -> bool {
    let Some((app, _)) = WINDOW.get() else { return false };
    // Wakes it, so status read from the system (permissions) is read again.
    app.update(|_, _| {});
    app.open();
    true
}

/// Runs a debug build's `debug/<name>` link. `query` holds its items. False when it is not one
/// this build knows or its window is missing: the caller logs it as ignored.
///
/// - `debug/language?name=<item>` picks an item of the language popup in Settings > General,
///   as a click would: a language by its own name, or `system`.
/// - `debug/snapshot?window=settings&path=<png>` writes the Settings window as it is drawn (its
///   own rendered frame; nothing on screen is captured).
pub(crate) fn debug(name: &str, query: &[(String, String)], log: fn(&str)) -> bool {
    let get = |key: &str| query.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    match name {
        "language" => {
            let Some(item) = get("name") else { return false };
            let picked = if item == "system" {
                None
            } else {
                match Language::ALL.iter().find(|l| l.native_name() == item) {
                    Some(l) => Some(*l),
                    None => return false,
                }
            };
            if !open() {
                return false;
            }
            let Some((app, _)) = WINDOW.get() else { return false };
            app.update(move |s, _| {
                s.change(|v| v.language = picked);
                log(&format!("debug language picked={item} now={}", cornermark_l10n::language().code()));
            });
            true
        }
        "snapshot" => {
            let (Some(path), Some("settings")) = (get("path"), get("window").as_deref()) else { return false };
            let Some((app, _)) = WINDOW.get() else { return false };
            app.update(move |_, tx| {
                tx.capture_frame(move |_: &mut SettingsWindow, result, _| {
                    let written = result.ok().and_then(|f| f.to_png()).is_some_and(|png| std::fs::write(&path, png).is_ok());
                    if written {
                        log(&format!("debug snapshot path={path}"));
                    } else {
                        log(&format!("debug snapshot failed path={path}"));
                    }
                });
            });
            true
        }
        _ => false,
    }
}
