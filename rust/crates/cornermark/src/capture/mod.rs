//! Area, window and full-display capture (C1, C4; Swift `CaptureController` +
//! `AppCoordinator.beginCapture/handleCaptured`).
//!
//! The capture shortcut or `cornermark://capture-area` reaches [`Capturer::begin`] through
//! [`crate::dispatch::ShellFeatures`]. Screen Recording is read without asking; without it the
//! permission window opens. Otherwise the [`ScreenSource`] pictures every display off the UI
//! thread, and one overlay pane per display ([`overlay`]) shows that frozen picture with the
//! selection chrome. Releasing a drag ends the [`session`]: the panes hide, the area is cut from
//! the frozen pictures, and [`output`] copies and saves it as the settings say.
//!
//! Every pane is excluded from capture (Rune's `exclude_from_capture`, i.e. `NSWindowSharingNone`),
//! and the system source also filters this process's windows out of every display capture.

pub mod countdown;
pub mod desktop;
pub mod output;
pub mod overlay;
pub mod record_panel;
pub mod scrolling;
pub mod self_test;
pub mod session;
pub mod toolbar;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use cornermark_capture::{CaptureFailure, DisplaySnapshot, FakeScreenSource, ScreenSource, SystemSource, WindowSnapshot};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{DisplayGeometry, Finish, Flow, Input, Key as MachineKey, MachineConfig, Modifiers, OverlayState};
use rune::{AppHandle, DisplayTarget, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec};

use crate::Shell;
use crate::dispatch::{Feature, Outcome as Dispatched};
use crate::hud::{Hud, Huds};
use crate::settings::{SharedStore, lock};
use crate::url_action::{CaptureMode, RecordingStyle, RecordingTarget};
use countdown::Countdown;
use desktop::{Desktop, EscapeWatch, FakeDesktop, LiveDesktop};
use output::Outputs;
use overlay::{Notice, Pane, SharedSession};
use session::{Outcome, Session};

/// The `NSWindow.Level` of the capture overlay: `.screenSaver`, above the menu bar, the Dock and
/// full-screen apps (Swift `OverlayWindow.level`).
const SCREEN_SAVER_LEVEL: isize = 1000;

/// What a capture reaches outside the app. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    pub source: Arc<dyn ScreenSource>,
    pub outputs: Arc<dyn Outputs>,
    /// Whether Screen Recording is granted, read without asking.
    pub screen_permission: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The pointer in global points, when it can be read.
    pub pointer: Arc<dyn Fn() -> Option<Point> + Send + Sync>,
    /// Explains the missing permission (the permission window). Runs on the UI thread.
    pub ask_permission: Arc<dyn Fn() + Send + Sync>,
    /// Activation, the global Escape watch and the displays at launch (C3).
    pub desktop: Arc<dyn Desktop>,
}

/// The live clipboard, sound, clock and Desktop.
struct LiveOutputs;

impl Outputs for LiveOutputs {
    fn copy_png(&self, png: &[u8]) -> bool {
        rune::clipboard::clipboard_write_formats(rune::ClipboardOffer::new().mime("image/png", png.to_vec())).is_ok()
    }
    fn play_sound(&self) {
        cornermark_platform::play_capture_sound();
    }
    fn now(&self) -> [i32; 6] {
        cornermark_platform::local_now()
    }
    fn default_save_folder(&self) -> PathBuf {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        home.join("Desktop")
    }
}

/// A scripted instance's outputs (Swift's isolated environment): a private clipboard that never
/// reaches the system's, no sound, and `<root>/saved` as the Desktop.
struct IsolatedOutputs {
    saved: PathBuf,
}

impl Outputs for IsolatedOutputs {
    fn copy_png(&self, _png: &[u8]) -> bool {
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        cornermark_platform::local_now()
    }
    fn default_save_folder(&self) -> PathBuf {
        self.saved.clone()
    }
}

