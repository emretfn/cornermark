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

pub mod output;
pub mod overlay;
pub mod scrolling;
pub mod self_test;
pub mod session;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use cornermark_capture::{CaptureFailure, DisplaySnapshot, FakeScreenSource, ScreenSource, SystemSource, WindowSnapshot};
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{DisplayGeometry, Finish};
use rune::{AppHandle, DisplayTarget, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec};

use crate::Shell;
use crate::dispatch::{Feature, Outcome as Dispatched};
use crate::hud::{Hud, Huds};
use crate::settings::{SharedStore, lock};
use crate::url_action::{CaptureMode, RecordingStyle, RecordingTarget};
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
        let (source, outputs): (Arc<dyn ScreenSource>, Arc<dyn Outputs>) = match isolated {
            Some(root) => {
                let saved = PathBuf::from(root).join("saved");
                let _ = std::fs::create_dir_all(&saved);
                (Arc::new(FakeScreenSource::new(Vec::new())), Arc::new(IsolatedOutputs { saved }))
            }
            None => (Arc::new(SystemSource), Arc::new(LiveOutputs)),
        };
        Services {
            source,
            outputs,
            screen_permission: Arc::new(cornermark_platform::screen_capture_allowed),
            pointer: Arc::new(|| cornermark_platform::pointer_location().map(|(x, y)| Point::new(x, y))),
            ask_permission,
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
    /// Starts a recording the recording overlay chose (R1).
    on_record: Mutex<Option<RecordHook>>,
    me: OnceLock<Weak<Inner>>,
}

/// Hears what the recording overlay chose to record and how.
pub type RecordHook = Arc<dyn Fn(RecordingTarget, RecordingStyle) + Send + Sync>;

/// How long the overlay takes to leave the screen, so a recording's first frames never show it
/// (Swift `settleDelay`).
const SETTLE: std::time::Duration = std::time::Duration::from_millis(120);

/// Hears a capture after [`output::deliver`] handled it: the picture and what was done. Runs on
/// the capture's worker thread.
pub type Delivered = Arc<dyn Fn(&session::CaptureOutput, &output::Delivery) + Send + Sync>;

/// The overlay name of display `id`'s pane: headless scripts select a pane by it.
pub fn pane_name(id: u32) -> &'static str {
    static NAMES: Mutex<Option<HashMap<u32, &'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    names.get_or_insert_with(HashMap::new).entry(id).or_insert_with(|| Box::leak(format!("capture-{id}").into_boxed_str()))
}

fn display_target(id: u32) -> DisplayTarget {
    if cfg!(target_os = "macos") {
        DisplayTarget::Native(rune::NativeDisplayId::MacOS(id))
    } else {
        // Windows displays are named by HMONITOR; the Windows source (W2) maps them.
        DisplayTarget::Primary
    }
}

