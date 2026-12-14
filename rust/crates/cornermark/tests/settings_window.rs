//! The Settings window drawn headless and driven by the pointer and keys (the scenarios of Swift
//! `HarnessShell/ChecksWindows.swift` `checkSettingsWindow` and `checkSettingsLayout`). The system
//! is a fake: no permission is read or asked for, no login item or System Settings is touched.

use std::sync::Arc;

use cornermark::actions::{ActionId, HotKey, modifiers};
use cornermark::hot_keys::{self, HotKeys, RegisterError};
use cornermark::settings::form::metrics;
use cornermark::settings::system::{Access, Fake, PrivacyPane, Request};
use cornermark::settings::window::{self, SCROLL_KEY};
use cornermark::settings::{AfterCapture, Pane, SaveFormat, ScreenCorner, Settings, SettingsStore, SettingsWindow, Size3, lock, shared};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

struct World {
    rt: Runtime<SettingsWindow>,
    fake: Arc<Fake>,
    /// Stands in for the system's global shortcuts: nothing is registered for real.
    registrar: hot_keys::Fake,
}

fn world_with(store: SettingsStore) -> World {
    let fake = Arc::new(Fake::default());
    let registrar = hot_keys::Fake::default();
    let keys = hot_keys::shared(HotKeys::new(Box::new(registrar.clone())));
    // Registered at launch, as the app does.
    hot_keys::lock(&keys).apply(&store.value().shortcuts());
    let app = window::app_with(shared(store), fake.clone(), keys);
    let mut rt = app.headless_runtime(metrics::WINDOW, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    World { rt, fake, registrar }
}

fn world() -> World {
    world_with(SettingsStore::memory())
}

impl World {
    fn settings(&self) -> Settings {
        lock(&self.rt.state.store).value().clone()
    }

    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.try_find(key).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn try_find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    /// Scrolls the page until `key` is in view, as a person would before clicking it.
    fn reveal(&mut self, key: &str) {
        for _ in 0..40 {
            let [_, y, _, h] = self.find(key).rect;
            let middle = y + h / 2.0;
            if (60.0..500.0).contains(&middle) {
                return;
            }
            self.rt.wheel(480.0, 280.0, 280.0 - middle);
            for _ in 0..20 {
                self.rt.frame(1.0 / 60.0);
            }
        }
    }

    fn click(&mut self, key: &str) {
        self.reveal(key);
        let [x, y, w, h] = self.find(key).rect;
        self.click_at(x + w / 2.0, y + h / 2.0);
    }

    fn click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frame();
    }

    fn show(&mut self, pane: Pane) {
        self.click(&format!("settings.sidebar.{}", pane.id()));
    }

    /// Opens the popup `key` and picks the item titled `title`.
    fn pick(&mut self, key: &str, title: &str) {
        self.click(key);
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
        let item = self
            .rt
            .elements()
            .into_iter()
            .find(|e| e.role == "menuitemradio" && (e.label.as_deref() == Some(title) || e.text.as_deref() == Some(title)))
            .unwrap_or_else(|| panic!("{key} offers no {title}"));
        let [x, y, w, h] = item.rect;
        self.click_at(x + w / 2.0, y + h / 2.0);
    }

    fn texts(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    fn text_of(&self, key: &str) -> String {
        self.find(key).text.unwrap_or_default()
    }

    /// Whether the checkbox screen readers know as `name` reads as checked.
    fn checked(&self, name: &str) -> bool {
        fn walk(n: &serde_json::Value, name: &str) -> Option<bool> {
            if n.get("role").and_then(|r| r.as_str()) == Some("check-box") && n.get("name").and_then(|r| r.as_str()) == Some(name) {
                return Some(n.get("states").and_then(|s| s.as_array()).is_some_and(|s| s.iter().any(|x| x == "checked")));
            }
            n.get("children").and_then(|c| c.as_array()).into_iter().flatten().find_map(|c| walk(c, name))
        }
        walk(&self.rt.accessibility_json(), name).unwrap_or_else(|| panic!("no checkbox named {name}"))
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }
}

#[test]
fn the_sidebar_lists_eight_panes_in_swift_order_and_general_is_shown_first() {
    let w = world();
    let titles: Vec<String> = Pane::ALL.iter().map(|p| p.title()).collect();
    assert_eq!(titles, ["General", "Shortcuts", "Quick Access", "Capture", "Recording", "Audio", "Camera", "Permissions"]);
    assert_eq!(w.rt.state.pane, Pane::General);
    assert!(w.try_find("settings.page.general").is_some());
    let ids = ["general", "shortcuts", "quick-access", "capture", "recording", "audio", "camera", "permissions"];
    let rects: Vec<[f32; 4]> = ids.iter().map(|id| w.find(&format!("settings.sidebar.{id}")).rect).collect();
    for r in &rects {
        assert_eq!((r[0], r[2], r[3]), (12.0, 176.0, 28.0), "sidebar items are 176 wide, control tall, s12 from the left: {r:?}");
    }
    assert_eq!(rects[0][1], 44.0, "the first item starts 44 pt down, under the window buttons");
    for pair in rects.windows(2) {
        assert_eq!(pair[1][1] - (pair[0][1] + pair[0][3]), 2.0, "sidebar items are s2 apart");
    }
    let sidebar = w.find("settings.sidebar").rect;
    assert_eq!(sidebar, [0.0, 0.0, 200.0, 560.0], "the sidebar is 200 wide and fills the window's height");
}

#[test]
fn clicking_a_sidebar_item_shows_that_pane_only_and_never_resizes_the_window() {
    let mut w = world();
    for pane in Pane::ALL {
        w.show(pane);
        assert_eq!(w.rt.state.pane, pane);
        assert!(w.try_find(&format!("settings.page.{}", pane.id())).is_some(), "{pane:?} page shown");
        let others =
            Pane::ALL.iter().filter(|p| **p != pane).filter(|p| w.try_find(&format!("settings.page.{}", p.id())).is_some()).count();
        assert_eq!(others, 0, "only {pane:?} is shown");
        assert_eq!(w.find("settings.window").rect, [0.0, 0.0, 760.0, 560.0]);
    }
}

#[test]
fn every_page_is_560_wide_with_512_wide_cards_on_the_s24_inset_and_rows_at_least_44_tall() {
    let mut w = world();
    for pane in Pane::ALL {
        w.show(pane);
        let page = w.find(&format!("settings.page.{}", pane.id())).rect;
        assert_eq!(page[2], 560.0, "{pane:?}");
        let cards: Vec<ElementInfo> =
            w.rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("settings.card."))).collect();
        assert!(!cards.is_empty(), "{pane:?} has cards");
        for c in &cards {
            assert_eq!(c.rect[2], 512.0, "{pane:?}: cards are 512 wide");
            assert_eq!(c.rect[0] - page[0], 24.0, "{pane:?}: cards sit s24 in");
            assert!(c.rect[3] >= 44.0, "{pane:?}: a card holds at least one 44 pt row");
        }
    }
}