impl Services {
    /// The system: ScreenCaptureKit, the clipboard, the Desktop. In a debug build run with
    /// `CORNERMARK_ISOLATED_ROOT` (the verify skill), no display at all, so a capture link fails
    /// instead of picturing the developer's screen (Swift `AppEnvironment.isolated`).
    pub fn live(ask_permission: Arc<dyn Fn() + Send + Sync>) -> Services {
        let isolated = cfg!(debug_assertions).then(|| std::env::var_os(crate::settings::ISOLATED_ROOT)).flatten();
        // A scripted instance never takes the focus or watches keys (Swift `.offscreen`).
        let (source, outputs, desktop): (Arc<dyn ScreenSource>, Arc<dyn Outputs>, Arc<dyn Desktop>) = match isolated {
            Some(root) => {
                let saved = PathBuf::from(root).join("saved");
                let _ = std::fs::create_dir_all(&saved);
                (
                    Arc::new(FakeScreenSource::new(Vec::new())),
                    Arc::new(IsolatedOutputs { saved }),
                    Arc::new(Arc::new(FakeDesktop::default())),
                )
            }
            None => (Arc::new(SystemSource), Arc::new(LiveOutputs), Arc::new(LiveDesktop)),
        };
        Services {
            source,
            outputs,
            screen_permission: Arc::new(cornermark_platform::screen_capture_allowed),
            pointer: Arc::new(|| cornermark_platform::pointer_location().map(|(x, y)| Point::new(x, y))),
            ask_permission,
            desktop,
        }
    }
}

/// Starts and finishes captures. Cheap to clone; every clone is the same capturer.
#[derive(Clone)]
pub struct Capturer(Arc<Inner>);

impl std::fmt::Debug for Capturer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Capturer")
    }
}

struct Inner {
    app: AppHandle<Shell>,
    services: Services,
    settings: SharedStore,
    session: SharedSession,
    /// Bumped whenever a capture starts or ends, so work still in flight for an older one drops
    /// its result (Swift `serial`).
    serial: AtomicU64,
    panes: Mutex<HashMap<u32, OverlayHandle<Pane>>>,
    /// The display whose pane has the keys.
    keys_on: Mutex<Option<u32>>,
    huds: Huds,
    last_selection: Mutex<Option<Rect>>,
    scrolling: scrolling::Scrolling,
    delivered: Mutex<Vec<Delivered>>,
    /// Writes a capture's history entry before it is delivered ([`Capturer::store_with`]).
    store: Mutex<Option<Store>>,
    /// What the capture under way does with its picture instead of delivering it ([`Capturer::begin_with`]).
    completion: Mutex<Option<Completion>>,
    me: OnceLock<Weak<Inner>>,
    /// The timer's countdown overlay, made the first time a timer runs.
    countdown: Mutex<Option<OverlayHandle<Countdown>>>,
    /// Which capture the countdown ticks for (its serial), while it runs.
    ticking: Mutex<Option<u64>>,
    /// The app that was in front when the overlay activated ours.
    previous_app: Mutex<Option<i32>>,
    escape_watch: Mutex<Option<EscapeWatch>>,
    timing: Mutex<Timing>,
    /// Starts a recording the recording overlay chose (R1).
    on_record: Mutex<Option<RecordHook>>,
    /// What the recording panel's toggles, options and help reach (R2).
    panel: record_panel::SharedHooks,
}

/// Hears what the recording overlay chose to record and how (R1).
pub type RecordHook = Arc<dyn Fn(RecordingTarget, RecordingStyle) + Send + Sync>;

/// How fast the timer counts and how long a fresh capture waits for the overlays to leave the
/// screen (Swift `countdownTickInterval`, `settleDelay`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub tick: Duration,
    pub settle: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing { tick: Duration::from_secs(1), settle: Duration::from_millis(120) }
    }
}

/// Takes a capture's picture instead of [`output::deliver`]. Runs on the capture's worker thread.
type Completion = Box<dyn FnOnce(session::CaptureOutput) + Send>;

/// Hears a capture after [`output::deliver`] handled it: the picture and what was done. Runs on
/// the capture's worker thread.
pub type Delivered = Arc<dyn Fn(&session::CaptureOutput, &output::Delivery) + Send + Sync>;

/// Writes a capture's history entry ([`Capturer::store_with`]).
type Store = Arc<dyn Fn(&session::CaptureOutput) -> Option<output::StoredCapture> + Send + Sync>;

/// The overlay name of display `id`'s pane: headless scripts select a pane by it.
pub fn pane_name(id: u32) -> &'static str {
    static NAMES: Mutex<Option<HashMap<u32, &'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    names.get_or_insert_with(HashMap::new).entry(id).or_insert_with(|| Box::leak(format!("capture-{id}").into_boxed_str()))
}

