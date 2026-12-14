//! The Quick Access controller over fakes (Swift `checkCardActions` and the window half of
//! `checkOverlayLifecycle`): where cards are placed, Copy and Save, the actions later tickets
//! bring, the dragged file, swipes, the countdown on an injected clock, Restore Last Overlay and
//! Hide Overlays. The app is built but not run, so overlays are only requested, never shown.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark::capture::output::Outputs;
use cornermark::dispatch::{self, Feature, Outcome};
use cornermark::quick_access::card::{CardEvent, SHADOW_MARGIN};
use cornermark::quick_access::model::{CardAction, CardState};
use cornermark::quick_access::{CardActions, QuickAccess, Screen, Services};
use cornermark::settings::{SaveFormat, ScreenCorner, SettingsStore, SharedStore, Size3, lock, shared};
use cornermark::url_action::AppAction;
use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;

#[derive(Default)]
struct Recorded {
    copied: Mutex<Vec<Vec<u8>>>,
    folder: PathBuf,
}

impl Outputs for Recorded {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.copied.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 11, 3, 14, 5, 9]
    }
    fn default_save_folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

struct World {
    dir: PathBuf,
    outputs: Arc<Recorded>,
    store: SharedStore,
    clock: Arc<Mutex<f64>>,
    screen: Arc<Mutex<Option<Screen>>>,
    cards: QuickAccess,
}