#[test]
fn general_checkboxes_mirror_after_capture_and_change_it() {
    let mut w = world();
    assert!(w.checked("Copy to clipboard") && !w.checked("Save to folder"));
    w.click("general.after.save");
    assert!(w.settings().after_capture.contains(AfterCapture::SAVE), "ticking Save to folder updates settings");
    w.click("general.after.copy");
    assert!(!w.settings().after_capture.contains(AfterCapture::COPY), "unticking Copy updates settings");
    w.click("general.after.openEditor");
    assert!(w.settings().after_capture.contains(AfterCapture::OPEN_EDITOR));
    assert!(w.checked("Save to folder") && !w.checked("Copy to clipboard"));
    if cornermark_platform::SUPPORTS.capture_sound {
        w.click("general.sound");
        assert!(!w.settings().play_sound);
    } else {
        assert!(w.try_find("general.sound").is_none(), "hidden where the system has no capture sound");
    }
    w.click("general.checkForUpdates");
    assert!(!w.settings().check_for_updates_automatically);
    assert!(w.texts().iter().any(|t| t.contains("Version 0.2.1.") && t.contains("sends no personal data")));
    w.click("general.checkForUpdates");
    assert!(w.settings().check_for_updates_automatically);
}

#[test]
fn general_format_popup_switches_between_png_and_jpeg() {
    let mut w = world();
    w.pick("general.format", "JPEG");
    assert_eq!(w.settings().image_format, SaveFormat::Jpeg);
    w.pick("general.format", "PNG");
    assert_eq!(w.settings().image_format, SaveFormat::Png);
}

