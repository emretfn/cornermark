//! Settings survive a restart (Swift `checkSettingsModel`): one JSON value in one file.

use cornermark::actions::{ActionId, HotKey, modifiers};
use cornermark::settings::{AfterCapture, ScreenCorner, Settings, SettingsStore};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("Cornermark Dev").join("settings.json")
}

#[test]
fn a_fresh_store_holds_the_swift_defaults() {
    let s = SettingsStore::open(temp("fresh"));
    let v = s.value();
    assert_eq!(v, &Settings::default());
    assert!(v.after_capture.contains(AfterCapture::SHOW_OVERLAY) && v.after_capture.contains(AfterCapture::COPY));
    assert!(!v.after_capture.contains(AfterCapture::SAVE));
    assert_eq!((v.overlay_corner, v.retention_days, v.overlay_auto_close()), (ScreenCorner::BottomRight, 30, Some(8.0)));
}

#[test]
fn a_change_survives_a_restart() {
    let path = temp("restart");
    let mut s = SettingsStore::open(&path);
    let changed = s.update(|v| {
        v.timer_seconds = 12;
        v.set_overlay_auto_close(None);
        v.custom_shortcuts.insert("area".into(), HotKey::new(40, modifiers::CONTROL | modifiers::SHIFT));
        v.disabled_shortcuts.insert("ocr".into());
    });
    assert!(changed.is_some());
    let again = SettingsStore::open(&path);
    assert_eq!(again.value(), s.value());
    assert_eq!(again.value().overlay_auto_close(), None, "auto-close Never survives as Never");
    assert_eq!(again.value().hot_key(ActionId::Area), Some(HotKey::new(40, modifiers::CONTROL | modifiers::SHIFT)));
    assert_eq!(again.value().hot_key(ActionId::Ocr), None);
}

#[test]
fn a_change_that_changes_nothing_is_not_a_change() {
    let path = temp("same");
    let mut s = SettingsStore::open(&path);
    assert!(s.update(|v| v.timer_seconds = 5).is_none());
    assert!(!path.exists(), "nothing is written");
    let (old, new) = s.update(|v| v.timer_seconds = 20).expect("changed");
    assert_eq!((old.timer_seconds, new.timer_seconds), (5, 20));
}

#[test]
fn changes_are_clamped() {
    let mut s = SettingsStore::memory();
    s.update(|v| {
        v.timer_seconds = 0;
        v.retention_days = 99_999;
        v.auto_close_seconds = 0.2;
    });
    assert_eq!((s.value().timer_seconds, s.value().retention_days, s.value().auto_close_seconds), (1, 3650, 1.0));
}

#[test]
fn an_unreadable_file_is_the_defaults_until_the_next_change() {
    let path = temp("broken");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "not json").unwrap();
    let mut s = SettingsStore::open(&path);
    assert_eq!(s.value(), &Settings::default());
    s.update(|v| v.play_sound = false);
    assert!(!SettingsStore::open(&path).value().play_sound);
}
