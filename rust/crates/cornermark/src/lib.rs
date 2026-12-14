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
    /// "Not available yet: capture" for a feature not ported yet, "Ignored: …" with the parse
    /// error. `None` when it ran.
    pub last_link_report: Option<String>,
    /// The features links and actions reach ([`dispatch::Features`]).
    pub features: Box<dyn dispatch::Features>,
    /// [`cornermark_l10n::revision`] the view last saw; a language change bumps it, which
    /// re-renders the window in place.
    pub language_revision: u64,
    /// Whether the window lays out right to left (Arabic, Hebrew, Persian).
    pub right_to_left: bool,
    /// Every panel item run, in order.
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
            PanelItem::Action(id) => self.run_action(id, tx),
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
                    eprintln!("cornermark: could not play {}: {e:?}", file.display());
                }
            }
            Some(history::Opened::Done(dispatch::Outcome::NotAvailableYet(feature))) => {
                eprintln!("cornermark: recent capture: not available yet ({})", feature.name());
            }
            _ => {}
        }
    }

    /// Runs the action `id` names through the features links reach (Swift `perform(id:)`): what
    /// a menu item and a global shortcut do. Actions without an [`url_action::AppAction`] (Quit)
    /// do nothing here.
    pub fn run_action(&mut self, id: ActionId, _tx: &mut Tx) {
        if let Some(action) = url_action::AppAction::make(id, self.timer_seconds()) {
            dispatch::perform(&action, self.features.as_mut());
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
        s.features = Box::new(dispatch::ShellFeatures::new(handle.clone()));
        s.updates.handle = Some(handle);
    });
    app
}

impl Default for Box<dyn dispatch::Features> {
    fn default() -> Self {
        Box::new(dispatch::ShellFeatures::default())
    }
}

impl std::fmt::Debug for dyn dispatch::Features {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Features")
    }
}

fn shell() -> Shell {
    Shell { language_revision: cornermark_l10n::revision(), right_to_left: cornermark_l10n::is_right_to_left(), ..Shell::default() }
}

