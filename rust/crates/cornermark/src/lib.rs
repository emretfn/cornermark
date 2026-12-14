//! Cornermark, the Rust port (spec #64): the menu bar and tray app.
//!
//! [`app`] builds the Rune app (used as is by headless tests); [`run`] adds what only a real
//! launch has (the single-instance claim, the tray icon and its menu panel) and runs it.

pub mod actions;
pub mod capture;
pub mod dispatch;
pub mod editor;
pub mod history;
pub mod hot_keys;
pub mod hud;
pub mod identity;
pub mod language;
pub mod launch;
mod links;
pub mod log;
pub mod menu;
pub mod migration;
mod panel;
pub mod permission;
pub mod pins;
pub mod places;
pub mod quick_access;
pub mod recording;
pub mod settings;
pub mod text_recognition;
pub mod tray;
pub mod updates;
pub mod url_action;
pub mod video_editor;
mod view;
pub mod whats_new;

use rune::{App, AppSpec, Tray, Tx};

use crate::actions::ActionId;
use crate::menu::model::{PanelInputs, PanelItem};

/// The app's state.
#[derive(Debug, Default)]
pub struct Shell {
    /// The last link on the app's scheme the system opened with it.
    pub last_link: Option<String>,
    /// What became of that link, or of the last file opened with the app, when it did not run:
    /// "Unavailable: camera" for a part this app lacks, "Ignored: …" with the parse error.
    /// `None` when it ran.
    pub last_link_report: Option<String>,
    /// The features links, shortcuts and the menu reach; each install puts its part here.
    pub features: dispatch::ShellFeatures,
    /// [`cornermark_l10n::revision`] the view last saw; a language change bumps it, which
    /// re-renders the window in place.
    pub language_revision: u64,
    /// Whether the window lays out right to left (Arabic, Hebrew, Persian).
    pub right_to_left: bool,
    /// Every panel item and global shortcut run, in order.
    pub performed: Vec<PanelItem>,
    /// The settings, shared with the Settings window.
    pub settings: settings::SharedStore,
    /// The update check and what it found.
    pub updates: updates::Updates,
    /// The pinned screenshots (`pins::install`).
    pub pins: Option<pins::Pins>,
    /// Capture history, once `history::install` added it.
    pub history: Option<history::History>,
}

impl Shell {
    /// What the menu panel is made from now: the shortcuts from Settings. Updates, pins and
    /// history fill in the rest as they arrive.
    pub fn panel_inputs(&self) -> PanelInputs {
        PanelInputs {
            shortcuts: settings::lock(&self.settings).value().shortcuts(),
            update: self.updates.state.panel(),
            recording: self.features.recording_phase(),
            pins: self.pins.as_ref().map(pins::Pins::summaries).unwrap_or_default(),
            recent: self.history.as_ref().map(history::History::recent).unwrap_or_default(),
            ..PanelInputs::default()
        }
    }

    /// The Settings timer that `cornermark://timer` without `seconds` uses.
    pub fn timer_seconds(&self) -> i64 {
        settings::lock(&self.settings).value().timer_seconds
    }

    /// Runs a panel item (Swift `AppCoordinator.perform(menu:)`): Quit quits, an action runs
    /// through the same features links reach (Swift `perform(id:)`).
    pub fn perform(&mut self, item: PanelItem, tx: &mut Tx) {
        self.performed.push(item);
        match item {
            PanelItem::Action(ActionId::Quit) => tx.quit(),
            PanelItem::Action(id) => self.run_action(id),
            PanelItem::TogglePinLock(_) | PanelItem::ClosePin(_) | PanelItem::UnlockAllPins | PanelItem::CloseAllPins => {
                if let Some(pins) = &self.pins {
                    pins.perform(item);
                }
            }
            PanelItem::Recent(id) => self.open_recent(id, tx),
        }
    }

    /// Opens a recent capture as History's Edit does (Swift `perform(menu: .recent)`).
    fn open_recent(&mut self, id: cornermark_core::document::Uuid, tx: &mut Tx) {
        let Some(record) = self.history.as_ref().and_then(|h| h.record(id)) else { return };
        match self.history.as_ref().map(|h| h.edit(&record)) {
            Some(history::Opened::Play(file)) => {
                if let Err(e) = tx.open_path(&file) {
                    crate::log::error(&format!("could not play {}: {e:?}", file.display()));
                }
            }
            Some(history::Opened::Done(dispatch::Outcome::Unavailable(feature))) => {
                log::error(&format!("recent capture: {} unavailable", feature.name()));
            }
            _ => {}
        }
    }

    /// Runs the action `id` names through the features links reach (Swift `perform(id:)`): what
    /// a menu item and a global shortcut do. Actions without an [`url_action::AppAction`] (Quit)
    /// do nothing here.
    fn run_action(&mut self, id: ActionId) {
        if let Some(action) = url_action::AppAction::make(id, self.timer_seconds()) {
            dispatch::perform(&action, &mut self.features);
        }
    }
}

