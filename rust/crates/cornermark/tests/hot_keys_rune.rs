//! Global shortcuts through Rune's own seam: the app runs headless, where Rune registers
//! shortcuts virtually (no Carbon, no `RegisterHotKey`, no key taken from the user), and a script
//! presses a chord as the system would deliver it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark::Shell;
use cornermark::actions::{HotKey, modifiers};
use cornermark::hot_keys::{self, SharedHotKeys, shortcut};
use cornermark::menu::model::PanelItem;
use cornermark::settings::{SettingsStore, SharedStore, lock, shared};
use cornermark::url_action::AppAction;
use rune::AppHandle;

/// The capture modes of the actions among `performed`.
fn capture_modes(performed: &[PanelItem]) -> Vec<String> {
    performed
        .iter()
        .filter_map(|item| match item {
            PanelItem::Action(id) => match AppAction::make(*id, 5) {
                Some(AppAction::Capture(mode)) => Some(format!("{mode:?}")),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Runs the app with the shortcuts in `store` installed, `before` queued once they are, then
/// presses `chords`. Returns the capture modes the actions run ask for, or the script's error (Rune fails a script
/// that presses a chord nobody registered).
fn press(
    store: SettingsStore,
    before: impl FnOnce(&AppHandle<Shell>, &SharedHotKeys, &SharedStore),
    chords: &[&str],
    name: &str,
) -> Result<Vec<String>, String> {
    let captures = Arc::new(Mutex::new(Vec::new()));
    let store = shared(store);
    let (app, keys) = hot_keys::install(cornermark::app(), store.clone());
    // What the shortcuts ran, read off the app's state while it runs (the script runs about a
    // second past its last chord).
    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let reader = {
        let (seen, running, handle) = (captures.clone(), running.clone(), app.handle());
        std::thread::spawn(move || {
            while running.load(std::sync::atomic::Ordering::SeqCst) {
                let seen = seen.clone();
                handle.update(move |s, _| *seen.lock().unwrap() = capture_modes(&s.performed));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        })
    };
    before(&app.handle(), &keys, &store);
    let dir = std::env::temp_dir().join(format!("cornermark-hot-keys-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (script, tree): (PathBuf, PathBuf) = (dir.join("script.json"), dir.join("tree.json"));
    let mut events: Vec<String> =
        chords.iter().enumerate().map(|(i, c)| format!(r#"{{"t": {}, "shortcut": "{c}"}}"#, 0.1 * (i + 1) as f32)).collect();
    // A quiet event after the chords, on the wall clock (`--realtime`), keeps the app running while
    // the reader catches up: in script time CI's paravirtual Metal ended the run before the reader
    // saw an action.
    events.push(format!(r#"{{"t": {}, "type": "move", "x": 1, "y": 1}}"#, 0.1 * chords.len() as f32 + 0.5));
    std::fs::write(&script, format!("[{}]", events.join(","))).unwrap();
    let result =
        app.args(["--realtime", "--script", script.to_str().unwrap(), "--tree", tree.to_str().unwrap()].map(String::from)).try_run();
    running.store(false, std::sync::atomic::Ordering::SeqCst);
    reader.join().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    result.map(|_| captures.lock().unwrap().clone())
}

#[test]
fn carbon_keys_become_rune_chords_on_us_positions() {
    let chord = |code, mods| shortcut(HotKey::new(code, mods)).map(|s| s.to_string());
    let cs = modifiers::CONTROL | modifiers::SHIFT;
    assert_eq!(chord(19, cs).as_deref(), Some("ctrl+shift+2"));
    assert_eq!(chord(18, cs | modifiers::OPTION).as_deref(), Some("ctrl+alt+shift+1"));
    assert_eq!(chord(40, modifiers::COMMAND | modifiers::SHIFT).as_deref(), Some("shift+super+k"));
    assert_eq!(chord(36, modifiers::CONTROL).as_deref(), Some("ctrl+enter"));
    assert_eq!(chord(49, modifiers::OPTION).as_deref(), Some("alt+space"));
    assert_eq!(chord(122, 0).as_deref(), Some("f1"));
    assert_eq!(chord(33, modifiers::CONTROL).as_deref(), Some("ctrl+bracketleft"));
    // Every key the shortcut recorder can store has a chord.
    for code in 0..128 {
        let name = HotKey::new(code, cs).key_name();
        if cornermark::actions::key_code_named(&name) == Some(code) {
            assert!(chord(code, cs).is_some(), "key code {code} ({name}) has no chord");
        }
    }
    assert_eq!(chord(10, cs), None, "the ISO § key has no Rune key");
}

#[test]
fn a_default_shortcut_pressed_anywhere_runs_its_action() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    // Tests run the dev build, whose defaults add Option: ⌃⌥⇧2 is Capture Area.
    let captures = press(SettingsStore::memory(), |_, _, _| {}, &["ctrl+alt+shift+2", "ctrl+alt+shift+4"], "defaults").unwrap();
    assert_eq!(captures, ["Area", "Fullscreen"]);
}

#[test]
fn a_rebound_shortcut_runs_on_its_new_key_without_a_restart_and_the_old_key_is_let_go() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    // Queued after the launch registration: what a change in Settings does while the app runs.
    let rebind = |handle: &AppHandle<Shell>, keys: &SharedHotKeys, store: &SharedStore| {
        let (keys, store) = (keys.clone(), store.clone());
        handle.update(move |_, _| {
            lock(&store).update(|v| {
                v.custom_shortcuts.insert("area".into(), HotKey::new(40, modifiers::CONTROL | modifiers::OPTION));
            });
            let shortcuts = lock(&store).value().shortcuts();
            hot_keys::lock(&keys).apply(&shortcuts);
        });
    };
    assert_eq!(press(SettingsStore::memory(), rebind, &["ctrl+alt+k"], "rebound").unwrap(), ["Area"]);
    let old = press(SettingsStore::memory(), rebind, &["ctrl+alt+shift+2"], "old");
    assert!(old.is_err(), "the old chord still runs something: {old:?}");
}

#[test]
fn a_shortcut_switched_off_in_the_stored_settings_is_not_registered_at_launch() {
    if !rune::render::Gpu::test_adapter_available() {
        return;
    }
    let mut store = SettingsStore::memory();
    store.update(|v| {
        v.disabled_shortcuts.insert("area".into());
    });
    assert!(press(store, |_, _, _| {}, &["ctrl+alt+shift+2"], "off").is_err());
}