/// Runs the real app until it quits from its menu panel.
pub fn run() {
    let id = identity::current();
    if !cornermark_platform::claim_instance(id.bundle_id, &[id.url_scheme]) {
        return;
    }
    // Once, before the settings are read: the Swift app's preferences (M1).
    migration::at_launch(id);
    let store = settings::shared(settings::open_for(id));
    // Before anything is built, so every window and menu starts in the right language.
    language::set_at_launch(settings::lock(&store).value().language);
    language::apply_to_rune(&cornermark_l10n::current());
    let shell_store = store.clone();
    let store_for_capture = store.clone();
    // The global shortcuts register as soon as the app runs (Swift `installHotKeys`).
    let (mut app, hot_keys) = hot_keys::install(app(), store.clone());
    if cfg!(windows) {
        // Windows passes a file opened with the app as an argument: this launch's, and a later
        // launch's through the single-instance pipe.
        let files = launch::files(&std::env::args_os().skip(1).collect::<Vec<_>>(), std::env::current_dir().ok().as_deref());
        app = app.on_open_args(launch::on_open_args);
        if !files.is_empty() {
            app.handle().update(move |s, _| launch::open(s, &files));
        }
    }
    let update_huds = hud::Huds::new(app.handle());
    let service = updates::live_service();
    let window_service = service.clone();
    app.handle().update(move |s, _| {
        s.settings = shell_store;
        s.updates.service = service;
        s.updates.ui = std::sync::Arc::new(updates::LiveUi { huds: Some(update_huds) });
    });
    settings::live::install(&mut app, store, hot_keys);
    whats_new::live::install(&mut app, window_service);
    panel::install(&mut app);
    permission::install(&mut app);
    let capture_services = capture::Services::live(std::sync::Arc::new(|| {
        permission::open();
    }));
    let mut card_services = quick_access::Services::live(capture_services.outputs.clone());
    let pin_services = pins::Services::live(capture_services.outputs.clone());
    let isolated = places::is_isolated();
    let mut history_services = history::Services::live(capture_services.outputs.clone(), isolated);
    let editor_outputs = capture_services.outputs.clone();
    let capturer = capture::install(&mut app, store_for_capture.clone(), capture_services);
    let pinned = pins::install(&mut app, capturer.huds(), pin_services);
    let editors = editor::install(&mut app, &capturer, editor_outputs, Some(pinned.clone()));
    let text = text_recognition::TextRecognition::new(text_recognition::Services::live(), capturer.huds());
    // The video editor (V1): History and the cards exist only later, so they arrive through these.
    let late_history: std::sync::Arc<std::sync::OnceLock<history::History>> = std::sync::Arc::default();
    let late_cards: std::sync::Arc<std::sync::OnceLock<quick_access::QuickAccess>> = std::sync::Arc::default();
    let recording_folder = recording::Services::default_folder_for_this_instance();
    let mut video_services =
        video_editor::live_services(capturer.huds(), store_for_capture.clone(), recording_folder, late_history.clone(), late_cards.clone());
    video_services.frame_exported = video_editor::frame_to_capture(capturer.clone(), late_history.clone());
    let video_editors = video_editor::VideoEditors::new(app.handle(), video_services);
    // History's Edit opens the editor, a project the video editor; R6's seams wrap them.
    history_services.seams = std::sync::Arc::new(video_editor::HistorySeams {
        editors: video_editors.clone(),
        others: std::sync::Arc::new(editor::EditPicture { editors: editors.clone() }),
    });
    // Convert to GIF on a card or in History; the GIF is delivered as its own recording (R6).
    let gifs = recording::gif::Gifs::live(&capturer);
    let none: std::sync::Arc<dyn quick_access::Seams> = std::sync::Arc::new(quick_access::NotYet);
    // Every card seam in one struct: Annotate (E1), Pin (C7), Copy Text (C6), Convert to GIF (R6);
    // a recording card's Play, Reveal and Copy go to the rest (R2's `Live`).
    card_services.seams = std::sync::Arc::new(quick_access::CardSeams {
        annotate: Some(std::sync::Arc::new(editor::Annotate { editors, others: none.clone() })),
        pin: Some(std::sync::Arc::new(pins::PinSeam(pinned))),
        recognize_text: Some(std::sync::Arc::new(text_recognition::TextSeam(text.clone()))),
        make_gif: Some(std::sync::Arc::new(recording::gif::CardSeams { gifs: gifs.clone(), others: none })),
        edit_recording: Some(std::sync::Arc::new(video_editor::CardSeam(video_editors.clone()))),
        rest: Some(card_services.seams.clone()),
    });
    history_services.seams = std::sync::Arc::new(recording::gif::HistorySeams { gifs, others: history_services.seams });
    let store_for_recording = store_for_capture.clone();
    let cards = quick_access::install(&mut app, store_for_capture.clone(), &capturer, card_services);
    let _ = late_cards.set(cards.clone());
    text_recognition::install(&mut app, &capturer, text);
    let history = history::location(id)
        .and_then(|root| history::install(&mut app, store_for_capture, &capturer, Some(cards), root, history_services));
    let huds = hud::Huds::new(app.handle());
    let recording_services = recording::Services::live(
        std::sync::Arc::new(|| {
            permission::open();
        }),
        std::sync::Arc::new(move |h| huds.show(h)),
    );
    let recordings = recording::install(&mut app, store_for_recording, recording_services, Some(capturer));
    if let Some(h) = &history {
        let _ = late_history.set(h.clone());
    }
    // After every install that rebuilds the dispatch features (quick_access).
    app.handle().update(move |s, _| {
        if let Some(features) = s.features.shell_features() {
            features.video_editors = Some(video_editors);
        }
    });
    recordings.set_camera(recording::camera::CameraServices::live());
    // A project records the pointer as a track (R7); every recording is noted in the journal while
    // it runs, and what a crash cut off is finished at launch (Swift `recoverRecordings`).
    recordings.set_pointer(recording::pointer_for_this_instance());
    recordings.set_journal(recording::journal::Journal::live(id));
    {
        let (recordings, history) = (recordings.clone(), history.clone());
        std::thread::spawn(move || {
            recordings.recover(&|location| {
                history.as_ref().is_some_and(|h| {
                    h.list(&cornermark_core::capture_store::CaptureFilter::default())
                        .iter()
                        .any(|r| r.video.as_ref().is_some_and(|v| v.path() == location))
                })
            })
        });
    }
    let handle = app.handle();
    match Tray::new(tray::spec(id), move |event| match tray::click(&event) {
        tray::Click::TogglePanel => panel::toggle(),
        tray::Click::Quit => handle.quit(),
        tray::Click::Nothing => {}
    }) {
        Ok(t) => {
            t.set_title(tray::status_title(id, &menu::model::UpdateState::Idle, None));
            *panel::TRAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
            // Windows draws the icon as it is: redraw it when the taskbar turns light or dark.
            cornermark_platform::watch_tray_theme(|light| {
                if let Ok(guard) = panel::TRAY.lock()
                    && let Some(t) = guard.as_ref()
                    && let Err(e) = t.set_icon(tray::icon(light))
                {
                    eprintln!("cornermark: tray icon: {e:?}");
                }
            });
        }
        Err(e) => eprintln!("cornermark: menu bar item unavailable: {e:?}"),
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
    if let Some(history) = &history {
        history::start_maintenance(history);
    }
    app.run();
    drop(menu_language);
    drop(panel::TRAY.lock().unwrap_or_else(|e| e.into_inner()).take());
}