#[test]
fn general_save_folder_is_chosen_shown_and_reset() {
    let mut w = world();
    assert_eq!(w.text_of("general.folder"), "/Users/test/Desktop");
    w.fake.with(|s| s.picked_folder = Some("/tmp/picked".into()));
    w.click("general.chooseFolder");
    assert_eq!(w.settings().save_folder.as_deref(), Some("/tmp/picked"));
    assert_eq!(w.text_of("general.folder"), "/tmp/picked");
    w.click("general.resetFolder");
    assert_eq!(w.settings().save_folder, None);
    assert_eq!(w.text_of("general.folder"), "/Users/test/Desktop", "Use Desktop resets to the default folder");
    assert!(w.texts().iter().any(|t| t.contains("Cornermark YYYY-MM-DD at HH.MM.SS.png")));
}

#[test]
fn launch_at_login_registers_the_login_item_and_a_failure_reverts_it_and_says_why() {
    let mut w = world();
    w.click("general.launchAtLogin");
    assert!(w.settings().launch_at_login && w.fake.get().login_item, "registers");
    w.click("general.launchAtLogin");
    assert!(!w.settings().launch_at_login && !w.fake.get().login_item, "and unregisters");
    assert!(w.try_find("general.launchAtLogin.note").is_none(), "no error, no note");
    w.fake.with(|s| s.login_failure = Some("not allowed".into()));
    w.click("general.launchAtLogin");
    assert!(!w.settings().launch_at_login, "a failing login item reverts the setting");
    assert!(w.text_of("general.launchAtLogin.note").contains("not allowed"), "the failure is shown in the pane");
    w.fake.with(|s| s.login_failure = None);
    w.click("general.launchAtLogin");
    assert!(w.settings().launch_at_login);
    assert!(w.try_find("general.launchAtLogin.note").is_none(), "a later success hides the note");
}

#[test]
fn the_language_popup_offers_system_then_every_language_by_its_own_name() {
    let mut w = world();
    w.click("general.language");
    for _ in 0..30 {
        w.rt.frame(1.0 / 60.0);
    }
    let items: Vec<String> = w.rt.elements().into_iter().filter(|e| e.role == "menuitemradio").filter_map(|e| e.label.or(e.text)).collect();
    let mut expected = vec!["System".to_owned()];
    expected.extend(cornermark_l10n::Language::ALL.iter().map(|l| l.native_name().to_owned()));
    assert_eq!(items, expected);
}

#[test]
fn shortcuts_record_a_new_key_refuse_one_without_modifiers_and_switch_off_with_delete() {
    let mut w = world();
    w.show(Pane::Shortcuts);
    let default = w.settings().hot_key(ActionId::Area).expect("a default");
    assert_eq!(w.registrar.action_on(default), Some(ActionId::Area), "the default is registered at launch");
    assert_eq!(w.text_of("shortcutStatus.area"), "Active");

    w.click("shortcut.area");
    assert!(w.rt.state.recorder.is_recording(ActionId::Area));
    w.key(Key::Text("k".into()), Mods { ctrl: true, alt: true, ..Mods::default() });
    let custom = HotKey::new(40, modifiers::CONTROL | modifiers::OPTION);
    assert_eq!(w.settings().custom_shortcuts.get("area"), Some(&custom), "recording Ctrl+Opt+K stores the shortcut");
    assert!(!w.rt.state.recorder.is_recording(ActionId::Area));
    assert_eq!(w.registrar.action_on(custom), Some(ActionId::Area), "the global registration moved to the new key");
    assert_eq!(w.registrar.action_on(default), None, "and let go of the old one");
    assert_eq!(w.text_of("shortcutStatus.area"), "Active");

    w.click("shortcut.area");
    w.key(Key::Text("k".into()), Mods::default());
    assert_eq!(w.settings().custom_shortcuts.get("area"), Some(&custom), "a key without modifiers is refused");
    assert!(w.rt.state.recorder.is_recording(ActionId::Area), "and recording goes on");
    assert_eq!(w.fake.get().refused_keys, 1, "the refused key beeps (Swift `playRefusedSound`)");

    w.key(Key::Escape, Mods::default());
    assert!(
        !w.rt.state.recorder.is_recording(ActionId::Area) && w.settings().custom_shortcuts.get("area") == Some(&custom),
        "Escape cancels"
    );

    w.click("shortcut.area");
    w.key(Key::Backspace, Mods::default());
    assert!(w.settings().disabled_shortcuts.contains("area") && w.settings().hot_key(ActionId::Area).is_none(), "Delete switches it off");
    assert_eq!(w.text_of("shortcutStatus.area"), "Off");
    assert_eq!(w.registrar.action_on(custom), None, "nothing stays registered for it");

    w.click("shortcutReset.area");
    assert_eq!(w.settings().hot_key(ActionId::Area), Some(default), "Reset restores the default");
    assert!(!w.settings().disabled_shortcuts.contains("area"));
    assert_eq!(w.registrar.action_on(default), Some(ActionId::Area), "and re-registers it");
    assert_eq!(w.text_of("shortcutStatus.area"), "Active");
}