fn display_target(id: u32) -> DisplayTarget {
    // macOS names displays by CGDirectDisplayID, Windows by HMONITOR: the ids the source gave.
    DisplayTarget::Native(cornermark_platform::screen::native_display(id))
}

impl Capturer {
    pub fn new(app: AppHandle<Shell>, settings: SharedStore, services: Services) -> Capturer {
        let panel = Arc::new(Mutex::new(record_panel::Hooks { settings: Some(settings.clone()), ..record_panel::Hooks::default() }));
        let inner = Arc::new(Inner {
            huds: Huds::new(app.clone()),
            app,
            services,
            settings,
            session: Arc::default(),
            serial: AtomicU64::new(0),
            panes: Mutex::default(),
            keys_on: Mutex::default(),
            last_selection: Mutex::default(),
            scrolling: scrolling::Scrolling::default(),
            delivered: Mutex::default(),
            store: Mutex::default(),
            completion: Mutex::default(),
            me: OnceLock::new(),
            on_record: Mutex::default(),
            panel,
            countdown: Mutex::default(),
            ticking: Mutex::default(),
            previous_app: Mutex::default(),
            escape_watch: Mutex::default(),
            timing: Mutex::default(),
        });
        inner.me.set(Arc::downgrade(&inner)).ok();
        Capturer(inner)
    }

    /// Starts a capture in `mode` (Swift `beginCapture` + `CaptureController.run`): area, window,
    /// scrolling and all-in-one captures open the overlay; the timer counts down, then pictures the
    /// display under the pointer; a full-display capture takes that display at once; Capture
    /// Previous Area takes the last area again without an overlay. Recording arrives with R1.
    pub fn begin(&self, mode: CaptureMode) -> Dispatched {
        self.start(mode, None)
    }

    /// Starts a capture in `mode` whose picture goes to `then` instead of being delivered: no
    /// sound, copy, save, card or listener (Swift `beginCapture(_:then:)`, as Capture Text uses it).
    pub fn begin_with(&self, mode: CaptureMode, then: impl FnOnce(session::CaptureOutput) + Send + 'static) -> Dispatched {
        self.start(mode, Some(Box::new(then)))
    }

