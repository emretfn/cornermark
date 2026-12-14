//! The pins controller over fakes, ported from Swift's `checkPins` (HarnessShell
//! `ChecksOverlay.swift`) and the menu panel's pin rows (`ChecksMenuPanel.swift`): where a pin
//! opens, its overlay, nudging, zoom, opacity, its menu, Lock Mode, Copy, close, and the panel
//! listing and running pins. The app is built but not run, so overlays are only requested.

use std::sync::{Arc, Mutex};

use cornermark::capture::output::Outputs;
use cornermark::menu::model::{MenuPanelModel, PanelItem, Section};
use cornermark::pins::model::{Arrow, MenuChoice};
use cornermark::pins::view::{PinEvent, SHADOW_MARGIN};
use cornermark::pins::{Pins, Services};
use cornermark::quick_access::model::CardAction;
use cornermark::quick_access::{Desk, QuickAccess, Screen};
use cornermark::settings::{SettingsStore, shared};
use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;

#[derive(Default)]
struct Clipboard(Mutex<Vec<Vec<u8>>>);

impl Outputs for Clipboard {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.0.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 9, 30, 0]
    }
    fn default_save_folder(&self) -> std::path::PathBuf {
        std::env::temp_dir()
    }
}

/// A 1440 × 900 display below a 25pt menu bar and above a 70pt Dock.
fn laptop() -> Screen {
    Screen { target: rune::DisplayTarget::Primary, size: (1440.0, 900.0), visible: Rect::new(0.0, 70.0, 1440.0, 805.0) }
}

struct World {
    app: rune::App<cornermark::Shell>,
    clipboard: Arc<Clipboard>,
    pins: Pins,
}

fn world() -> World {
    let mut app = cornermark::app();
    let clipboard = Arc::new(Clipboard::default());
    let huds = cornermark::hud::Huds::new(app.handle());
    let services = Services { outputs: clipboard.clone(), screen: Arc::new(|| Some(laptop())), displays: Arc::new(desktop) };
    let pins = cornermark::pins::install(&mut app, huds, services);
    World { app, clipboard, pins }
}

/// The laptop, and a 1920 × 1080 point display at twice the scale to its right, its top level
/// with the laptop's, as Windows counts the desktop (pixels).
fn desktop() -> Vec<(Screen, Desk)> {
    let external = Screen {
        target: rune::DisplayTarget::Native(rune::NativeDisplayId::Windows(2)),
        size: (1920.0, 1080.0),
        visible: Rect::new(0.0, 48.0, 1920.0, 1032.0),
    };
    vec![
        (laptop(), Desk { bounds: [0.0, 0.0, 1440.0, 900.0], per_point: 1.0 }),
        (external, Desk { bounds: [1440.0, 0.0, 3840.0, 2160.0], per_point: 2.0 }),
    ]
}

fn picture(w: u32, h: u32) -> Bitmap {
    Bitmap::filled(w, h, [77, 153, 230, 255])
}

#[test]
fn a_pin_opens_centered_at_its_point_size_and_its_overlay_adds_the_shadow_margin() {
    let w = world();
    let pin = w.pins.pin(picture(400, 300), 1.0).unwrap();
    let frame = w.pins.frame(pin).unwrap();
    assert_eq!(frame.size, cornermark_core::geometry::Size::new(400.0, 300.0), "the image's point size");
    assert_eq!((frame.mid_x(), frame.mid_y()), (720.0, 473.0), "centered on the visible frame (the origin 322.5 rounds up)");
    let (name, rect) = w.pins.placement(pin).unwrap();
    let m = SHADOW_MARGIN as f32;
    assert_eq!(name, "pin-0");
    // y down from the display's top: 900 - (323 + 300) = 277.
    assert_eq!(rect, [520.0 - m, 277.0 - m, 400.0 + 2.0 * m, 300.0 + 2.0 * m]);

    let retina = w.pins.pin(picture(800, 600), 2.0).unwrap();
    assert_eq!(w.pins.frame(retina).unwrap().size.width, 400.0, "a 2x capture opens at half its pixel size");
    let big = w.pins.pin(picture(4000, 3000), 1.0).unwrap();
    let f = w.pins.frame(big).unwrap();
    assert!(f.width() <= 1440.0 * 0.8 + 1.0 && f.height() <= 805.0 * 0.8 + 1.0, "a huge image fits the display");
    assert_eq!(w.pins.placement(big).unwrap().0, "pin-2");
    w.pins.close(big);
    w.pins.close(retina);
    assert_eq!(w.pins.ids(), vec![pin], "close removes the pin");
    let again = w.pins.pin(picture(40, 30), 1.0).unwrap();
    assert_eq!(w.pins.placement(again).unwrap().0, "pin-1", "a closed pin's overlay is reused");
    drop(w.app);
}