/// The app as Rune runs it: windowless (it lives in the menu bar or tray), receiving links.
pub fn app() -> App<Shell> {
    let id = identity::current();
    cornermark_design::register_fonts();
    let spec = AppSpec { families: cornermark_design::FAMILIES, ..AppSpec::new(id.name, view::SIZE, shell, view::view) };
    // An accessory app on macOS: no Dock icon, launching takes no focus (Swift `.accessory`).
    let app = App::new(spec).windowless().accessory().on_open_url(links::on_open_url).on_open_files(launch::on_open_files);
    language::follow(app.handle());
    let handle = app.handle();
    app.handle().update(move |s, _| {
        s.features.shell = Some(handle.clone());
        s.updates.handle = Some(handle);
    });
    app
}

fn shell() -> Shell {
    Shell { language_revision: cornermark_l10n::revision(), right_to_left: cornermark_l10n::is_right_to_left(), ..Shell::default() }
}

/// Runs the real app until it quits from its menu panel. Each step needs the ones before it.
pub fn run() {
    let id = identity::current();
    if !cornermark_platform::claim_instance(id.bundle_id, &[id.url_scheme]) {
        return;
    }
    let store = open_settings(id);
    // Swift opens History before anything else and quits when it cannot (`AppEnvironment.live`).
    let history_store = match open_history(id) {
        Ok(history_store) => history_store,
        Err(e) => return cannot_open_history(&e),
    };
    // Swift DEBUG logs this line; the dev build is ours. The verify scripts wait for it.
    if id == identity::DEV {
        log::notice(&format!(
            "launch pid={} isolated={} screenPermission={}",
            std::process::id(),
            places::is_isolated(),
            cornermark_platform::screen_capture_allowed()
        ));
    }
    let mut app = install_shell(&store);
    let installed = install_features(&mut app, id, &store, history_store);
    recover_recordings(&installed);
    if !install_tray(&app, id) {
        return;
    }
    // The tray menu's labels and the update label follow a language change at once.
    let label_handle = app.handle();
    let menu_language = cornermark_l10n::on_change(move |_| {
        if let Ok(guard) = panel::TRAY.lock()
            && let Some(t) = guard.as_ref()
        {
            t.set_menu(tray::menu());
        }
        label_handle.update(|s, _| tray::show_update(&s.updates.state.panel()));
    });
    updates::controller::start(&app.handle());
    history::start_maintenance(&installed.history);
    app.run();
    drop(menu_language);
    drop(panel::TRAY.lock().unwrap_or_else(|e| e.into_inner()).take());
}

/// The settings, after the Swift app's preferences moved over once (M1), with the interface in
/// their language before anything is built.
fn open_settings(id: identity::Identity) -> settings::SharedStore {
    migration::at_launch(id);
    let store = settings::shared(settings::open_for(id));
    language::set_at_launch(settings::lock(&store).value().language);
    language::apply_to_rune(&cornermark_l10n::current());
    store
}

fn open_history(id: identity::Identity) -> std::io::Result<cornermark_core::capture_store::CaptureStore> {
    let root = history::location(id).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no application data folder"))?;
    cornermark_core::capture_store::CaptureStore::open(root)
}

/// Swift's launch failure: a fault, then an alert (none in a scripted instance), and no app.
fn cannot_open_history(error: &std::io::Error) {
    log::fault(&format!("cannot open capture history: {error}"));
    if !places::is_isolated() {
        rune::MessageDialog::warning(cornermark_l10n::tr("Cornermark cannot open its capture history")).detail(error.to_string()).show();
    }
}

/// The app with its global shortcuts, the files it was opened with, the update check, and the
/// windows of its own: Settings, What's New, the menu panel and the permission window.
fn install_shell(store: &settings::SharedStore) -> App<Shell> {
    // The global shortcuts register as soon as the app runs (Swift `installHotKeys`).
    let (mut app, hot_keys) = hot_keys::install(app(), store.clone());
    if cornermark_platform::OPENS_FILES_AS_ARGUMENTS {
        // A file opened with the app comes as an argument: this launch's, and a later launch's
        // through the single-instance pipe.
        let files = launch::files(&std::env::args_os().skip(1).collect::<Vec<_>>(), std::env::current_dir().ok().as_deref());
        app = app.on_open_args(launch::on_open_args);
        if !files.is_empty() {
            app.handle().update(move |s, _| launch::open(s, &files));
        }
    }
    let update_huds = hud::Huds::new(app.handle());
    let service = updates::live_service();
    let (window_service, shell_store) = (service.clone(), store.clone());
    app.handle().update(move |s, _| {
        s.settings = shell_store;
        s.updates.service = service;
        s.updates.ui = std::sync::Arc::new(updates::LiveUi { huds: Some(update_huds) });
    });
    settings::live::install(&mut app, store.clone(), hot_keys);
    whats_new::live::install(&mut app, window_service);
    panel::install(&mut app);
    permission::install(&mut app);
    app
}

/// What the later launch steps reach.
struct Installed {
    history: history::History,
    recordings: recording::Recordings,
}

