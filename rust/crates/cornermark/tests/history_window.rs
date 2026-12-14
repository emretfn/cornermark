//! The History window drawn headless over a history folder of its own (the scenarios of Swift
//! `HarnessShell` `checkHistory*`): day groups, filters, selection, the action bar and the keys.
//! Nothing is shown on screen and nothing reaches the system clipboard.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::dispatch::{Feature, Outcome};
use cornermark::history::window::{self, Action, HistoryWindow, metrics};
use cornermark::history::{History, HistoryActions, Services, Thumbnails};
use cornermark::settings::{self, SettingsStore};
use cornermark_capture::Bitmap;
use cornermark_core::capture_store::{CaptureFilter, CaptureStore, REFERENCE_DATE, RecordedVideo, VideoFormat};
use cornermark_core::document::{CaptureKind, Uuid};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

/// 2026-12-12 14:30:15 UTC.
const NOW: f64 = 818_778_615.0 + REFERENCE_DATE;
const DAY: f64 = 86_400.0;

struct World {
    rt: Runtime<HistoryWindow>,
    history: History,
    root: PathBuf,
    copied: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn utc_fields(unix: i64) -> [i32; 6] {
    let (days, rem) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    [year as i32, month as i32, day as i32, (rem / 3600) as i32, (rem % 3600 / 60) as i32, (rem % 60) as i32]
}

fn history_at(name: &str, clock: Arc<Mutex<f64>>, copied: Arc<Mutex<Vec<Vec<u8>>>>) -> (History, PathBuf) {
    let root = std::env::temp_dir().join(format!("cornermark-history-window-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = CaptureStore::open(&root).unwrap();
    let sink = copied.clone();
    let services = Services {
        clock: Arc::new(move || *clock.lock().unwrap()),
        local: Arc::new(utc_fields),
        copy_png: Arc::new(move |png| {
            sink.lock().unwrap().push(png.to_vec());
            true
        }),
        copy_file: Arc::new(|_| true),
        actions: HistoryActions::unconnected(),
    };
    (History::new(store, settings::shared(SettingsStore::memory()), services, None, None), root)
}

/// Adds a capture `age` seconds old, `w`×`h` of one colour.
fn add(history: &History, clock: &Arc<Mutex<f64>>, age: f64, kind: CaptureKind, w: u32, h: u32) -> Uuid {
    let keep = *clock.lock().unwrap();
    *clock.lock().unwrap() = NOW - age;
    let record = history.add(&Bitmap::filled(w, h, [200, 40, 40, 255]), kind, 2.0, None).unwrap();
    *clock.lock().unwrap() = keep;
    record.id
}

fn world(name: &str, fill: impl FnOnce(&History, &Arc<Mutex<f64>>)) -> World {
    cornermark_l10n::set_language_in(cornermark_l10n::Language::En, "en_US");
    let clock = Arc::new(Mutex::new(NOW));
    let copied = Arc::new(Mutex::new(Vec::new()));
    let (history, root) = history_at(name, clock.clone(), copied.clone());
    fill(&history, &clock);
    let app = window::app(history.clone());
    let mut rt = app.headless_runtime(metrics::WINDOW, Env::new(false, 1.0));
    rt.state.utc = true;
    rt.state.reload();
    rt.frame(0.0);
    World { rt, history, root, copied }
}

impl World {
    /// Draws again; the tests change the state directly, so the view is rebuilt every time.
    fn frame(&mut self) {
        self.rt.invalidate();
        self.rt.frame(1.0 / 60.0);
    }

    fn find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn texts(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.find(key).unwrap_or_else(|| panic!("no {key}")).rect;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn click_item(&mut self, id: Uuid) {
        self.click(&format!("history.item.{id}"));
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }

    fn enabled(&self, action: Action) -> bool {
        let info = self.find(&format!("history.{}", action.id())).unwrap();
        !info.disabled
    }
}

fn three(h: &History, c: &Arc<Mutex<f64>>) {
    add(h, c, 60.0, CaptureKind::Area, 300, 200);
    add(h, c, DAY + 3600.0, CaptureKind::Window, 120, 80);
    add(h, c, 10.0 * DAY, CaptureKind::Fullscreen, 64, 48);
}

#[test]
fn captures_show_by_day_with_their_titles_and_the_count() {
    let w = world("days", three);
    let texts = w.texts();
    for t in ["Today", "Yesterday", "Earlier", "3 captures", "Area  \u{00B7}  300 \u{00D7} 200", "Window  \u{00B7}  120 \u{00D7} 80"] {
        assert!(texts.iter().any(|x| x == t), "{t:?} missing from {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Previous 7 Days"), "an empty group is left out");
    // Today's tile shows the time with seconds; older ones the day too. Windows writes the time
    // in the user's own time format, 24 or 12 hours (docs/windows-deviations.md).
    let times: &[&str] = if cfg!(windows) { &["14:29:15", "2:29:15 PM"] } else { &["14:29:15"] };
    let plain = |t: &str| t.replace(['\u{202F}', '\u{00A0}'], " ");
    let time = texts.iter().find(|t| times.contains(&plain(t).as_str())).unwrap_or_else(|| panic!("one of {times:?} in {texts:?}"));
    let first = w.rt.state.records()[0].clone();
    let tile = w.find(&format!("history.item.{}", first.id)).unwrap();
    assert_eq!((tile.rect[2], tile.rect[3]), metrics::ITEM);
    assert_eq!(tile.label.as_deref(), Some(format!("Area capture, {time}").as_str()));
    // Nothing selected: every action is off.
    for action in Action::BAR {
        assert!(!w.enabled(action), "{action:?} is on with nothing selected");
    }
}

#[test]
fn an_empty_history_says_so() {
    let w = world("empty", |_, _| {});
    let texts = w.texts();
    assert!(texts.iter().any(|t| t == "No captures yet"));
    assert!(texts.iter().any(|t| t == "0 captures"));
}

#[test]
fn filters_list_only_their_kind_and_recordings_count_as_recordings() {
    let mut w = world("filters", |h, c| {
        three(h, c);
        let store = h.store();
        let at = cornermark_core::capture_store::Moment { since_reference: NOW - REFERENCE_DATE - 5.0, local: [2026, 12, 12, 14, 30, 10] };
        let poster = cornermark::capture::output::png(&Bitmap::filled(8, 8, [0, 0, 0, 255]));
        let video = RecordedVideo::at(std::path::Path::new("/nowhere/clip.mp4"), VideoFormat::Video, 75.5);
        store.add_recording(video, &poster, CaptureKind::Area, (8, 8), at).unwrap();
    });
    w.rt.state.set_filter(cornermark::history::model::HistoryFilter::Window);
    w.frame();
    assert_eq!(w.rt.state.records().len(), 1);
    assert!(w.texts().iter().any(|t| t == "1 capture"));
    w.rt.state.set_filter(cornermark::history::model::HistoryFilter::Area);
    w.frame();
    assert_eq!(w.rt.state.records().len(), 1, "an area recording is not an area picture");
    w.rt.state.set_filter(cornermark::history::model::HistoryFilter::Recordings);
    w.frame();
    let texts = w.texts();
    assert!(texts.iter().any(|t| t == "1 recording"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Recording  \u{00B7}  8 \u{00D7} 8"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "1:15"), "the length shows on the picture: {texts:?}");
}

#[test]
fn clicks_select_and_the_bar_follows_the_selection() {
    let mut w = world("select", three);
    let ids: Vec<Uuid> = w.rt.state.records().iter().map(|r| r.id).collect();
    w.click_item(ids[1]);
    assert_eq!(w.rt.state.selected_records().iter().map(|r| r.id).collect::<Vec<_>>(), [ids[1]]);
    assert!(w.find(&format!("history.selected.{}", ids[1])).is_some(), "the ring shows");
    for action in [Action::Copy, Action::Edit, Action::Restore, Action::Reveal, Action::Delete] {
        assert!(w.enabled(action), "{action:?}");
    }
    assert!(!w.enabled(Action::MakeGif), "a picture makes no GIF");
    // ⌘ adds, ⇧ extends from the anchor.
    let cmd = if cfg!(target_os = "macos") { Mods { cmd: true, ..Mods::default() } } else { Mods { ctrl: true, ..Mods::default() } };
    w.rt.state.click(ids[0], cmd);
    assert_eq!(w.rt.state.selected.len(), 2);
    w.rt.state.click(ids[0], cmd);
    assert_eq!(w.rt.state.selected.len(), 1);
    w.rt.state.click(ids[0], Mods::default());
    w.rt.state.click(ids[2], Mods { shift: true, ..Mods::default() });
    assert_eq!(w.rt.state.selected.len(), 3);
    // ⌘A selects all, arrows move one.
    w.rt.state.select(&[ids[0]]);
    w.key(Key::Right, Mods::default());
    assert_eq!(w.rt.state.selected_records()[0].id, ids[1]);
    w.key(Key::Command('a'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(w.rt.state.selected.len(), 3);
}

#[test]
fn edit_copy_reveal_and_show_overlay_reach_their_places() {
    let mut w = world("actions", three);
    let first = w.rt.state.records()[0].clone();
    w.click_item(first.id);
    w.click("history.edit");
    assert_eq!(w.rt.state.performed.last(), Some(&(Action::Edit, first.id, Outcome::Unavailable(Feature::ImageEditor))));
    w.click("history.copy");
    let copied = w.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0], std::fs::read(w.history.store().paths(&first).image).unwrap(), "the stored PNG is copied");
    assert_eq!(w.history.last_hud().map(|h| h.message), Some("Copied".into()));
    w.click("history.reveal");
    let requests = w.rt.take_path_requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0].path, w.history.store().paths(&first).image);
    w.click("history.restore");
    assert_eq!(w.rt.state.performed.last(), Some(&(Action::Restore, first.id, Outcome::Unavailable(Feature::QuickAccess))));
    // A double click opens it as Edit does.
    w.rt.state.performed.clear();
    w.rt.state.open(first.id, &mut rune::Tx::default());
    assert_eq!(w.rt.state.performed, [(Action::Edit, first.id, Outcome::Unavailable(Feature::ImageEditor))]);
}

#[test]
fn delete_removes_the_entry_and_its_folder_from_the_bar_and_the_keyboard() {
    let mut w = world("delete", three);
    let records = w.rt.state.records();
    let folder = w.history.store().paths(&records[0]).directory;
    assert!(folder.exists());
    w.click_item(records[0].id);
    w.click("history.delete");
    assert!(!folder.exists());
    assert!(w.history.record(records[0].id).is_none());
    assert_eq!(w.rt.state.records().len(), 2);
    assert!(w.texts().iter().any(|t| t == "2 captures"));
    w.click_item(records[1].id);
    w.key(Key::Backspace, Mods::default());
    assert_eq!(w.rt.state.records().len(), 1);
    assert!(w.rt.state.selected.is_empty());
}

#[test]
fn thumbnails_decode_off_the_ui_thread_and_appear() {
    let w0 = world("thumbs", three);
    // Forget the thumbnails made at capture time, so the window has to decode them from disk.
    for r in w0.rt.state.records() {
        w0.history.thumbnails().invalidate(r.id);
    }
    let mut w = w0;
    w.frame();
    let start = Instant::now();
    while w.history.thumbnails().decoded() < 3 && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(w.history.thumbnails().decoded(), 3);
    w.frame();
    assert!(w.rt.state.thumbnails_revision >= 1, "the window heard the thumbnails arrive");
    let first = w.rt.state.records()[0].id;
    let thumb = w.history.thumbnails().get(first).unwrap();
    assert_eq!(thumb.size, (300, 200), "smaller than 360 pixels: kept as it is");
    let _: &Thumbnails = w.history.thumbnails();
}

#[test]
fn new_captures_and_pruning_reach_an_open_window() {
    let mut w = world("prune", three);
    let heard = Arc::new(Mutex::new(0));
    let count = heard.clone();
    w.history.on_change(move || *count.lock().unwrap() += 1);
    // Retention 7 days: the 10-day-old capture goes, the others stay.
    let removed = w.history.store().prune(7.0 * DAY, NOW - REFERENCE_DATE).unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].kind, CaptureKind::Fullscreen);
    w.rt.state.reload();
    w.frame();
    assert!(w.texts().iter().any(|t| t == "2 captures"));
    // The app's retention (30 days by default) keeps them.
    assert_eq!(w.history.prune(), 0);
    assert_eq!(*heard.lock().unwrap(), 0);
    // A new capture is listed.
    w.history.add(&Bitmap::filled(4, 4, [0, 0, 0, 255]), CaptureKind::Timed, 1.0, None).unwrap();
    assert_eq!(*heard.lock().unwrap(), 1);
    w.rt.state.reload();
    w.frame();
    assert!(w.texts().iter().any(|t| t == "3 captures"));
    let recent = w.history.recent();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].kind_title, "Timer");
    assert_eq!(w.history.list(&CaptureFilter::default()).len(), 3);
}