    fn start(&self, mode: CaptureMode, completion: Option<Completion>) -> Dispatched {
        // The recording overlay needs a recording controller to hand its choice to (R1).
        if mode == CaptureMode::Recording && self.0.on_record.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            return Dispatched::NotAvailableYet(Feature::Capture);
        }
        let inner = &self.0;
        if !(inner.services.screen_permission)() {
            (inner.services.ask_permission)();
            return Dispatched::Done;
        }
        inner.end_session();
        *inner.completion.lock().unwrap_or_else(|e| e.into_inner()) = completion;
        let serial = inner.serial.fetch_add(1, Ordering::SeqCst) + 1;
        let previous = if mode == CaptureMode::PreviousArea { self.last_selection() } else { None };
        let timer_seconds = lock(&inner.settings).value().timer_seconds.clamp(1, 60) as i32;
        let me = self.0.clone();
        std::thread::spawn(move || {
            let source = me.services.source.clone();
            let result = source.displays().and_then(|displays| {
                // Swift asks for the windows only when the overlay picks one, and fails without
                // them; the all-in-one overlay can switch to picking one and just has none then.
                let windows = match mode {
                    CaptureMode::Window => source.windows()?,
                    CaptureMode::AllInOne | CaptureMode::Recording => source.windows().unwrap_or_default(),
                    _ => Vec::new(),
                };
                Ok((displays, windows))
            });
            match result {
                Ok((displays, _)) if mode == CaptureMode::Fullscreen => {
                    if me.serial.load(Ordering::SeqCst) == serial {
                        let pointer = (me.services.pointer)().unwrap_or(Point::new(0.0, 0.0));
                        me.deliver(serial, session::fullscreen(&displays, pointer));
                    }
                }
                Ok((displays, _)) if previous.and_then(|rect| session::previous_area(&rect, &displays)).is_some() => {
                    // Capture Previous Area needs no overlay while any of the area is still on screen.
                    if me.serial.load(Ordering::SeqCst) == serial
                        && let Some(shot) = previous.and_then(|rect| session::previous_area(&rect, &displays))
                    {
                        me.deliver(serial, Outcome::Captured(shot));
                    }
                }
                result => {
                    let app = me.app.clone();
                    app.update(move |_, _| match result {
                        Ok((displays, windows)) if !displays.is_empty() => me.present(serial, displays, windows, mode, timer_seconds),
                        Ok(_) => me.failed(serial, CaptureFailure::NoDisplay),
                        Err(e) => me.failed(serial, e),
                    });
                }
            }
        });
        Dispatched::Done
    }

    /// Makes the overlay panes of the connected displays now, hidden, so the first capture shows
    /// at once (Swift keeps its windows ready the same way).
    pub fn prewarm(&self) {
        for display in self.0.services.desktop.displays() {
            self.0.pane(&display);
        }
    }

    /// The displays whose overlay pane exists.
    pub fn pane_displays(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.0.panes.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// The seconds the timer still counts, while it runs.
    pub fn countdown(&self) -> Option<i32> {
        self.0.session.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Session::countdown)
    }

    /// Changes how fast the timer counts and how long a fresh capture waits (tests).
    pub fn set_timing(&self, timing: Timing) {
        *self.0.timing.lock().unwrap_or_else(|e| e.into_inner()) = timing;
    }

    /// Where the recording overlay sends what it chose (the recording controller, R1).
    pub fn on_record(&self, hook: RecordHook) {
        *self.0.on_record.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    /// What the recording panel's source toggles show and do (the recording controller's
    /// [`crate::recording::sources`]).
    pub fn set_recording_sources(
        &self,
        sources: Arc<dyn Fn() -> record_panel::RecordingSources + Send + Sync>,
        toggle: Arc<dyn Fn(record_panel::RecordingSource) + Send + Sync>,
    ) {
        let mut hooks = self.0.panel.lock().unwrap_or_else(|e| e.into_inner());
        hooks.sources = sources;
        hooks.toggle = toggle;
    }

    /// What the recording panel's help button opens (Swift `RecordingHelpWindow`, R7).
    pub fn set_recording_help(&self, help: Arc<dyn Fn() + Send + Sync>) {
        self.0.panel.lock().unwrap_or_else(|e| e.into_inner()).help = help;
    }

    /// Gives the keyboard back to the overlay pane that last had it, after a window above it (the
    /// recording help) closes. Any thread.
    pub fn return_keys(&self) {
        let id = *self.0.keys_on.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = id
            && let Some(pane) = self.0.panes.lock().unwrap_or_else(|e| e.into_inner()).get(&id)
        {
            pane.request_keys();
        }
    }

    /// Draws the open overlay again, after something it shows changed outside it (a permission
    /// answer reaching the recording panel; Swift `refreshOverlay`). Any thread.
    pub fn refresh_overlay(&self) {
        for pane in self.0.panes.lock().unwrap_or_else(|e| e.into_inner()).values() {
            pane.update(|p, _| p.revision += 1);
        }
    }

    /// Closes an open overlay as Escape would.
    pub fn cancel(&self) {
        self.0.end_session();
    }

    /// Whether the overlay is open.
    pub fn is_open(&self) -> bool {
        self.0.session.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// The area captured last (Capture Previous Area, C3).
    pub fn last_selection(&self) -> Option<Rect> {
        *self.0.last_selection.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The HUD's last message.
    pub fn last_hud(&self) -> Option<Hud> {
        self.0.huds.last()
    }

    /// Calls `f` after each capture is delivered, in the order added: the Quick Access card (C2),
    /// and later the history entry (C8) and the editor (E1).
    pub fn on_delivered(&self, f: impl Fn(&session::CaptureOutput, &output::Delivery) + Send + Sync + 'static) {
        self.0.delivered.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::new(f));
    }

    /// Writes each capture's history entry before it is copied, saved or shown (Swift
    /// `handleCaptured`): `store` answers the entry, or `None` when it could not be written (it
    /// shows why), and then the capture goes no further.
    pub fn store_with(&self, store: impl Fn(&session::CaptureOutput) -> Option<output::StoredCapture> + Send + Sync + 'static) {
        *self.0.store.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(store));
    }

    /// Copies and saves a picture made elsewhere (a video frame exported from the video editor)
    /// as the settings say, and hands it to the delivery listeners, as a capture is (Swift
    /// `handleCaptured`). Any thread.
    pub fn deliver_picture(&self, shot: session::CaptureOutput) {
        self.0.deliver_capture(&shot);
    }

    /// Hands a saved recording to the delivery listeners, as a capture is after [`output::deliver`]
    /// (Swift `recordingFinished`): its first frame is the picture, and the card shows when the
    /// Recording settings ask for it. Returns the HUD to show when no card is wanted. Any thread.
    pub fn deliver_recording(&self, saved: &crate::recording::Saved) -> Option<Hud> {
        let show_card = lock(&self.0.settings).value().recording.show_quick_access;
        let format = match saved.style {
            RecordingStyle::Video => crate::quick_access::model::RecordingFormat::Video,
            RecordingStyle::Editing => crate::quick_access::model::RecordingFormat::Project,
            RecordingStyle::Gif => crate::quick_access::model::RecordingFormat::Gif,
        };
        let shot = session::CaptureOutput { image: saved.poster(), kind: saved.kind, point_scale: saved.point_scale() };
        let done = output::Delivery {
            show_card,
            hud: (!show_card).then(|| Hud::done(&cornermark_l10n::tr_args("Saved {name}", &[("name", saved.name().into())]))),
            recording: Some(output::DeliveredRecording {
                path: saved.path.clone(),
                format,
                duration: std::time::Duration::from_secs_f64(saved.duration.max(0.0)),
                kind: saved.kind,
            }),
            ..output::Delivery::default()
        };
        eprintln!("cornermark: recording listed file={} card={show_card}", saved.name());
        let listeners = self.0.delivered.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for listener in listeners {
            listener(&shot, &done);
        }
        done.hud
    }

    /// The app's HUD, shared with whatever else confirms things.
    pub fn huds(&self) -> Huds {
        self.0.huds.clone()
    }

    /// The overlay windows' numbers (macOS `CGWindowID`s), for filters that must leave them out.
    pub fn overlay_window_numbers(&self) -> Vec<u32> {
        self.0.panes.lock().unwrap_or_else(|e| e.into_inner()).values().filter_map(OverlayHandle::window_number).collect()
    }
}