#[test]
fn keys_nudge_and_close_and_the_pointer_zooms_fades_and_moves() {
    let w = world();
    let pin = w.pins.pin(picture(400, 300), 1.0).unwrap();
    let origin = |w: &World| {
        let f = w.pins.frame(pin).unwrap();
        (f.min_x(), f.min_y())
    };
    let o = origin(&w);
    w.pins.heard(pin, PinEvent::Nudge(Arrow::Right, false));
    assert_eq!(origin(&w), (o.0 + 1.0, o.1), "right arrow nudges 1 pt");
    w.pins.heard(pin, PinEvent::Nudge(Arrow::Up, true));
    assert_eq!(origin(&w), (o.0 + 1.0, o.1 + 10.0), "shift+up nudges 10 pt up");
    w.pins.heard(pin, PinEvent::Nudge(Arrow::Left, false));
    w.pins.heard(pin, PinEvent::Nudge(Arrow::Down, true));
    assert_eq!(origin(&w), o, "and back");

    // A drag of the picture: travel is y down, the frame y up.
    w.pins.heard(pin, PinEvent::Moved { dx: 30.0, dy: 20.0, ended: false });
    w.pins.heard(pin, PinEvent::Moved { dx: 50.0, dy: 40.0, ended: true });
    assert_eq!(origin(&w), (o.0 + 50.0, o.1 - 40.0), "dragging moves the pin with the pointer");
    w.pins.heard(pin, PinEvent::Moved { dx: -50.0, dy: -40.0, ended: true });
    assert_eq!(origin(&w), o, "a second drag starts from where the first left it");

    // The right edge dragged out 200pt: 600 wide, the aspect kept, the top-left still.
    let before = w.pins.frame(pin).unwrap();
    w.pins.heard(pin, PinEvent::Resized { sx: 1, sy: 0, dx: 200.0, dy: 0.0, ended: true });
    let after = w.pins.frame(pin).unwrap();
    assert_eq!((after.width(), after.height(), after.min_x(), after.max_y()), (600.0, 450.0, before.min_x(), before.max_y()));
    w.pins.reset_size(pin);

    w.pins.heard(pin, PinEvent::Scrolled { amount: 0.16, option: false });
    assert!(w.pins.frame(pin).unwrap().width() > 400.0, "a scroll zooms");
    w.pins.heard(pin, PinEvent::Magnified(-0.5));
    assert!(w.pins.frame(pin).unwrap().width() < 400.0, "a pinch zooms out");
    w.pins.heard(pin, PinEvent::Menu(MenuChoice::ActualSize));
    assert_eq!(w.pins.frame(pin).unwrap().width(), 400.0, "Actual Size");
    w.pins.heard(pin, PinEvent::Menu(MenuChoice::Zoom(1.25)));
    assert_eq!(w.pins.frame(pin).unwrap().width(), 500.0, "Zoom In");

    w.pins.heard(pin, PinEvent::Scrolled { amount: -0.3, option: true });
    assert!((w.pins.opacity(pin).unwrap() - 0.7).abs() < 1e-9, "Option-scroll fades");
    w.pins.heard(pin, PinEvent::Scrolled { amount: -5.0, option: true });
    assert_eq!(w.pins.opacity(pin), Some(0.1), "never fully invisible");
    w.pins.heard(pin, PinEvent::Menu(MenuChoice::Opacity(0.25)));
    assert_eq!(w.pins.opacity(pin), Some(0.25), "menu opacity 25% applies");

    w.pins.heard(pin, PinEvent::Close);
    assert!(w.pins.ids().is_empty(), "Escape and the close button remove the pin");
    drop(w.app);
}

