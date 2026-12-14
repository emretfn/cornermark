//! The Settings window (Swift `SettingsWindowController`): a 760 × 560 window, not resizable,
//! its content under a transparent title bar; a 200 pt sidebar with one item per pane, and the
//! selected pane's page scrolling beside it. Switching panes never resizes the window. A
//! language change rebuilds every page in place, keeping the pane and the scroll position.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use cornermark_design::{Role, SelectState, SidebarItem, Theme, space};
use cornermark_l10n::{tr, tr_args, tr_ctx};
use rune::{App, AppHandle, AppSpec, Cx, El, KeyEvent, ScrollSpec, Tx, col, el, row};

use super::form::metrics::*;
use super::recorder::Recorder;
use super::system::{Access, Listening, System};
use super::{Settings, SharedStore, lock, panes};
use crate::actions::ActionId;
use crate::hot_keys::{self, Detached, HotKeys, SharedHotKeys};
use crate::language;

/// The window's key: headless tools reach it with `--window settings`.
pub const KEY: &str = "settings";

/// The panes, in sidebar order (Swift `SettingsWindowController.panes`). The language picker is
/// a row of General, as in Swift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    General,
    Shortcuts,
    QuickAccess,
    Capture,
    Recording,
    Audio,
    Camera,
    Permissions,
}

impl Pane {
    pub const ALL: [Pane; 8] =
        [Pane::General, Pane::Shortcuts, Pane::QuickAccess, Pane::Capture, Pane::Recording, Pane::Audio, Pane::Camera, Pane::Permissions];

    /// Names the pane in identifiers: stable English, unlike the title (Swift `paneID`).
    pub const fn id(self) -> &'static str {
        match self {
            Pane::General => "general",
            Pane::Shortcuts => "shortcuts",
            Pane::QuickAccess => "quick-access",
            Pane::Capture => "capture",
            Pane::Recording => "recording",
            Pane::Audio => "audio",
            Pane::Camera => "camera",
            Pane::Permissions => "permissions",
        }
    }

    pub fn title(self) -> String {
        match self {
            Pane::General => tr("General"),
            Pane::Shortcuts => tr("Shortcuts"),
            Pane::QuickAccess => tr("Quick Access"),
            Pane::Capture => tr_ctx("Capture", "settings pane"),
            Pane::Recording => tr("Recording"),
            Pane::Audio => tr("Audio"),
            Pane::Camera => tr("Camera"),
            Pane::Permissions => tr("Permissions"),
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Pane::General => "gearshape",
            Pane::Shortcuts => "command",
            Pane::QuickAccess => "rectangle.stack",
            Pane::Capture => "camera.viewfinder",
            Pane::Recording => "record.circle",
            Pane::Audio => "mic",
            Pane::Camera => "web.camera",
            Pane::Permissions => "lock.shield",
        }
    }
}

/// How a global shortcut's registration went (Swift `HotKeyStatus`); [`hot_keys`] registers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotKeyStatus {
    Unassigned,
    Registered,
    Failed(String),
}

/// The window's state.
pub struct SettingsWindow {
    pub store: SharedStore,
    pub system: Arc<dyn System>,
    pub pane: Pane,
    /// Each popup's menu, by the popup's key.
    pub menus: BTreeMap<String, SelectState>,
    pub recorder: Recorder,
    /// Why the login item could not be changed, shown under its row.
    pub login_error: Option<String>,
    /// The global shortcuts' registrations: re-applied when a shortcut changes, read for how
    /// each went.
    pub hot_keys: SharedHotKeys,
    /// [`cornermark_l10n::revision`] the view last saw; a change re-renders in place.
    pub language_revision: u64,
    /// Whether the window is on screen; the Audio pane listens only then.
    pub visible: bool,
    /// The microphone the Audio pane listens to while it shows (Swift `AudioPane.listening`).
    pub listening: Option<Listening>,
    /// What the Audio pane's input level meter shows.
    pub meter: crate::recording::audio::LevelMeter,
    /// The microphone (by id) that could not be opened: its note says so until another is chosen.
    pub meter_failed: Option<Option<String>>,
}

impl SettingsWindow {
    pub fn new(store: SharedStore, system: Arc<dyn System>, hot_keys: SharedHotKeys) -> SettingsWindow {
        SettingsWindow {
            store,
            system,
            pane: Pane::General,
            menus: BTreeMap::new(),
            recorder: Recorder::default(),
            login_error: None,
            hot_keys,
            language_revision: cornermark_l10n::revision(),
            visible: true,
            listening: None,
            meter: Default::default(),
            meter_failed: None,
        }
    }