#[test]
fn a_shortcut_already_used_by_another_action_shows_the_conflict() {
    let mut w = world();
    w.show(Pane::Shortcuts);
    let area = w.settings().hot_key(ActionId::Area).unwrap();
    w.click("shortcut.ocr");
    // The dev build's Capture Area: ⌃⌥⇧2.
    w.key(Key::Text("2".into()), Mods { ctrl: true, alt: true, shift: true, ..Mods::default() });
    assert_eq!(w.settings().custom_shortcuts.get("ocr"), Some(&area));
    assert_eq!(w.text_of("shortcutStatus.ocr"), "Not working: Same shortcut as Capture Area");
    assert_eq!(w.registrar.action_on(area), Some(ActionId::Area), "the first holder keeps the key");
    w.click("shortcutReset.ocr");
    assert_eq!(w.text_of("shortcutStatus.ocr"), "Active");
}

#[test]
fn a_shortcut_the_system_refused_says_why_in_red_and_permissions_summarises_it() {
    let mut w = world();
    let window = w.settings().hot_key(ActionId::Window).unwrap();
    w.registrar.fail(window, RegisterError::Taken);
    let shortcuts = w.settings().shortcuts();
    hot_keys::lock(&w.rt.state.hot_keys).apply(&shortcuts);
    w.show(Pane::Shortcuts);
    let os = if cfg!(windows) { "Windows" } else { "macOS" };
    assert_eq!(w.text_of("shortcutStatus.window"), format!("Not working: Taken by another app or {os}"));
    assert_eq!(w.text_of("shortcutStatus.area"), "Active");
    w.show(Pane::Permissions);
    assert_eq!(w.text_of("permissions.shortcuts"), "8 active, 1 not working. See the Shortcuts pane.");
    w.registrar.stop_failing();
    hot_keys::lock(&w.rt.state.hot_keys).apply(&shortcuts);
    w.show(Pane::General);
    w.show(Pane::Permissions);
    assert_eq!(w.text_of("permissions.shortcuts"), "9 shortcuts active");
}

#[test]
fn shortcuts_list_the_video_editor_keys() {
    let mut w = world();
    w.show(Pane::Shortcuts);
    for command in ["playPause", "split", "addZoom", "exportFrame"] {
        assert!(w.try_find(&format!("editorShortcut.{command}")).is_some(), "{command} listed");
    }
    assert!(w.texts().iter().any(|t| t == "These keys work while a video editor window is in front."));
}

#[test]
fn quick_access_popups_set_corner_size_and_auto_close() {
    let mut w = world();
    w.show(Pane::QuickAccess);
    w.pick("quick.corner", "Top right");
    assert_eq!(w.settings().overlay_corner, ScreenCorner::TopRight);
    w.pick("quick.size", "Large");
    assert_eq!(w.settings().overlay_size, Size3::Large);
    w.pick("quick.autoClose", "Never");
    assert_eq!(w.settings().overlay_auto_close(), None);
    w.pick("quick.autoClose", "After 8 seconds");
    assert_eq!(w.settings().overlay_auto_close(), Some(8.0));
    assert_eq!(
        cornermark::settings::panes::auto_close_titles(),
        ["Never", "After 3 seconds", "After 5 seconds", "After 8 seconds", "After 15 seconds", "After 30 seconds"]
    );
}

#[test]
fn capture_steppers_and_shadow() {
    let mut w = world_with(SettingsStore::memory());
    w.show(Pane::Capture);
    w.click("capture.timer.up");
    assert_eq!(w.settings().timer_seconds, 6);
    w.click("capture.retention.down");
    assert_eq!(w.settings().retention_days, 29);
    assert_eq!(w.text_of("capture.retention.value"), "29 days");
    if cornermark_platform::SUPPORTS.window_shadow {
        w.click("capture.shadow");
        assert!(!w.settings().window_shadow);
    } else {
        assert!(w.try_find("capture.shadow").is_none(), "hidden where windows have no shadow choice");
    }
}