impl Capturer {
    pub fn new(app: AppHandle<Shell>, settings: SharedStore, services: Services) -> Capturer {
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
            on_record: Mutex::default(),
            me: OnceLock::new(),
        });
        inner.me.set(Arc::downgrade(&inner)).ok();
        Capturer(inner)
    }

    /// Starts a capture in `mode` (Swift `beginCapture`): area, window and scrolling captures open
    /// the overlay, a full-display capture takes the display under the pointer at once. The other
    /// modes arrive with C3 and R1 and report not available.
    pub fn begin(&self, mode: CaptureMode) -> Dispatched {
        // The recording overlay needs a recording controller to hand its choice to (R1).
        let recording = mode == CaptureMode::Recording && self.0.on_record.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if !recording && !matches!(mode, CaptureMode::Area | CaptureMode::Window | CaptureMode::Fullscreen | CaptureMode::Scrolling) {
            return Dispatched::NotAvailableYet(Feature::Capture);
        }
        let inner = &self.0;
        if !(inner.services.screen_permission)() {
            (inner.services.ask_permission)();
            return Dispatched::Done;
        }
        inner.end_session();
        let serial = inner.serial.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.0.clone();
        std::thread::spawn(move || {
            let source = me.services.source.clone();
            let result = source.displays().and_then(|displays| {
                // Swift asks for the windows only when the overlay picks one, and fails without them.
                let windows = match mode {
                    CaptureMode::Window => source.windows()?,
                    // The recording overlay can also pick a window; without the list it still records areas.
                    CaptureMode::Recording => source.windows().unwrap_or_default(),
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
                result => {
                    let app = me.app.clone();
                    app.update(move |_, _| match result {
                        Ok((displays, windows)) if !displays.is_empty() => me.present(serial, displays, windows, mode),
                        Ok(_) => me.failed(serial, CaptureFailure::NoDisplay),
                        Err(e) => me.failed(serial, e),
                    });
                }
            }
        });
        Dispatched::Done
    }

    /// Where the recording overlay sends what it chose (the recording controller).
    pub fn on_record(&self, hook: RecordHook) {
        *self.0.on_record.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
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
        self.session.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.hide_panes();
        self.stop_scrolling();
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
    fn present(&self, serial: u64, displays: Vec<DisplaySnapshot>, windows: Vec<WindowSnapshot>, mode: CaptureMode) {
        if self.serial.load(Ordering::SeqCst) != serial {
            return;
        }
        let cursor = (self.services.pointer)().unwrap_or_else(|| {
            let f = &displays[0].geometry.frame;
            Point::new(f.mid_x(), f.mid_y())
        });
        let key_display = displays.iter().find(|d| d.geometry.frame.contains(cursor)).or(displays.first()).map(|d| d.geometry.id);
        let session = match mode {
            CaptureMode::Window => Session::window(displays.clone(), windows, cursor),
            CaptureMode::Scrolling => Session::scrolling(displays.clone(), cursor),
            CaptureMode::Recording => {
                let remembered = *self.last_selection.lock().unwrap_or_else(|e| e.into_inner());
                Session::recording(displays.clone(), windows, cursor, remembered)
            }
            _ => Session::area(displays.clone(), cursor),
        };
        let shadow = lock(&self.settings).value().window_shadow;
        *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session.with_source(self.services.source.clone(), shadow));
        let shown: Vec<u32> = displays.iter().map(|d| d.geometry.id).collect();
        for display in displays {
            let pane = self.pane(&display.geometry);
            let (geometry, picture) = (display.geometry.clone(), display.image.clone());
            pane.set_display(display_target(geometry.id));
            pane.update(move |p, _| {
                p.display = geometry;
                p.set_backdrop(&picture);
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
        let (session, geometry_for_pane) = (self.session.clone(), geometry.clone());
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
            (spec, Pane::new(geometry_for_pane, session, Some(listener)))
        });
        panes.insert(geometry.id, handle.clone());
        handle
    }

    /// What a pane reports. UI thread.
    fn heard(&self, notice: Notice) {
        match notice {
            Notice::Changed(from) => {
                self.start_scrolling_if_picked();
                for (id, pane) in self.panes.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    if *id != from {
                        pane.update(|p, _| p.revision += 1);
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
        self.hide_panes();
        let page = self.stop_scrolling();
        let Some(mut session) = session else { return };
        let me = self.me();
        if let Finish::Record(target, style) = &finish {
            let (target, style) = (session.recording_target(target), recording_style(*style));
            if let Some(rect) = session.last_selection() {
                *me.last_selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
            }
            let hook = me.on_record.lock().unwrap_or_else(|e| e.into_inner()).clone();
            std::thread::spawn(move || {
                std::thread::sleep(SETTLE);
                if me.serial.load(Ordering::SeqCst) == serial
                    && let Some(hook) = hook
                {
                    hook(target, style);
                }
            });
            return;
        }
        std::thread::spawn(move || {
            let outcome = if finish == Finish::Scrolled { scrolling::outcome(page) } else { session.resolve(&finish) };
            if let Some(rect) = session.last_selection() {
                *me.last_selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
            }
            me.deliver(serial, outcome);
        });
    }

    /// Copies and saves a capture as the settings say, or reports why there is none. Any thread.
    fn deliver(&self, serial: u64, outcome: Outcome) {
        match outcome {
            Outcome::Captured(shot) => {
                let settings = lock(&self.settings).value().clone();
                let done = output::deliver(&shot.image, &settings, self.services.outputs.as_ref());
                if let Some(hud) = done.hud.clone() {
                    self.huds.show(hud);
                }
                let listeners = self.delivered.lock().unwrap_or_else(|e| e.into_inner()).clone();
                for listener in listeners {
                    listener(&shot, &done);
                }
            }
            Outcome::Cancelled => {}
            Outcome::Failed(failure) => self.failed(serial, failure),
        }
    }
}

fn recording_style(style: cornermark_core::selection::RecordingStyle) -> RecordingStyle {
    use cornermark_core::selection::RecordingStyle as Core;
    match style {
        Core::Video => RecordingStyle::Video,
        Core::Editing => RecordingStyle::Editing,
        Core::Gif => RecordingStyle::Gif,
    }
}

/// Adds capture to `app`: links and shortcuts that capture now reach it.
pub fn install(app: &mut rune::App<Shell>, settings: SharedStore, services: Services) -> Capturer {
    let capturer = Capturer::new(app.handle(), settings, services);
    let features = capturer.clone();
    let shell = app.handle();
    app.handle().update(move |s, _| {
        s.features = Box::new(crate::dispatch::ShellFeatures { capture: Some(features), ..crate::dispatch::ShellFeatures::new(shell) })
    });
    capturer
}