    /// Shows the chosen microphone's level while the Audio pane is on show and the microphone is on
    /// and allowed (Swift `AudioPane.listen`); stops listening otherwise. True when the pane changed.
    pub fn follow_microphone(&mut self, tx: &mut Tx) -> bool {
        let a = self.settings().recording.audio;
        let wanted = self.visible && self.pane == Pane::Audio && a.microphone && self.system.microphone_access() == Access::Allowed;
        if !wanted {
            let changed = self.listening.take().is_some() || self.meter != Default::default() || self.meter_failed.is_some();
            self.meter.reset();
            self.meter_failed = None;
            return changed;
        }
        let mut changed = false;
        if self.listening.as_ref().is_some_and(|l| l.id != a.microphone_id) {
            self.listening = None;
            self.meter.reset();
            changed = true;
        }
        if self.meter_failed.as_ref().is_some_and(|id| *id != a.microphone_id) {
            self.meter_failed = None;
            changed = true;
        }
        if self.listening.is_none() && self.meter_failed.is_none() {
            let id = a.microphone_id.clone();
            match self.system.open_microphone(id.clone()).map(|source| Listening::start(id.clone(), source)) {
                Some(Ok(listening)) => self.listening = Some(listening),
                Some(Err(e)) => {
                    crate::log::error(&format!("settings microphone not opened: {e}"));
                    self.meter_failed = Some(id);
                }
                None => self.meter_failed = Some(id),
            }
            changed = true;
        }
        if let Some(l) = &self.listening {
            self.meter.show(l.hearing.now().level, cornermark_record::audio::clock_now());
            // About 30 times a second (Swift's meter timer).
            tx.wake_after(std::time::Duration::from_millis(33));
            changed = true;
        }
        changed
    }

    /// How `id`'s global shortcut registration went.
    pub fn hot_key_status(&self, id: ActionId) -> HotKeyStatus {
        hot_keys::lock(&self.hot_keys).status(id)
    }

    /// Every global shortcut's status (Swift `hotKeyStatus()`).
    pub fn hot_key_statuses(&self) -> HashMap<ActionId, HotKeyStatus> {
        hot_keys::lock(&self.hot_keys).statuses()
    }

    /// The settings now.
    pub fn settings(&self) -> Settings {
        lock(&self.store).value().clone()
    }

    /// Changes the settings, then does what a change asks of the app (Swift
    /// `AppCoordinator.settingsChanged`): the global shortcuts, the login item and the interface
    /// language.
    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        let changed = lock(&self.store).update(f);
        if let Some((old, new)) = changed {
            if old.custom_shortcuts != new.custom_shortcuts || old.disabled_shortcuts != new.disabled_shortcuts {
                hot_keys::lock(&self.hot_keys).apply(&new.shortcuts());
            }
            if old.launch_at_login != new.launch_at_login {
                self.apply_login_item(new.launch_at_login);
            }
            if old.language != new.language {
                language::apply_setting(new.language);
            }
        }
    }

    /// Swift `applyLoginItem`: a failure puts the setting back and says why.
    fn apply_login_item(&mut self, wanted: bool) {
        if self.system.login_item_enabled() == wanted {
            self.login_error = None;
            return;
        }
        match self.system.set_login_item(wanted) {
            Ok(()) => self.login_error = None,
            Err(reason) => {
                lock(&self.store).update(|s| s.launch_at_login = !wanted);
                self.login_error = Some(tr_args("Could not change login item: {reason}", &[("reason", reason.into())]));
            }
        }
    }

    /// Shows `pane` in place (Swift `select(pane:)`): the window keeps its size, the page starts
    /// at its top, and a shortcut being recorded stops.
    pub fn select(&mut self, pane: Pane, tx: &mut Tx) {
        self.pane = pane;
        self.recorder.stop();
        self.menus.clear();
        tx.scroll_to(SCROLL_KEY, 0.0, 0.0);
    }

    /// The popup state for `key`, made on first use.
    pub fn menu(&mut self, key: &str) -> &mut SelectState {
        self.menus.entry(key.to_owned()).or_default()
    }
}

/// The layer open popup menus draw in, over the page's later rows.
pub const MENU_LAYER: &str = "settings.menus";

/// The page's scroll view.
pub const SCROLL_KEY: &str = "settings.scroll";

/// Swift `SettingsWindowController.window.title`.
pub fn title() -> String {
    tr("Cornermark Settings")
}

fn poll(s: &mut SettingsWindow, _t: f64, tx: &mut Tx) -> bool {
    s.follow_microphone(tx)
}

fn on_visibility(s: &mut SettingsWindow, visible: bool, tx: &mut Tx) {
    s.visible = visible;
    tx.request_poll();
}

fn view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let t = Theme::from_cx(cx);
    let settings = s.settings();
    row()
        .key("settings.window")
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(sidebar(s, t))
        .child(col().key(SCROLL_KEY).grow(1.0).h_full().min_w(0.0).scroll(ScrollSpec::default()).child(panes::page(s, &settings, t, cx)))
        .child(el().absolute(0.0, 0.0).w_full().h_full().overlay_target(MENU_LAYER))
}