impl World {
    fn new(name: &str) -> World {
        let dir = std::env::temp_dir().join(format!("cornermark-quick-access-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = shared(SettingsStore::memory());
        let outputs = Arc::new(Recorded { folder: dir.join("Desktop"), ..Recorded::default() });
        let clock = Arc::new(Mutex::new(100.0));
        let screen = Arc::new(Mutex::new(Some(laptop())));
        let (c, s) = (clock.clone(), screen.clone());
        let services = Services {
            outputs: outputs.clone(),
            clock: Arc::new(move || *c.lock().unwrap()),
            screen: Arc::new(move || s.lock().unwrap().clone()),
            drag_folder: dir.join("drag"),
            actions: CardActions::unconnected(),
            timer: false,
        };
        let app = cornermark::app();
        let huds = cornermark::hud::Huds::new(app.handle());
        let cards = QuickAccess::new(app.handle(), store.clone(), huds, services);
        World { dir, outputs, store, clock, screen, cards }
    }

    fn add(&self) -> u64 {
        self.cards.add(Bitmap::filled(640, 400, [40, 120, 200, 255]), 2.0)
    }

    fn at(&self, seconds: f64) {
        *self.clock.lock().unwrap() = seconds;
        self.cards.tick();
    }

    fn rect(&self, id: u64) -> [f64; 4] {
        self.cards.placement(id).expect("placed").1
    }

    fn state(&self, id: u64) -> Option<CardState> {
        self.cards.cards().iter().find(|c| c.id == id).map(|c| c.state)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A 1440 × 900 display below a 25pt menu bar and above a 70pt Dock.
fn laptop() -> Screen {
    Screen { target: rune::DisplayTarget::Primary, size: (1440.0, 900.0), visible: Rect::new(0.0, 70.0, 1440.0, 805.0) }
}

#[test]
fn cards_sit_in_the_corner_newest_first_and_follow_the_settings() {
    let w = World::new("layout");
    let a = w.add();
    // Medium: 220 × 150, 16pt from the visible frame's bottom-right. In the display's points
    // from its top-left: x 1440 - 16 - 220, y 900 - (70 + 16 + 150).
    assert_eq!(w.rect(a), [1204.0, 664.0, 220.0, 150.0]);
    let (name, _, shown) = w.cards.placement(a).unwrap();
    assert_eq!((name, shown), ("quick-access-0", true));
    let b = w.add();
    assert_eq!(w.rect(b), [1204.0, 664.0, 220.0, 150.0], "the new card takes the corner");
    assert_eq!(w.rect(a), [1204.0, 504.0, 220.0, 150.0], "the older one moves up by its height and 10pt");
    assert_eq!(w.cards.cards().iter().map(|c| c.id).collect::<Vec<_>>(), vec![b, a]);

    lock(&w.store).update(|v| {
        v.overlay_corner = ScreenCorner::TopLeft;
        v.overlay_size = Size3::Small;
    });
    w.at(100.1);
    assert_eq!(w.rect(b), [16.0, 25.0 + 16.0, 160.0, 109.0], "top left, small: 16pt under the menu bar");
    assert_eq!(w.rect(a), [16.0, 41.0 + 109.0 + 10.0, 160.0, 109.0], "stacks downward");

    w.cards.close(b);
    assert_eq!(w.rect(a), [16.0, 41.0, 160.0, 109.0], "closing a card closes the gap");

    *w.screen.lock().unwrap() = Some(Screen { size: (600.0, 300.0), visible: Rect::new(0.0, 0.0, 600.0, 300.0), ..laptop() });
    lock(&w.store).update(|v| v.overlay_size = Size3::Large);
    w.at(100.2);
    let (_, rect, shown) = w.cards.placement(a).unwrap();
    assert_eq!(rect[2..], [300.0, 204.0]);
    assert!(shown, "one large card fits a 300pt display");
    let c = w.add();
    assert!(w.cards.placement(c).unwrap().2);
    assert!(!w.cards.placement(a).unwrap().2, "a card that no longer fits is hidden, not squeezed");
}

#[test]
fn copy_and_save_work_and_the_other_tickets_actions_report_not_available() {
    let w = World::new("actions");
    let id = w.add();
    assert_eq!(w.cards.perform(id, CardAction::Copy), Outcome::Done);
    let copied = w.outputs.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 1);
    let pasted = Bitmap::decode_png(&copied[0]).unwrap();
    assert_eq!(
        (pasted.width(), pasted.height(), pasted.pixel(3, 3)),
        (640, 400, [40, 120, 200, 255]),
        "the card's picture is on the clipboard"
    );
    assert_eq!(w.cards.last_hud().map(|h| h.message), Some("Copied".into()));

    assert_eq!(w.cards.perform(id, CardAction::Save), Outcome::Done);
    let saved = w.dir.join("Desktop/Cornermark 2026-11-03 at 14.05.09.png");
    assert_eq!(Bitmap::decode_png(&std::fs::read(&saved).unwrap()).unwrap(), Bitmap::filled(640, 400, [40, 120, 200, 255]));
    assert_eq!(w.cards.last_hud().map(|h| h.message), Some("Saved Cornermark 2026-11-03 at 14.05.09.png".into()));
    lock(&w.store).update(|v| v.image_format = SaveFormat::Jpeg);
    w.cards.perform(id, CardAction::Save);
    assert!(w.dir.join("Desktop/Cornermark 2026-11-03 at 14.05.09.jpg").exists(), "Save follows the image format");

    for (action, feature) in
        [(CardAction::Annotate, Feature::ImageEditor), (CardAction::Pin, Feature::Pins), (CardAction::Ocr, Feature::TextRecognition)]
    {
        assert_eq!(w.cards.perform(id, action), Outcome::Unavailable(feature), "{}", action.name());
        assert_eq!(w.state(id), Some(CardState::Visible), "the card stays open after {}", action.name());
    }
    assert_eq!(w.cards.perform(id, CardAction::Close), Outcome::Done);
    assert!(w.cards.cards().is_empty());
    assert_eq!(w.cards.placement(id), None, "its overlay is free again");
}

#[test]
fn the_card_actions_reach_the_editor_pins_and_text_recognition() {
    let taken: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let took = |name: &'static str| {
        let taken = taken.clone();
        Arc::new(move |card: &cornermark::quick_access::model::Card| {
            assert_eq!(card.point_scale, 2.0);
            taken.lock().unwrap().push(name);
            Outcome::Done
        })
    };
    let actions = CardActions { annotate: took("annotate"), pin: took("pin"), recognize_text: took("ocr"), ..CardActions::unconnected() };
    let store = shared(SettingsStore::memory());
    let services = Services {
        outputs: Arc::new(Recorded::default()),
        clock: Arc::new(|| 0.0),
        screen: Arc::new(|| Some(laptop())),
        drag_folder: std::env::temp_dir(),
        actions,
        timer: false,
    };
    let app = cornermark::app();
    let cards = QuickAccess::new(app.handle(), store, cornermark::hud::Huds::new(app.handle()), services);
    let a = cards.add(Bitmap::filled(4, 4, [0, 0, 0, 255]), 2.0);
    assert_eq!(cards.perform(a, CardAction::Ocr), Outcome::Done);
    assert_eq!(cards.cards().len(), 1, "OCR keeps the card");
    assert_eq!(cards.perform(a, CardAction::Pin), Outcome::Done);
    assert!(cards.cards().is_empty(), "a pinned card closes");
    let b = cards.restore_last().unwrap();
    assert_eq!(cards.perform(b, CardAction::Annotate), Outcome::Done);
    assert!(cards.cards().is_empty(), "a card opened in the editor closes");
    assert_eq!(*taken.lock().unwrap(), vec!["ocr", "pin", "annotate"]);
}

#[test]
fn a_card_drags_out_as_a_png_named_like_a_screenshot() {
    let w = World::new("drag");
    let id = w.add();
    let file = w.cards.drag_file(id).expect("a file to drag");
    assert_eq!(file.parent(), Some(w.dir.join("drag").as_path()), "in the drag folder");
    assert_eq!(file.file_name().unwrap(), "Cornermark 2026-11-03 at 14.05.09.png");
    assert_eq!(Bitmap::decode_png(&std::fs::read(&file).unwrap()).unwrap(), Bitmap::filled(640, 400, [40, 120, 200, 255]));
    assert_eq!(w.cards.drag_file(id).unwrap().file_name().unwrap(), "Cornermark 2026-11-03 at 14.05.09 2.png", "never over an earlier one");

    w.cards.heard(id, CardEvent::DragBegan);
    assert_eq!(w.state(id), Some(CardState::Dragging));
    w.cards.heard(id, CardEvent::DragEnded(false));
    assert_eq!(w.state(id), Some(CardState::Visible), "dropped on nothing: the card stays");
    w.cards.heard(id, CardEvent::DragBegan);
    w.cards.heard(id, CardEvent::DragEnded(true));
    assert_eq!(w.state(id), None, "dropped into an app: the card closes");
}

#[test]
fn a_two_finger_swipe_toward_the_edge_dismisses_the_card() {
    let w = World::new("swipe");
    let id = w.add();
    w.cards.heard(id, CardEvent::Swipe { dx: 30.0, dy: 2.0, ended: false });
    w.cards.heard(id, CardEvent::Swipe { dx: 0.0, dy: 0.0, ended: true });
    assert_eq!(w.state(id), Some(CardState::Visible), "a short swipe springs back");
    w.cards.heard(id, CardEvent::Swipe { dx: 4.0, dy: 60.0, ended: false });
    w.cards.heard(id, CardEvent::Swipe { dx: -200.0, dy: 0.0, ended: true });
    assert_eq!(w.state(id), Some(CardState::Visible), "vertical scrolling and a swipe away from the edge keep it");
    w.cards.heard(id, CardEvent::Swipe { dx: 40.0, dy: 1.0, ended: false });
    w.cards.heard(id, CardEvent::Swipe { dx: 120.0, dy: 0.0, ended: true });
    assert_eq!(w.state(id), None, "a long swipe toward the right-hand edge dismisses it");
    assert_eq!(w.cards.recently_closed().last().map(|c| c.id), Some(id), "and it can be restored");
}

/// With natural scrolling off the content travels against the fingers: a swipe toward the edge
/// arrives as negative content travel and still dismisses the card.
#[test]
fn with_natural_scrolling_off_a_swipe_toward_the_edge_still_dismisses() {
    let w = World::new("swipe-unnatural");
    w.cards.read_natural_scrolling(|| false);
    let id = w.add();
    w.cards.heard(id, CardEvent::Swipe { dx: 40.0, dy: 1.0, ended: false });
    w.cards.heard(id, CardEvent::Swipe { dx: 120.0, dy: 0.0, ended: true });
    assert_eq!(w.state(id), Some(CardState::Visible), "content travel toward the edge is the fingers moving away");
    w.cards.heard(id, CardEvent::Swipe { dx: -40.0, dy: 1.0, ended: false });
    w.cards.heard(id, CardEvent::Swipe { dx: -120.0, dy: 0.0, ended: true });
    assert_eq!(w.state(id), None);
}

#[test]
fn the_countdown_pauses_on_hover_and_restore_and_hide_run_from_their_actions() {
    let w = World::new("timer");
    let id = w.add();
    w.at(105.0);
    assert_eq!(w.cards.cards()[0].remaining, Some(3.0));
    w.cards.heard(id, CardEvent::Hover(true));
    w.at(205.0);
    assert_eq!((w.state(id), w.cards.cards()[0].remaining), (Some(CardState::Hovering), Some(3.0)), "hovering pauses it");
    w.cards.heard(id, CardEvent::Hover(false));
    w.at(208.0);
    assert_eq!(w.state(id), None, "and it closes once its time is up");

    let mut features = dispatch::ShellFeatures { quick_access: Some(w.cards.clone()), ..dispatch::ShellFeatures::default() };
    assert_eq!(dispatch::perform(&AppAction::RestoreLastOverlay, &mut features), Outcome::Done);
    assert_eq!(w.cards.cards().iter().map(|c| (c.id, c.remaining)).collect::<Vec<_>>(), vec![(id, Some(8.0))], "back with a fresh delay");
    assert!(w.cards.placement(id).unwrap().2, "and shown");
    dispatch::perform(&AppAction::RestoreLastOverlay, &mut features);
    assert_eq!(w.cards.last_hud().map(|h| h.message), Some("No closed overlay to restore".into()));

    dispatch::perform(&AppAction::HideOverlays, &mut features);
    assert!(w.cards.is_hidden() && !w.cards.placement(id).unwrap().2, "Hide Overlays hides every card");
    w.at(1000.0);
    assert_eq!(w.state(id), Some(CardState::Visible), "hidden cards do not count down");
    dispatch::perform(&AppAction::HideOverlays, &mut features);
    assert!(!w.cards.is_hidden() && w.cards.placement(id).unwrap().2, "and shows them again");
    dispatch::perform(&AppAction::HideOverlays, &mut features);
    w.add();
    assert!(!w.cards.is_hidden(), "a new capture shows hidden cards");

    lock(&w.store).update(|v| v.set_overlay_auto_close(None));
    w.at(1001.0);
    w.at(100_000.0);
    assert_eq!(w.cards.cards().len(), 2, "auto-close Never keeps cards");

    let mut bare = dispatch::ShellFeatures::default();
    assert_eq!(dispatch::perform(&AppAction::HideOverlays, &mut bare), Outcome::Unavailable(Feature::QuickAccess));
}

#[test]
fn the_overlay_keeps_a_shadow_margin_around_the_card() {
    assert_eq!(SHADOW_MARGIN, 40.0);
}

/// History's Show Overlay on a recording brings back the recording's card, with its own buttons
/// (Swift `HistoryActions.restore`: `overlay.add(record:image:)` with a recording's record).
#[test]
fn show_overlay_on_a_listed_recording_shows_a_recording_card() {
    use cornermark::capture::output::DeliveredRecording;
    use cornermark::quick_access::model::RecordingFormat;
    let w = World::new("restore-recording");
    let history_services = cornermark::history::Services {
        clock: Arc::new(|| 1_797_000_000.0),
        local: Arc::new(|_| [2026, 12, 12, 10, 0, 0]),
        copy_png: Arc::new(|_| true),
        copy_file: Arc::new(|_| true),
        actions: cornermark::history::HistoryActions::unconnected(),
    };
    let store = cornermark_core::capture_store::CaptureStore::open(w.dir.join("History")).unwrap();
    let history = cornermark::history::History::new(store, w.store.clone(), history_services, None, Some(w.cards.clone()));
    let video = w.dir.join("Clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    let delivered = DeliveredRecording {
        path: video.clone(),
        format: RecordingFormat::Video,
        duration: std::time::Duration::from_secs(3),
        kind: cornermark_core::document::CaptureKind::Window,
    };
    let record = history.add_recording(&Bitmap::filled(64, 40, [9, 9, 9, 255]), &delivered, delivered.kind, None).unwrap();
    assert_eq!(history.restore(&record), Outcome::Done);
    let cards = w.cards.cards();
    assert_eq!(cards.len(), 1);
    let shown = cards[0].recording.as_ref().expect("a recording's card");
    assert_eq!((shown.path.clone(), shown.format, shown.kind), (video, RecordingFormat::Video, delivered.kind));
}
