//! The menu panel: what it lists ([`model`]), how the keyboard walks it ([`focus`]), where it
//! opens ([`placement`]) and how it is drawn ([`view`]).
//!
//! The panel is a non-activating overlay that takes keys on demand, so the app in front keeps
//! its focus (Swift `MenuPanel`, an `NSPanel` with `.nonactivatingPanel`). Choosing an item closes
//! the panel first and runs the item afterwards, so the panel is gone before anything it starts
//! can draw or capture.

pub mod focus;
pub mod model;
pub mod placement;
pub mod view;

use rune::{App, AppSpec, Key, KeyEvent, Tx};

use focus::{Direction, MenuFocus};
use model::{MenuPanelModel, PanelInputs, PanelItem};

/// What the panel tells the app. The real run hides the overlay and runs actions; tests leave
/// them out and read [`MenuPanel::chosen`] and [`MenuPanel::is_open`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Host {
    pub activate: Option<fn(PanelItem)>,
    pub close: Option<fn()>,
}

/// The panel's state.
#[derive(Debug)]
pub struct MenuPanel {
    /// What the model is made from; kept so a language change can make it again.
    pub inputs: PanelInputs,
    /// How a recent capture's date is written (the live panel: `history::model::menu_date_text`).
    pub date_text: fn(f64) -> String,
    /// A recent capture's thumbnail, when it is decoded (the live panel: `history::live::thumbnail`).
    pub thumbnail: Thumbnails,
    pub model: MenuPanelModel,
    pub focus: MenuFocus,
    open: bool,
    /// Every item chosen, in order.
    pub chosen: Vec<PanelItem>,
    pub host: Host,
    /// [`cornermark_l10n::revision`] last seen; a language change re-renders in place.
    pub language_revision: u64,
}

impl Default for MenuPanel {
    fn default() -> MenuPanel {
        MenuPanel::new(Host::default())
    }
}

fn no_date(_: f64) -> String {
    String::new()
}

/// Finds a recent capture's thumbnail.
pub type Thumbnails = fn(cornermark_core::document::Uuid) -> Option<crate::history::Thumbnail>;

fn no_thumbnail(_: cornermark_core::document::Uuid) -> Option<crate::history::Thumbnail> {
    None
}

impl MenuPanel {
    pub fn new(host: Host) -> MenuPanel {
        MenuPanel {
            inputs: PanelInputs::default(),
            date_text: no_date,
            thumbnail: no_thumbnail,
            model: MenuPanelModel::default(),
            focus: MenuFocus::default(),
            open: false,
            chosen: Vec::new(),
            host,
            language_revision: cornermark_l10n::revision(),
        }
    }