impl Inner {
    fn me(&self) -> Arc<Inner> {
        self.me.get().and_then(Weak::upgrade).expect("the capturer outlives its panes")
    }

    /// Ends whatever capture is open, as cancelled.
    fn end_session(&self) {
        self.serial.fetch_add(1, Ordering::SeqCst);
        let open = self.session.lock().unwrap_or_else(|e| e.into_inner()).take().is_some();
        self.tear_down();
        self.stop_scrolling();
        if open {
            self.give_focus_back();
        }
    }
    /// Everything the overlay put up goes (Swift `tearDown`).
    fn tear_down(&self) {
        self.hide_panes();
        self.ticking.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(countdown) = self.countdown.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            countdown.release_keys();
            countdown.hide();
        }
        self.escape_watch.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// A cancelled capture gives the focus back to the app that had it (Swift `previousApp?.activate()`).
    fn give_focus_back(&self) {
        if let Some(app) = self.previous_app.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.services.desktop.reactivate(app);
        }
    }

    /// Feeds `input` to the open session as a pane would (the countdown, the Escape watch).
    fn send(&self, input: Input) {
        let finish = {
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_mut() else { return };
            session.send(input)
        };
        match finish {
            Some(finish) => self.finished(finish),
            None => self.heard(Notice::Changed(0)),
        }
    }

    fn hide_panes(&self) {
        for pane in self.panes.lock().unwrap_or_else(|e| e.into_inner()).values() {
            pane.release_keys();
            pane.hide();
        }
        *self.keys_on.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn failed(&self, serial: u64, failure: CaptureFailure) {
        if self.serial.load(Ordering::SeqCst) != serial {
            return;
        }
        if failure == CaptureFailure::PermissionDenied {
            (self.services.ask_permission)();
        } else {
            eprintln!("cornermark: capture failed: {failure}");
            self.huds.show(Hud::warning(&cornermark_l10n::tr("Capture failed")));
        }
    }

    /// Shows the frozen displays with the selection chrome (Swift `present`). UI thread.
    fn present(&self, serial: u64, displays: Vec<DisplaySnapshot>, windows: Vec<WindowSnapshot>, mode: CaptureMode, timer_seconds: i32) {
        if self.serial.load(Ordering::SeqCst) != serial {
            return;
        }
        let cursor = (self.services.pointer)().unwrap_or_else(|| {
            let f = &displays[0].geometry.frame;
            Point::new(f.mid_x(), f.mid_y())
        });
        // A non-activating panel only takes the keys in an active app, and a shortcut does not
        // activate the app (Swift `NSApp.activate()`).
        *self.previous_app.lock().unwrap_or_else(|e| e.into_inner()) = self.services.desktop.activate();
        let weak = Arc::downgrade(&self.me());
        let app = self.app.clone();
        let watch = self.services.desktop.watch_escape(Arc::new(move || {
            let weak = weak.clone();
            app.update(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    inner.send(Input::KeyDown(MachineKey::Escape, Modifiers::NONE));
                }
            });
        }));
        *self.escape_watch.lock().unwrap_or_else(|e| e.into_inner()) = watch;
        let geometry: Vec<DisplayGeometry> = displays.iter().map(|d| d.geometry.clone()).collect();
        let session = match mode {
            CaptureMode::Window => Session::window(displays.clone(), windows, cursor),
            CaptureMode::Scrolling => Session::scrolling(displays.clone(), cursor),
            CaptureMode::AllInOne => {
                let config = MachineConfig { timer_seconds, windows, ..MachineConfig::new(Flow::Adjustable, geometry) };
                Session::new(displays.clone(), config, cursor)
            }
            CaptureMode::Timed { seconds } => {
                let flow = Flow::TimedFullscreen { seconds: seconds.clamp(1, 60) as i32 };
                Session::new(displays.clone(), MachineConfig { timer_seconds, ..MachineConfig::new(flow, geometry) }, cursor)
            }
            CaptureMode::Recording => {
                let remembered = *self.last_selection.lock().unwrap_or_else(|e| e.into_inner());
                Session::recording(displays.clone(), windows, cursor, remembered)
            }
            _ => Session::area(displays.clone(), cursor),
        };
        let shadow = lock(&self.settings).value().window_shadow;
        let session = session.with_source(self.services.source.clone(), shadow);
        let counting = session.countdown().is_some();
        let ended = match &session.machine().state {
            OverlayState::Finished(finish) => Some(finish.clone()),
            _ => None,
        };
        *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
        if let Some(finish) = ended {
            // A timer with the pointer on no display ends at once (the machine cancels it).
            self.finished(finish);
            return;
        }
        if counting {
            // The timer shows no overlay over the displays, only the countdown.
            self.enter_countdown(serial);
            return;
        }
        let key_display = displays.iter().find(|d| d.geometry.frame.contains(cursor)).or(displays.first()).map(|d| d.geometry.id);
        let shown: Vec<u32> = displays.iter().map(|d| d.geometry.id).collect();
        for display in displays {
            let pane = self.pane(&display.geometry);
            let (geometry, picture) = (display.geometry.clone(), display.image.clone());
            pane.set_display(display_target(geometry.id));
            pane.update(move |p, _| {
                p.display = geometry;
                p.set_backdrop(&picture);
                p.sync_fields();
                p.revision += 1;
            });
            pane.show();
        }
        let panes = self.panes.lock().unwrap_or_else(|e| e.into_inner());
        for (id, pane) in panes.iter() {
            if !shown.contains(id) {
                pane.hide();
            }
        }
        if let Some(id) = key_display
            && let Some(pane) = panes.get(&id)
        {
            pane.request_keys();
            *self.keys_on.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
        }
    }

    /// Display `geometry.id`'s pane, made the first time that display is captured. It stays,
    /// hidden, for the next capture.
    fn pane(&self, geometry: &DisplayGeometry) -> OverlayHandle<Pane> {
        let mut panes = self.panes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pane) = panes.get(&geometry.id) {
            return pane.clone();
        }
        let weak = Arc::downgrade(&self.me());
        let listener: overlay::Listener = Arc::new(move |notice| {
            if let Some(inner) = weak.upgrade() {
                inner.heard(notice);
            }
        });
        let (session, geometry_for_pane, hooks) = (self.session.clone(), geometry.clone(), self.panel.clone());
        let size = (geometry.frame.width() as f32, geometry.frame.height() as f32);
        let target = display_target(geometry.id);
        let name = pane_name(geometry.id);
        let handle = self.app.overlay(move || {
            let spec = OverlaySpec::new(name, size, overlay::view)
                .options(OverlayOptions {
                    display: target,
                    placement: Some(OverlayPlacement::FullScreen),
                    level: OverlayLevel::AboveOverlays,
                    // The whole pane is one hit region: it takes the pointer everywhere on its display.
                    input: OverlayInput::Regions,
                    // Keys without activating the app, so the app in front keeps its focus.
                    keys: KeyPolicy::OnDemand,
                    // Never part of a screenshot or a screen recording.
                    exclude_from_capture: true,
                    prewarm: true,
                    ..Default::default()
                })
                .macos_level(SCREEN_SAVER_LEVEL)
                .modifier_keys()
                .on_key(overlay::on_key)
                .srgb_blend(true);
            let mut pane = Pane::new(geometry_for_pane, session, Some(listener));
            pane.panel = hooks;
            (spec, pane)
        });
        panes.insert(geometry.id, handle.clone());
        handle
    }

    /// What a pane reports. UI thread.
    fn heard(&self, notice: Notice) {
        match notice {
            Notice::Changed(from) => {
                self.start_scrolling_if_picked();
                let countdown = self.session.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Session::countdown);
                if let Some(remaining) = countdown {
                    let serial = self.serial.load(Ordering::SeqCst);
                    if *self.ticking.lock().unwrap_or_else(|e| e.into_inner()) != Some(serial) {
                        // The toolbar's Timer, or Capture in Timer mode, started the countdown.
                        self.enter_countdown(serial);
                    } else if let Some(c) = self.countdown.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                        c.update(move |c, _| c.remaining = remaining);
                    }
                    return;
                }
                for (id, pane) in self.panes.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    if *id != from {
                        pane.update(|p, _| {
                            p.sync_fields();
                            p.revision += 1;
                        });
                    }
                }
            }
            Notice::PointerOn(id) => {
                let mut keys_on = self.keys_on.lock().unwrap_or_else(|e| e.into_inner());
                if *keys_on != Some(id)
                    && let Some(pane) = self.panes.lock().unwrap_or_else(|e| e.into_inner()).get(&id)
                {
                    pane.request_keys();
                    *keys_on = Some(id);
                }
            }
            Notice::Finished(finish) => self.finished(finish),
        }
    }

    /// The machine ended: the panes go, and the result is made and delivered off the UI thread.
    fn finished(&self, finish: Finish) {
        let session = self.session.lock().unwrap_or_else(|e| e.into_inner()).take();
        let serial = self.serial.fetch_add(1, Ordering::SeqCst) + 1;
        self.tear_down();
        let page = self.stop_scrolling();
        if finish == Finish::Cancelled {
            self.give_focus_back();
        } else {
            self.previous_app.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        let Some(mut session) = session else { return };
        let me = self.me();
        if let Finish::Record(target, style) = &finish {
            let (target, style) = (session.recording_target(target), recording_style(*style));
            if let Some(rect) = session.last_selection() {
                *me.last_selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
            }
            let hook = me.on_record.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let settle = me.timing.lock().unwrap_or_else(|e| e.into_inner()).settle;
            // The overlay leaves the screen first, so the recording's first frames never show it.
            std::thread::spawn(move || {
                std::thread::sleep(settle);
                if me.serial.load(Ordering::SeqCst) == serial
                    && let Some(hook) = hook
                {
                    hook(target, style);
                }
            });
            return;
        }
        // A timed capture pictures the screen afresh once the countdown has left it.
        let fresh = matches!(finish, Finish::Capture(_, CaptureKind::Timed));
        let settle = self.timing.lock().unwrap_or_else(|e| e.into_inner()).settle;
        std::thread::spawn(move || {
            if fresh {
                std::thread::sleep(settle);
            }
            let outcome = if finish == Finish::Scrolled {
                scrolling::outcome(page)
            } else {
                session.resolve_with(&finish, me.services.source.as_ref())
            };
            if let Some(rect) = session.last_selection() {
                *me.last_selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
            }
            me.deliver(serial, outcome);
        });
    }

    /// Writes the history entry, then copies and saves as the settings say and tells the
    /// listeners, in Swift `handleCaptured`'s order. Stops when the entry cannot be written.
    fn deliver_capture(&self, shot: &session::CaptureOutput) {
        let store = self.store.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let stored = match store {
            Some(store) => match store(shot) {
                Some(stored) => Some(stored),
                None => return,
            },
            None => None,
        };
        let settings = lock(&self.settings).value().clone();
        let done = output::Delivery { stored, ..output::deliver(&shot.image, &settings, self.services.outputs.as_ref()) };
        if let Some(hud) = done.hud.clone() {
            self.huds.show(hud);
        }
        let listeners = self.delivered.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for listener in listeners {
            listener(shot, &done);
        }
    }

    /// Copies and saves a capture as the settings say, or reports why there is none. Any thread.
    fn deliver(&self, serial: u64, outcome: Outcome) {
        match outcome {
            Outcome::Captured(shot) => {
                if let Some(then) = self.completion.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    then(shot);
                    return;
                }
                self.deliver_capture(&shot);
            }
            Outcome::Cancelled => {}
            Outcome::Failed(failure) => self.failed(serial, failure),
        }
    }

    /// The overlays leave and the countdown shows in the middle of the pointer's display; it ticks
    /// once a second until the capture (Swift `enterCountdown`). UI thread.
    fn enter_countdown(&self, serial: u64) {
        self.hide_panes();
        let (display, remaining) = {
            let guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_ref() else { return };
            let m = session.machine();
            let display = m.display(m.cursor).unwrap_or_else(|| m.config.displays[0].clone());
            (display, session.countdown().unwrap_or(0))
        };
        *self.ticking.lock().unwrap_or_else(|e| e.into_inner()) = Some(serial);
        let overlay = self.countdown_overlay();
        let [x, y, w, h] = countdown::placement((display.frame.width(), display.frame.height()));
        overlay.set_display(display_target(display.id));
        overlay.set_placement(Some(OverlayPlacement::Rect { x, y, width: w, height: h }));
        overlay.update(move |c, _| c.remaining = remaining);
        overlay.show();
        overlay.request_keys();
        let tick = self.timing.lock().unwrap_or_else(|e| e.into_inner()).tick;
        let me = self.me();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(tick);
                if *me.ticking.lock().unwrap_or_else(|e| e.into_inner()) != Some(serial) {
                    return;
                }
                let inner = me.clone();
                me.app.update(move |_, _| {
                    if *inner.ticking.lock().unwrap_or_else(|e| e.into_inner()) == Some(serial) {
                        inner.send(Input::Tick);
                    }
                });
            }
        });
    }

    fn countdown_overlay(&self) -> OverlayHandle<Countdown> {
        let mut guard = self.countdown.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = guard.as_ref() {
            return c.clone();
        }
        let weak = Arc::downgrade(&self.me());
        let on_escape: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.send(Input::KeyDown(MachineKey::Escape, Modifiers::NONE));
            }
        });
        let handle = self.app.overlay(move || {
            let spec = OverlaySpec::new(COUNTDOWN, (countdown::SIZE, countdown::SIZE), countdown::view)
                .options(OverlayOptions {
                    display: DisplayTarget::UnderPointer,
                    placement: Some(OverlayPlacement::Rect { x: 0.0, y: 0.0, width: countdown::SIZE, height: countdown::SIZE }),
                    level: OverlayLevel::AboveOverlays,
                    input: OverlayInput::None,
                    keys: KeyPolicy::OnDemand,
                    exclude_from_capture: true,
                    ..Default::default()
                })
                .macos_level(SCREEN_SAVER_LEVEL)
                .on_key(countdown::on_key)
                .srgb_blend(true);
            (spec, Countdown { remaining: 0, on_escape: Some(on_escape) })
        });
        *guard = Some(handle.clone());
        handle
    }
}

/// The countdown overlay's name: headless scripts select it by it.
pub const COUNTDOWN: &str = "capture-countdown";

fn recording_style(style: cornermark_core::selection::RecordingStyle) -> RecordingStyle {
    use cornermark_core::selection::RecordingStyle as Core;
    match style {
        Core::Video => RecordingStyle::Video,
        Core::Editing => RecordingStyle::Editing,
        Core::Gif => RecordingStyle::Gif,
    }
}

/// Adds capture to `app`: links and shortcuts that capture now reach it. The overlay panes are
/// made as soon as the app runs, so the first shortcut shows them without building them.
pub fn install(app: &mut rune::App<Shell>, settings: SharedStore, services: Services) -> Capturer {
    let capturer = Capturer::new(app.handle(), settings, services);
    let features = capturer.clone();
    let shell = app.handle();
    let prewarm = capturer.clone();
    app.handle().update(move |s, _| {
        s.features = Box::new(crate::dispatch::ShellFeatures { capture: Some(features), ..crate::dispatch::ShellFeatures::new(shell) });
        prewarm.prewarm();
    });
    capturer
}