#[test]
fn lock_mode_copy_and_the_menu_bar_panel() {
    let w = world();
    let (a, b) = (w.pins.pin(picture(200, 100), 1.0).unwrap(), w.pins.pin(picture(400, 300), 1.0).unwrap());
    w.pins.heard(b, PinEvent::Menu(MenuChoice::Lock));
    assert!(w.pins.is_locked(b) && w.pins.has_locked(), "Lock Mode locks the pin");

    let summaries = w.pins.summaries();
    let titles: Vec<&str> = summaries.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Pin 1 \u{2013} 200 \u{00D7} 100", "Pin 2 \u{2013} 400 \u{00D7} 300"], "listed in order");
    assert_eq!(summaries.iter().map(|s| s.is_locked).collect::<Vec<_>>(), [false, true]);
    let inputs = cornermark::menu::model::PanelInputs { pins: summaries.clone(), ..Default::default() };
    let model = MenuPanelModel::make(&inputs, &|_| String::new());
    let section = model.sections.iter().find_map(|s| match s {
        Section::Pins { header, pins, bulk } => Some((header.clone(), pins.len(), bulk.len())),
        _ => None,
    });
    assert_eq!(section, Some(("Pinned screenshots".to_owned(), 2, 2)), "two pins: their rows, Unlock all and Close all");

    w.pins.perform(PanelItem::TogglePinLock(summaries[1].id));
    assert!(!w.pins.is_locked(b), "the panel's lock button unlocks");
    w.pins.set_locked(a, true);
    w.pins.set_locked(b, true);
    w.pins.perform(PanelItem::UnlockAllPins);
    assert!(!w.pins.has_locked(), "Unlock all clears every lock");

    w.pins.copy(a);
    let copied = w.clipboard.0.lock().unwrap().clone();
    assert_eq!(copied.len(), 1);
    assert_eq!(Bitmap::decode_png(&copied[0]).unwrap(), picture(200, 100), "Copy puts the pin's picture on the clipboard");

    w.pins.perform(PanelItem::ClosePin(summaries[0].id));
    assert_eq!(w.pins.ids(), vec![b], "the panel closes that pin only");
    w.pins.perform(PanelItem::CloseAllPins);
    assert!(w.pins.ids().is_empty(), "Close all");
    drop(w.app);
}

#[test]
fn the_quick_access_pin_button_pins_the_card_and_closes_it() {
    let w = world();
    let huds = cornermark::hud::Huds::new(w.app.handle());
    let services = cornermark::quick_access::Services {
        outputs: w.clipboard.clone(),
        clock: Arc::new(|| 0.0),
        screen: Arc::new(|| Some(laptop())),
        drag_folder: std::env::temp_dir(),
        actions: cornermark::quick_access::CardActions {
            pin: w.pins.card_action(),
            ..cornermark::quick_access::CardActions::unconnected()
        },
        timer: false,
    };
    let cards = QuickAccess::new(w.app.handle(), shared(SettingsStore::memory()), huds, services);
    let card = cards.add(picture(800, 600), 2.0);
    assert_eq!(cards.perform(card, CardAction::Pin), cornermark::dispatch::Outcome::Done);
    assert!(cards.cards().is_empty(), "the card closed");
    let pins = w.pins.ids();
    assert_eq!(pins.len(), 1, "a pin was made");
    assert_eq!(w.pins.frame(pins[0]).unwrap().size.width, 400.0, "at the capture's point size");
    drop(w.app);
}

/// A pin dragged until its middle is over another display moves to it, at the same size in
/// points (Swift's pin is a window that goes to any display).
#[test]
fn a_pin_dragged_onto_another_display_moves_there() {
    let w = world();
    let pin = w.pins.pin(picture(400, 300), 1.0).unwrap();
    assert_eq!(w.pins.frame(pin), Some(Rect::new(520.0, 323.0, 400.0, 300.0)));
    assert_eq!(w.pins.display(pin), Some(rune::DisplayTarget::Primary));

    w.pins.heard(pin, PinEvent::Moved { dx: 600.0, dy: 0.0, ended: true });
    assert_eq!(w.pins.display(pin), Some(rune::DisplayTarget::Primary), "its middle still on the laptop");
    assert_eq!(w.pins.frame(pin), Some(Rect::new(1120.0, 323.0, 400.0, 300.0)));

    // The middle at x 1620, 427 from the top: 90, 213.5 points into the external display.
    w.pins.heard(pin, PinEvent::Moved { dx: 300.0, dy: 0.0, ended: true });
    assert_eq!(w.pins.display(pin), Some(rune::DisplayTarget::Native(rune::NativeDisplayId::Windows(2))));
    assert_eq!(w.pins.frame(pin), Some(Rect::new(-110.0, 716.5, 400.0, 300.0)), "y up from the external display's bottom");
    let m = SHADOW_MARGIN as f32;
    assert_eq!(w.pins.placement(pin).unwrap().1, [-110.0 - m, 63.5 - m, 400.0 + 2.0 * m, 300.0 + 2.0 * m]);

    w.pins.heard(pin, PinEvent::Nudge(Arrow::Right, true));
    assert_eq!(w.pins.frame(pin).unwrap().min_x(), -100.0, "it keeps moving on its new display");
}