/// The leading column: the full height on the surface colour, one hairline on the side facing
/// the page (Swift `SidebarView`).
fn sidebar(s: &SettingsWindow, t: Theme) -> El {
    // s12 in from both edges of the sidebar; the hairline takes one point of the trailing s12.
    let mut items = col().w_full().pt(SIDEBAR_TOP).pl(space::S12).pr(space::S12 - 1.0).gap(space::S2);
    for pane in Pane::ALL {
        items = items.child(
            SidebarItem::new(pane.symbol(), pane.title())
                .selected(s.pane == pane)
                .build(t)
                .key(format!("settings.sidebar.{}", pane.id()))
                .on_press(move |s: &mut SettingsWindow, tx: &mut Tx| {
                    s.select(pane, tx);
                    tx.instant();
                }),
        );
    }
    row()
        .key("settings.sidebar")
        .w(SIDEBAR_WIDTH)
        .h_full()
        .fill(t.c(Role::BgSurface))
        .window_drag()
        .child(items.grow(1.0).h_full())
        .child(el().w(1.0).h_full().fill(t.c(Role::Separator)))
}

/// Keys go to a shortcut being recorded first (Swift `ShortcutRecorderView.keyDown`).
fn on_key(s: &mut SettingsWindow, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(outcome) = s.recorder.key(e, tx.key_base()) else { return false };
    if s.recorder.phase == super::recorder::Phase::Refused && !matches!(e.key, rune::Key::Modifier { .. }) {
        s.system.refused_key();
    }
    if let Some((id, key)) = outcome {
        panes::set_shortcut(s, id, key);
    }
    tx.instant();
    true
}

type Context = (SharedStore, Arc<dyn System>, SharedHotKeys);

thread_local! {
    /// What the next window made on this thread starts from: [`AppSpec`] takes a plain `fn` to
    /// make the state, so [`app`] leaves the store and the system here for it.
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

fn init() -> SettingsWindow {
    let context = CONTEXT.with(|c| c.borrow().clone());
    let (store, system, hot_keys) = context.unwrap_or_else(|| {
        (super::shared(super::SettingsStore::memory()), Arc::new(super::system::Live), hot_keys::shared(HotKeys::new(Box::new(Detached))))
    });
    SettingsWindow::new(store, system, hot_keys)
}

/// The window as an app of its own, with no global shortcuts registered: what headless tools
/// render.
pub fn app(store: SharedStore, system: Arc<dyn System>) -> App<SettingsWindow> {
    app_with(store, system, hot_keys::shared(HotKeys::new(Box::new(Detached))))
}

/// The window over the app's global shortcut registrations `hot_keys`: what [`spec`] wraps for
/// the running app, and what tests drive with a fake registrar.
pub fn app_with(store: SharedStore, system: Arc<dyn System>, hot_keys: SharedHotKeys) -> App<SettingsWindow> {
    cornermark_design::register_fonts();
    CONTEXT.with(|c| *c.borrow_mut() = Some((store, system, hot_keys)));
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        on_key: Some(on_key),
        poll: Some(poll),
        scenes: scenes::ALL,
        ..AppSpec::new("Cornermark Settings", WINDOW, init, view)
    })
    .modifier_keys()
    .on_visibility(on_visibility)
    .window_options(rune::WindowOptions::default().resizable(false))
    .chrome(rune::Chrome { full_size_content: true, traffic_lights: None, drag_regions: true });
    follow_language(&app.handle());
    // The title in the language at launch; a later change re-sets it.
    app.handle().update(|_, tx| tx.set_title(title()));
    app
}

/// The window for the running app: created hidden, opened from the menu panel or a link.
pub fn spec(store: SharedStore, system: Arc<dyn System>, hot_keys: SharedHotKeys) -> rune::WindowSpec<SettingsWindow> {
    rune::WindowSpec::from_app(KEY, app_with(store, system, hot_keys).windowless())
}

/// Keeps the window on the current language: its title, sidebar and pages rebuild in place.
pub fn follow_language(handle: &AppHandle<SettingsWindow>) {
    let handle = handle.clone();
    cornermark_l10n::on_change(move |_| {
        let revision = cornermark_l10n::revision();
        handle.update(move |s, tx| {
            s.language_revision = revision;
            tx.set_title(title());
        });
    })
    .forever();
}

/// One scene per pane, for review snapshots: `settings-general`, `settings-shortcuts`, ….
pub mod scenes {
    use super::{Pane, SettingsWindow};

    pub type Scene = (&'static str, fn(&mut SettingsWindow));

    pub const ALL: &[Scene] = &[
        ("settings-general", |s| s.pane = Pane::General),
        ("settings-shortcuts", |s| s.pane = Pane::Shortcuts),
        ("settings-quick-access", |s| s.pane = Pane::QuickAccess),
        ("settings-capture", |s| s.pane = Pane::Capture),
        ("settings-recording", |s| s.pane = Pane::Recording),
        ("settings-audio", |s| s.pane = Pane::Audio),
        ("settings-camera", |s| s.pane = Pane::Camera),
        ("settings-permissions", |s| s.pane = Pane::Permissions),
    ];
}