/// Opens a project in the video editor through the app's features, as a link does: History and
/// the cards are made before the video editor, which lists into them.
fn open_project(handle: rune::AppHandle<Shell>) -> quick_access::Action<std::path::Path> {
    std::sync::Arc::new(move |folder: &std::path::Path| {
        let action = url_action::AppAction::OpenRecording(folder.to_path_buf());
        handle.update(move |s, _| {
            dispatch::perform(&action, &mut s.features);
        });
        dispatch::Outcome::Done
    })
}

/// Captures and everything a capture reaches, in Swift's listener order: the editor, then Quick
/// Access, then History; then the video editor and recording.
fn install_features(
    app: &mut App<Shell>,
    id: identity::Identity,
    store: &settings::SharedStore,
    history_store: cornermark_core::capture_store::CaptureStore,
) -> Installed {
    use std::sync::Arc;
    let capture_services = capture::Services::live(Arc::new(|| {
        permission::open();
    }));
    let outputs = capture_services.outputs.clone();
    let capturer = capture::install(app, store.clone(), capture_services);
    let pinned = pins::install(app, capturer.huds(), pins::Services::live(outputs.clone()));
    let editors = editor::install(app, &capturer, outputs.clone(), Some(pinned.clone()));
    let text = text_recognition::TextRecognition::new(text_recognition::Services::live(), capturer.huds());
    // Convert to GIF on a card or in History; the GIF is delivered as its own recording (R6).
    let gifs = recording::gif::Gifs::live(&capturer);
    let mut card_services = quick_access::Services::live(outputs.clone());
    card_services.actions.annotate = editors.annotate_action();
    card_services.actions.pin = pinned.card_action();
    card_services.actions.recognize_text = text.card_action();
    card_services.actions.make_gif = gifs.card_action();
    card_services.actions.edit_recording = open_project(app.handle());
    let cards = quick_access::install(app, store.clone(), &capturer, card_services);
    cards.read_natural_scrolling(cornermark_platform::natural_scrolling);
    cards.read_reduced_motion(cornermark_platform::reduced_motion);
    text_recognition::install(app, &capturer, text);
    let mut history_services = history::Services::live(outputs, places::is_isolated());
    history_services.actions = history::HistoryActions {
        edit_picture: editors.edit_action(),
        open_project: open_project(app.handle()),
        make_gif: gifs.history_action(),
    };
    let history = history::install_store(app, store.clone(), &capturer, Some(cards.clone()), history_store, history_services);
    let video_services = video_editor::live_services(
        &capturer,
        store.clone(),
        recording::Services::default_folder_for_this_instance(),
        Some(history.clone()),
        cards,
    );
    let video_editors = video_editor::VideoEditors::new(app.handle(), video_services);
    app.handle().update(move |s, _| s.features.video_editors = Some(video_editors));
    let huds = hud::Huds::new(app.handle());
    let recording_services = recording::Services::live(
        Arc::new(|| {
            permission::open();
        }),
        Arc::new(move |h| huds.show(h)),
    );
    let recordings = recording::install(app, store.clone(), recording_services, Some(capturer));
    recordings.set_camera(recording::camera::CameraServices::live());
    // A project records the pointer as a track (R7); every recording is noted in the journal
    // while it runs.
    recordings.set_pointer(recording::pointer_for_this_instance());
    recordings.set_journal(recording::journal::Journal::live(id));
    Installed { history, recordings }
}

/// Finishes what a crash cut off (Swift `recoverRecordings`), off the UI thread.
fn recover_recordings(installed: &Installed) {
    let (recordings, history) = (installed.recordings.clone(), installed.history.clone());
    std::thread::spawn(move || {
        recordings.recover(&|location| {
            history
                .list(&cornermark_core::capture_store::CaptureFilter::default())
                .iter()
                .any(|r| r.video.as_ref().is_some_and(|v| v.path() == location))
        })
    });
}

/// The menu bar item or tray icon. Without it nothing reaches the app, so a launch that cannot
/// make it logs a fault and quits instead of running unreachable; returns false then.
fn install_tray(app: &App<Shell>, id: identity::Identity) -> bool {
    let handle = app.handle();
    let tray = Tray::new(tray::spec(id), move |event| match tray::click(&event) {
        tray::Click::TogglePanel => panel::toggle(),
        tray::Click::Quit => handle.quit(),
        tray::Click::Nothing => {}
    });
    let t = match tray {
        Ok(t) => t,
        Err(e) => {
            log::fault(&format!("menu bar item unavailable, quitting: {e:?}"));
            return false;
        }
    };
    t.set_title(tray::status_title(id, &menu::model::UpdateState::Idle, None));
    *panel::TRAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
    // A tray drawn as it is (Windows) is redrawn when the taskbar turns light or dark.
    cornermark_platform::watch_tray_theme(|light| {
        if let Ok(guard) = panel::TRAY.lock()
            && let Some(t) = guard.as_ref()
            && let Err(e) = t.set_icon(tray::icon(light))
        {
            log::error(&format!("tray icon: {e:?}"));
        }
    });
    true
}