    fn make(&self) -> MenuPanelModel {
        MenuPanelModel::make(&self.inputs, &self.date_text)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens on `inputs`, with no focus ring until an arrow key.
    pub fn open(&mut self, inputs: PanelInputs) {
        self.inputs = inputs;
        self.model = self.make();
        self.focus = MenuFocus::new(self.model.focus_rows());
        self.open = true;
    }

    /// Shows changed inputs, keeping the focus where its item remains (an update arriving while
    /// the panel is open, a language change).
    pub fn refresh(&mut self, inputs: PanelInputs) {
        self.inputs = inputs;
        self.model = self.make();
        self.focus.rebase(self.model.focus_rows());
    }

    /// Makes the model again in the current language.
    pub fn follow_language(&mut self) {
        self.language_revision = cornermark_l10n::revision();
        self.refresh(self.inputs.clone());
    }

    pub fn close(&mut self) {
        if !std::mem::replace(&mut self.open, false) {
            return;
        }
        if let Some(close) = self.host.close {
            close();
        }
    }

    /// Closes the panel, then runs `item`.
    pub fn activate(&mut self, item: PanelItem) {
        self.close();
        self.chosen.push(item);
        if let Some(run) = self.host.activate {
            run(item);
        }
    }

    /// Arrows move the ring, Return and Space press what it is on, Escape closes. Anything else
    /// is not the panel's. Left and right swap in a right-to-left language.
    pub fn handle_key(&mut self, key: &Key) -> bool {
        let rtl = view::is_rtl();
        let direction = match key {
            Key::Up => Direction::Up,
            Key::Down => Direction::Down,
            Key::Left if rtl => Direction::Right,
            Key::Left => Direction::Left,
            Key::Right if rtl => Direction::Left,
            Key::Right => Direction::Right,
            Key::Enter => return self.press_focused(),
            Key::Text(t) if t == " " => return self.press_focused(),
            Key::Escape => {
                self.close();
                return true;
            }
            _ => return false,
        };
        self.focus.move_by(direction);
        true
    }

    fn press_focused(&mut self) -> bool {
        if let Some(item) = self.focus.current() {
            self.activate(item);
        }
        true
    }
}

/// The overlay's (and the preview's) key handler.
pub fn on_key(s: &mut MenuPanel, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.mods.cmd || e.mods.ctrl || e.mods.alt {
        return false;
    }
    let handled = s.handle_key(&e.key);
    if handled {
        tx.instant();
    }
    handled
}

/// The panel as an app of its own, open on the app's inputs at launch: what headless tests and
/// `cornermark --menu-panel --snap` render. The real panel is an overlay with the same view and
/// keys. Scenes: `menu`, `menu-update`, `menu-full`, `menu-recording`.
pub fn preview_app() -> App<MenuPanel> {
    cornermark_design::register_fonts();
    let size = view::overlay_size(&MenuPanelModel::make(&PanelInputs::default(), &no_date));
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        on_key: Some(on_key),
        scenes: scenes::ALL,
        ..AppSpec::new(crate::identity::current().name, size, open_default, view::view)
    });
    follow_language(&app.handle());
    app
}

fn open_default() -> MenuPanel {
    let mut s = MenuPanel::default();
    s.open(PanelInputs::default());
    s
}

/// Keeps a panel on the current language.
pub(crate) fn follow_language(handle: &rune::AppHandle<MenuPanel>) {
    let handle = handle.clone();
    cornermark_l10n::on_change(move |_| handle.update(|s, _| s.follow_language())).forever();
}

/// Named states for review snapshots (Swift `checkMenuPanelSnapshots`).
pub mod scenes {
    use cornermark_core::document::Uuid;

    use super::MenuPanel;
    use super::model::{PanelInputs, PinSummary, RecentCapture, RecordingPhase, UpdateState};

    /// A named state and how to reach it.
    pub type Scene = (&'static str, fn(&mut MenuPanel));

    pub const ALL: &[Scene] = &[("menu", menu), ("menu-update", update), ("menu-full", full), ("menu-recording", recording)];

    fn menu(s: &mut MenuPanel) {
        s.open(PanelInputs::default());
    }

    fn update(s: &mut MenuPanel) {
        s.open(PanelInputs { update: UpdateState::Available { version: "0.3.0".into() }, ..PanelInputs::default() });
    }

    /// Everything at once: the update row, recents, hidden overlays, a restorable card, two pins.
    pub fn full_inputs() -> PanelInputs {
        PanelInputs {
            update: UpdateState::Available { version: "0.3.0".into() },
            overlays_hidden: true,
            can_restore_overlay: true,
            pins: vec![
                PinSummary { id: Uuid(1), title: "Pin 1 \u{2013} 800 \u{00D7} 600".into(), is_locked: false },
                PinSummary { id: Uuid(2), title: "Pin 2 \u{2013} 400 \u{00D7} 300".into(), is_locked: true },
            ],
            recent: (0..3)
                .map(|i| RecentCapture { id: Uuid(10 + i), created_at: i as f64 * 60.0, kind_title: "Area".into(), is_recording: false })
                .collect(),
            ..PanelInputs::default()
        }
    }

    fn full(s: &mut MenuPanel) {
        s.open(full_inputs());
    }

    fn recording(s: &mut MenuPanel) {
        s.open(PanelInputs { recording: RecordingPhase::Recording, camera_full_screen: Some(false), ..PanelInputs::default() });
    }
}