#[test]
fn recording_input_monitoring_is_read_only_and_blocking_only_when_clicks_or_keys_show() {
    let mut w = world();
    w.fake.with(|s| s.input = false);
    w.show(Pane::Recording);
    assert_eq!(w.text_of("recording.inputPermission"), "Not allowed");
    assert!(w.texts().iter().any(|t| t == "Clicks and keystrokes need it. Recording works without it."));
    w.click("recording.clicks");
    assert!(w.settings().recording.clicks.is_visible);
    assert!(w.texts().iter().any(|t| t.starts_with("Clicks and keystrokes are not recorded.")));
    w.click("recording.inputPermission.open");
    assert_eq!(w.fake.get().opened, [PrivacyPane::InputMonitoring]);
    assert!(w.fake.get().requested.is_empty(), "nothing asks for Input Monitoring");
    w.fake.with(|s| s.input = true);
    w.show(Pane::General);
    w.show(Pane::Recording);
    assert_eq!(w.text_of("recording.inputPermission"), "Allowed");
    assert!(w.try_find("recording.inputPermission.open").is_none());
}

#[test]
fn recording_popups_and_dependent_controls() {
    let mut w = world();
    w.show(Pane::Recording);
    assert!(w.find("recording.clickColor").disabled, "ring controls wait for Highlight clicks");
    w.pick("recording.fps", "30 fps");
    assert_eq!(w.settings().recording.fps, 30);
    w.pick("recording.countdown", "3 seconds");
    assert_eq!(w.settings().recording.countdown, 3);
    w.click("recording.clicks");
    assert!(!w.find("recording.clickColor").disabled);
    w.pick("recording.clickColor", "Red");
    assert_eq!(w.settings().recording.clicks.color, cornermark::settings::ClickColor::Red);
}

#[test]
fn audio_access_reads_status_and_never_asks_unless_a_button_or_the_microphone_box_does() {
    let mut w = world();
    w.fake.with(|s| s.microphone = Access::NotAsked);
    w.show(Pane::Audio);
    assert_eq!(w.text_of("audio.access"), "Not asked yet");
    assert!(w.fake.get().requested.is_empty(), "showing the pane asks nothing");
    assert!(w.find("audio.mono").disabled, "mono waits for the microphone");
    w.click("audio.microphone");
    assert!(w.settings().recording.audio.microphone);
    assert_eq!(w.fake.get().requested, [Request::Microphone], "turning the microphone on hands the request to the system boundary");
    assert!(!w.find("audio.mono").disabled);
    w.fake.with(|s| s.microphone = Access::Denied);
    w.show(Pane::General);
    w.show(Pane::Audio);
    w.click("audio.access.open");
    assert_eq!(w.fake.get().opened, [PrivacyPane::Microphone]);
}

#[test]
fn camera_bubble_controls_follow_show_camera() {
    let mut w = world();
    w.show(Pane::Camera);
    assert!(w.find("camera.size").disabled);
    w.click("camera.show");
    assert!(w.settings().recording.camera.is_visible);
    w.pick("camera.corner", "Top right");
    assert_eq!(w.settings().recording.camera.position, cornermark_core::grid_position::GridPosition::TopRight);
    w.click("camera.mirror");
    assert!(!w.settings().recording.camera.is_mirrored);
}

#[test]
fn permissions_reads_screen_recording_and_opens_system_settings() {
    let mut w = world();
    w.fake.with(|s| s.screen = false);
    w.show(Pane::Permissions);
    assert_eq!(w.text_of("permissions.status"), "Not allowed yet");
    w.click("permissions.open");
    assert_eq!(w.fake.get().opened, [PrivacyPane::ScreenRecording]);
    w.fake.with(|s| s.screen = true);
    w.show(Pane::General);
    w.show(Pane::Permissions);
    assert_eq!(w.text_of("permissions.status"), "Allowed");
    assert_eq!(w.text_of("permissions.shortcuts"), "9 shortcuts active", "the nine defaults registered at launch");
}

#[test]
fn every_change_made_in_the_window_is_saved() {
    let path = std::env::temp_dir().join(format!("cornermark-settings-window-{}", std::process::id())).join("settings.json");
    let _ = std::fs::remove_file(&path);
    let mut w = world_with(SettingsStore::open(&path));
    w.click("general.after.save");
    w.show(Pane::QuickAccess);
    w.pick("quick.corner", "Top left");
    let saved = SettingsStore::open(&path);
    assert_eq!(saved.value(), &w.settings());
    assert_eq!(saved.value().overlay_corner, ScreenCorner::TopLeft);
}

#[test]
fn switching_panes_starts_the_page_at_its_top() {
    let mut w = world();
    w.show(Pane::Shortcuts);
    let page = w.find(SCROLL_KEY);
    assert_eq!(page.rect[0], 200.0, "the page starts beside the sidebar");
}
