//! Quick Access (C2; Swift `QuickAccessManager`, `AppCoordinator.cardAction`): after a capture
//! whose settings ask for it, a card with the picture appears in the chosen corner of the
//! pointer's display, newest in the corner, older ones stacked away from it.
//!
//! A card never takes focus. Its buttons show on hover: Copy and Save run here; Annotate (the
//! editor), Pin and Copy Text go through [`CardActions`], which the app connects at launch. A card drags out as a PNG file, slides away under a
//! two-finger swipe toward its screen edge, and closes on its own once its countdown, paused
//! while it is hovered, dragged or hidden, runs out. Restore Last Overlay brings the last closed
//! card back; Hide Overlays hides and shows them all.
//!
//! [`model`] is the windowless logic (Swift's layout and lifecycle, checked against the Swift
//! golden fixtures); [`card`] is one card's overlay.

pub mod card;
pub mod model;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;
use cornermark_design::motion;
use cornermark_l10n::{tr, tr_args};
use rune::{
    AppHandle, DisplayTarget, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, Pixels,
};

use crate::Shell;
use crate::capture::Capturer;
use crate::capture::output::{self, Outputs};
use crate::dispatch::{Feature, Outcome};
use crate::hud::{Hud, Huds};
use crate::settings::{SaveFormat, ScreenCorner, SharedStore, Size3, lock};
use card::{CardEvent, CardPane};
use model::{Card, CardAction, Stack, Swipe, SwipeStep, layout};

/// How often a card's countdown is checked (Swift's 0.25 s timer).
const TICK: Duration = Duration::from_millis(250);

/// The display the cards go on: the pointer's.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Which display, for the overlays.
    pub target: DisplayTarget,
    /// Its size in points.
    pub size: (f64, f64),
    /// The part not covered by the menu bar, the Dock or the taskbar, in the display's own
    /// points from its bottom-left (y up, as Swift's `visibleFrame` minus the display's origin).
    pub visible: Rect,
}

/// Where a display sits on the desktop, in the units the system counts the whole desktop in
/// (macOS points from the primary display's top-left, y down; Windows pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desk {
    /// x, y, width, height.
    pub bounds: [f64; 4],
    /// Desktop units in one of the display's points: 1 on macOS, the display's scale on Windows.
    pub per_point: f64,
}

/// A card action another part of the app runs, given what it acts on.
pub type Action<T> = Arc<dyn Fn(&T) -> Outcome + Send + Sync>;

/// What a card's buttons reach outside Quick Access, one handler per action (Swift
/// `AppCoordinator.cardAction`). [`CardActions::live`] plays, reveals and copies recordings; the
/// app connects the rest (the editor, pins, text recognition, GIFs, the video editor) at launch.
#[derive(Clone)]
pub struct CardActions {
    /// Opens the picture in the editor (Swift: the card closes, the editor opens).
    pub annotate: Action<Card>,
    /// Pins the picture to the screen (Swift: a pin opens, the card closes).
    pub pin: Action<Card>,
    /// Recognizes the picture's text and copies it (Swift `runOCR`).
    pub recognize_text: Action<Card>,
    /// Opens a recording in the app that plays it (Swift `play`).
    pub play: Action<Path>,
    /// Shows a recording in Finder or Explorer (Swift `reveal`).
    pub reveal: Action<Path>,
    /// Puts a recording's file on the clipboard (Swift `ImageOutput.copy(file:)`).
    pub copy_file: Action<Path>,
    /// Makes a GIF beside a finished video (Swift `makeGif`).
    pub make_gif: Action<output::DeliveredRecording>,
    /// Opens a project recording in the video editor (Swift `openVideoEditor`).
    pub edit_recording: Action<Path>,
}

fn unavailable<T: ?Sized>(feature: Feature) -> Action<T> {
    Arc::new(move |_: &T| Outcome::Unavailable(feature))
}

impl CardActions {
    /// No part connected: each action answers [`Outcome::Unavailable`] and the card stays open.
    /// A test connects the actions it checks.
    pub fn unconnected() -> CardActions {
        CardActions {
            annotate: unavailable(Feature::ImageEditor),
            pin: unavailable(Feature::Pins),
            recognize_text: unavailable(Feature::TextRecognition),
            play: unavailable(Feature::Recording),
            reveal: unavailable(Feature::Recording),
            copy_file: unavailable(Feature::Recording),
            make_gif: unavailable(Feature::Recording),
            edit_recording: unavailable(Feature::VideoEditor),
        }
    }

    /// The system plays, reveals and copies a recording's file; the rest is unconnected.
    pub fn live() -> CardActions {
        CardActions {
            play: Arc::new(|file: &Path| {
                if let Err(e) = rune::open_path(file) {
                    crate::log::error(&format!("play failed: {e:?}"));
                }
                Outcome::Done
            }),
            reveal: Arc::new(|file: &Path| {
                if let Err(e) = rune::reveal_path(file) {
                    crate::log::error(&format!("reveal failed: {e:?}"));
                }
                Outcome::Done
            }),
            copy_file: Arc::new(|file: &Path| {
                let offer = rune::ClipboardOffer::new().mime("text/uri-list", file_url(file));
                if let Err(e) = rune::clipboard::clipboard_write_formats(offer) {
                    crate::log::error(&format!("copy failed: {e:?}"));
                }
                Outcome::Done
            }),
            ..CardActions::unconnected()
        }
    }
}

/// `file:///…` with everything outside the URL path characters percent-encoded.
pub fn file_url(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if raw.starts_with('/') { "file://" } else { "file:///" });
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What the cards reach outside the app. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    /// The clipboard, the clock and the save folder (the capture's outputs).
    pub outputs: Arc<dyn Outputs>,
    /// Seconds on a steady clock.
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// The pointer's display, when there is one.
    pub screen: Arc<dyn Fn() -> Option<Screen> + Send + Sync>,
    /// Where dragged files are written (Swift `dragDirectory`).
    pub drag_folder: PathBuf,
    pub actions: CardActions,
    /// Whether the countdown runs by itself every 0.25 s. Tests turn it off and call
    /// [`QuickAccess::tick`].
    pub timer: bool,
}

impl Services {
    /// The system's display and clock, `outputs` (the capture's), and the temporary folder's
    /// `CornermarkDrag` (`CornermarkDevDrag` for the dev build). In an isolated instance,
    /// `<root>/drag`.
    pub fn live(outputs: Arc<dyn Outputs>) -> Services {
        let drag_folder = drag_folder();
        let start = Instant::now();
        Services {
            outputs,
            clock: Arc::new(move || start.elapsed().as_secs_f64()),
            screen: Arc::new(live_screen),
            drag_folder,
            actions: CardActions::live(),
            timer: true,
        }
    }
}

/// The display under the pointer (else the primary one) and its visible part, from Rune's
/// displays.
pub fn live_screen() -> Option<Screen> {
    let displays = rune::displays();
    let primary = displays.iter().find(|d| d.primary).or(displays.first())?;
    // Rune's native bounds: macOS points y down (AppKit's pointer is y up from the primary
    // display's bottom), Windows desktop pixels.
    let pointer = cornermark_platform::pointer_pixels()
        .or_else(|| cornermark_platform::pointer_location().map(|(x, y)| (x, primary.native_bounds()[3] - y)));
    let display = pointer
        .and_then(|(x, y)| {
            displays.iter().find(|d| {
                let b = d.native_bounds();
                x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]
            })
        })
        .unwrap_or(primary);
    Some(screen_of(display).0)
}

/// Every display, with where it sits on the desktop.
pub fn live_displays() -> Vec<(Screen, Desk)> {
    rune::displays().iter().map(screen_of).collect()
}

fn screen_of(display: &rune::Display) -> (Screen, Desk) {
    let scale = display.scale.max(0.1);
    let (w, h) = (f64::from(display.size.0) / scale, f64::from(display.size.1) / scale);
    let ((wx, wy), (ww, wh)) = display.work_area();
    let left = f64::from(wx - display.position.0) / scale;
    let top = f64::from(wy - display.position.1) / scale;
    let (vw, vh) = (f64::from(ww) / scale, f64::from(wh) / scale);
    let target = match (display.native_id(), &display.id) {
        (Some(native), _) => DisplayTarget::Native(native),
        (None, Some(id)) => DisplayTarget::Id(id.clone()),
        (None, None) => DisplayTarget::Primary,
    };
    let bounds = display.native_bounds();
    let desk = Desk { bounds, per_point: if w > 0.0 { bounds[2] / w } else { 1.0 } };
    (Screen { target, size: (w, h), visible: Rect::new(left, h - top - vh, vw, vh) }, desk)
}

/// The overlay name of card slot `n`: headless scripts select a card by it (`quick-access-0`
/// holds the first card shown).
pub fn slot_name(n: usize) -> &'static str {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    while names.len() <= n {
        let next = names.len();
        names.push(Box::leak(format!("quick-access-{next}").into_boxed_str()));
    }
    names[n]
}

/// One card overlay, kept and reused once its card closes.
struct Slot {
    handle: OverlayHandle<CardPane>,
    card: Option<u64>,
    shown: bool,
    /// Where the card sits, in the display's points from its top-left, shadow margin excluded.
    rect: Option<[f64; 4]>,
    /// Set while the overlay slides away after its card closed; it takes no new card until then.
    leaving: Arc<AtomicBool>,
    /// How far a swipe has the card from `rect` (signed, x); a swiped card leaves from there.
    swiped: f64,
}

/// The settings that move or resize cards.
type Look = (ScreenCorner, Size3, Option<f64>);

/// The Quick Access cards. Cheap to clone; every clone is the same stack.
#[derive(Clone)]
pub struct QuickAccess(Arc<Inner>);

impl std::fmt::Debug for QuickAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QuickAccess")
    }
}

struct Inner {
    app: AppHandle<Shell>,
    settings: SharedStore,
    services: Services,
    huds: Huds,
    stack: Mutex<Stack>,
    slots: Mutex<Vec<Slot>>,
    swipes: Mutex<HashMap<u64, Swipe>>,
    /// Whether scrolling is natural (the system's setting in the live app; on in tests).
    natural_scrolling: Mutex<fn() -> bool>,
    /// Whether the system asks for reduced motion; then a closing card only fades.
    reduced_motion: Mutex<fn() -> bool>,
    /// Each card's PNG, made once, for Copy and the dragged file.
    pngs: Mutex<HashMap<u64, Arc<OnceLock<Vec<u8>>>>>,
    timer_running: AtomicBool,
    seen: Mutex<Option<Look>>,
    me: OnceLock<Weak<Inner>>,
}

impl QuickAccess {
    /// Where the natural-scrolling setting is read (the live app: the system's).
    pub fn read_natural_scrolling(&self, read: fn() -> bool) {
        *self.0.natural_scrolling.lock().unwrap_or_else(|e| e.into_inner()) = read;
    }

    /// How the stack reads the system's Reduce Motion setting.
    pub fn read_reduced_motion(&self, read: fn() -> bool) {
        *self.0.reduced_motion.lock().unwrap_or_else(|e| e.into_inner()) = read;
    }

    pub fn new(app: AppHandle<Shell>, settings: SharedStore, huds: Huds, services: Services) -> QuickAccess {
        let inner = Arc::new(Inner {
            app,
            settings,
            services,
            huds,
            stack: Mutex::default(),
            slots: Mutex::default(),
            swipes: Mutex::default(),
            natural_scrolling: Mutex::new(|| true),
            // Until the app reads the system: no slide (tests run no overlays).
            reduced_motion: Mutex::new(|| true),
            pngs: Mutex::default(),
            timer_running: AtomicBool::new(false),
            seen: Mutex::default(),
            me: OnceLock::new(),
        });
        inner.me.set(Arc::downgrade(&inner)).ok();
        *inner.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(inner.look());
        // Every card redraws in a new language.
        let weak = Arc::downgrade(&inner);
        cornermark_l10n::on_change(move |_| {
            if let Some(inner) = weak.upgrade() {
                for slot in inner.slots.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    slot.handle.update(|p, _| p.revision += 1);
                }
            }
        })
        .forever();
        QuickAccess(inner)
    }

    /// Shows a card for a new capture (Swift `add(record:image:)`). Any thread: the thumbnail is
    /// made on the calling one. Returns the card's id.
    pub fn add(&self, image: Bitmap, point_scale: f64) -> u64 {
        self.add_stored(image, point_scale, None)
    }

    /// [`QuickAccess::add`] for a capture History listed: the card keeps its entry.
    pub fn add_stored(&self, image: Bitmap, point_scale: f64, stored: Option<output::StoredCapture>) -> u64 {
        let inner = &self.0;
        let thumbnail = model::thumbnail(&image, model::THUMBNAIL_PIXELS);
        let created = inner.services.outputs.now();
        let auto_close = inner.look().2;
        let now = (inner.services.clock)();
        let id = {
            let mut stack = inner.stack();
            let id = stack.add(image, thumbnail, point_scale, created, auto_close, now);
            if let Some(stored) = stored {
                stack.attach_stored(id, stored);
            }
            inner.start_timer();
            id
        };
        inner.prepare_png(id);
        inner.place(Some(id));
        id
    }

    /// Shows a card for a saved recording: its first frame, and the recording's actions (Swift
    /// `add(record:image:)` for a recording). Any thread.
    pub fn add_recording(&self, poster: Bitmap, point_scale: f64, recording: output::DeliveredRecording) -> u64 {
        let inner = &self.0;
        let thumbnail = model::thumbnail(&poster, model::THUMBNAIL_PIXELS);
        let created = inner.services.outputs.now();
        let auto_close = inner.look().2;
        let now = (inner.services.clock)();
        let id = {
            let mut stack = inner.stack();
            let id = stack.add(poster, thumbnail, point_scale, created, auto_close, now);
            stack.attach_recording(id, recording);
            inner.start_timer();
            id
        };
        inner.place(Some(id));
        id
    }

    pub fn close(&self, id: u64) {
        self.0.close(id);
    }

    pub fn close_all(&self) {
        let closed = self.0.stack().close_all();
        for id in closed {
            self.0.dismissed(id);
        }
        self.0.place(None);
    }

    /// Brings back the last closed card (Swift `restoreLast`). `None` when none can come back.
    pub fn restore_last(&self) -> Option<u64> {
        let inner = &self.0;
        let auto_close = inner.look().2;
        let id = {
            let mut stack = inner.stack();
            let id = stack.restore_last(auto_close, (inner.services.clock)())?;
            inner.start_timer();
            id
        };
        inner.prepare_png(id);
        inner.place(Some(id));
        Some(id)
    }

    /// Restore Last Overlay: the last closed card, or a HUD saying there is none.
    pub fn restore_last_overlay(&self) {
        if self.restore_last().is_none() {
            self.0.huds.show(Hud { message: tr("No closed overlay to restore"), symbol: "info.circle" });
        }
    }

    /// Hide Overlays: hides every card, or shows them again.
    pub fn toggle_hidden(&self) {
        let now = (self.0.services.clock)();
        self.0.stack().toggle_hidden(now);
        self.0.place(None);
    }

    pub fn is_hidden(&self) -> bool {
        self.0.stack().is_hidden()
    }

    /// The open cards, newest first.
    pub fn cards(&self) -> Vec<Card> {
        self.0.stack().cards().to_vec()
    }

    /// The open card that shows history entry `record`.
    pub fn card_of(&self, record: cornermark_core::document::Uuid) -> Option<u64> {
        self.0.stack().cards().iter().find(|c| c.stored.as_ref().is_some_and(|s| s.record.id == record)).map(|c| c.id)
    }

    /// The cards that can be restored, oldest first.
    pub fn recently_closed(&self) -> Vec<Card> {
        self.0.stack().recently_closed().to_vec()
    }

    /// Runs `action` on card `id` (Swift `cardAction`). Blocks on the clipboard and the disk:
    /// call it off the UI thread.
    pub fn perform(&self, id: u64, action: CardAction) -> Outcome {
        self.0.perform(id, action)
    }

    /// What card `id` hears from its overlay, as if the pointer did it. UI thread.
    pub fn heard(&self, id: u64, event: CardEvent) {
        self.0.heard(id, event);
    }

    /// One countdown step and a look at the settings (Swift `tick` and `settingsChanged`).
    pub fn tick(&self) {
        self.0.tick();
    }

    /// Writes card `id`'s picture as `Cornermark … .png` in the drag folder (Swift `dragFile`).
    pub fn drag_file(&self, id: u64) -> Option<PathBuf> {
        self.0.drag_file(id)
    }

    /// Where card `id` sits: its overlay's name and the card's rect in its display's points from
    /// the top-left, when it is placed.
    pub fn placement(&self, id: u64) -> Option<(&'static str, [f64; 4], bool)> {
        let slots = self.0.slots.lock().unwrap_or_else(|e| e.into_inner());
        let (n, slot) = slots.iter().enumerate().find(|(_, s)| s.card == Some(id))?;
        Some((slot_name(n), slot.rect?, slot.shown))
    }

    /// The HUD's last message.
    pub fn last_hud(&self) -> Option<Hud> {
        self.0.huds.last()
    }
}

impl Inner {
    fn me(&self) -> Arc<Inner> {
        self.me.get().and_then(Weak::upgrade).expect("Quick Access outlives its cards")
    }

    fn stack(&self) -> std::sync::MutexGuard<'_, Stack> {
        self.stack.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn look(&self) -> Look {
        let store = lock(&self.settings);
        let v = store.value();
        (v.overlay_corner, v.overlay_size, v.overlay_auto_close())
    }

    fn card(&self, id: u64) -> Option<Card> {
        self.stack().card(id).cloned()
    }

    /// Encodes card `id`'s PNG on a worker thread, so Copy and a drag find it ready.
    fn prepare_png(&self, id: u64) {
        let Some(card) = self.card(id) else { return };
        let cell = self.pngs.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default().clone();
        std::thread::spawn(move || {
            cell.get_or_init(|| output::png(&card.image));
        });
    }

    fn png(&self, card: &Card) -> Vec<u8> {
        let cell = self.pngs.lock().unwrap_or_else(|e| e.into_inner()).entry(card.id).or_default().clone();
        cell.get_or_init(|| output::png(&card.image)).clone()
    }

    fn close(&self, id: u64) {
        if self.stack().close(id) {
            self.dismissed(id);
            self.place(None);
        }
    }

    /// Card `id` left the stack: its overlay slides toward the screen edge while it fades out
    /// (Swift `dismiss`; only the fade under Reduce Motion), then is free for the next card.
    fn dismissed(&self, id: u64) {
        self.swipes.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        let reduced = (*self.reduced_motion.lock().unwrap_or_else(|e| e.into_inner()))();
        let corner = self.look().0;
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = slots.iter_mut().find(|s| s.card == Some(id)) {
            slot.card = None;
            let rect = slot.rect.take();
            let swiped = std::mem::take(&mut slot.swiped);
            if slot.shown {
                slot.handle.fade_out(Duration::from_secs_f32(motion::FAST));
                slot.shown = false;
                if let Some(rect) = rect.filter(|_| !reduced) {
                    // A swiped card leaves from where the fingers left it.
                    let from = [rect[0] + swiped, rect[1], rect[2], rect[3]];
                    slide_out(slot.handle.clone(), slot.leaving.clone(), from, corner);
                }
            }
        }
    }

    /// A free overlay for card `id`, made when none is free.
    fn slot_for(&self, slots: &mut Vec<Slot>, card: &Card) -> usize {
        if let Some(i) = slots.iter().position(|s| s.card == Some(card.id)) {
            return i;
        }
        let i = match slots.iter().position(|s| s.card.is_none() && !s.leaving.load(Ordering::SeqCst)) {
            Some(i) => i,
            None => {
                let name = slot_name(slots.len());
                let me = Arc::downgrade(&self.me());
                let listener: card::CardListener = Arc::new(move |id, event| {
                    if let Some(inner) = me.upgrade() {
                        inner.heard(id, event);
                    }
                });
                let me = Arc::downgrade(&self.me());
                let drag_file: card::DragFile = Arc::new(move |id| me.upgrade().and_then(|inner| inner.drag_file(id)));
                let handle = self.app.overlay(move || {
                    let spec = OverlaySpec::new(name, (1.0, 1.0), card::view)
                        .options(OverlayOptions {
                            display: DisplayTarget::Primary,
                            level: OverlayLevel::Status,
                            // Only the card takes the pointer; its shadow passes clicks on.
                            input: OverlayInput::Regions,
                            // Never the keys: the app in front keeps its focus.
                            keys: KeyPolicy::None,
                            exclude_from_capture: true,
                            ..Default::default()
                        })
                        .srgb_blend(true);
                    (spec, CardPane { listener: Some(listener), drag_file: Some(drag_file), alpha: 1.0, ..CardPane::default() })
                });
                slots.push(Slot { handle, card: None, shown: false, rect: None, leaving: Arc::default(), swiped: 0.0 });
                slots.len() - 1
            }
        };
        let slot = &mut slots[i];
        slot.card = Some(card.id);
        slot.shown = false;
        slot.rect = None;
        slot.swiped = 0.0;
        let (id, thumb, pixel_size) = (card.id, card.thumbnail.clone(), (card.image.width(), card.image.height()));
        let actions = card.actions();
        slot.handle.update(move |p, _| {
            p.card = id;
            p.thumbnail = Some(Pixels::from_shared(thumb.width(), thumb.height(), thumb.shared()));
            p.thumbnail_size = (thumb.width(), thumb.height());
            p.pixel_size = pixel_size;
            p.actions = actions;
            p.hovering = false;
            p.alpha = 1.0;
        });
        i
    }

    /// Puts every card where the layout says, on the pointer's display; one that no longer fits
    /// hides (Swift `relayout`). `new` fades in.
    fn place(&self, new: Option<u64>) {
        let (corner, size, _) = self.look();
        let card_size = layout::card_size(layout::card_width(size));
        let screen = (self.services.screen)();
        let (cards, hidden) = {
            let stack = self.stack();
            (stack.cards().to_vec(), stack.is_hidden())
        };
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let Some(screen) = screen else {
            for slot in slots.iter_mut().filter(|s| s.shown) {
                slot.handle.hide();
                slot.shown = false;
            }
            return;
        };
        let frames = layout::frames(cards.len(), card_size, corner, &screen.visible);
        let m = card::SHADOW_MARGIN;
        for (card, frame) in cards.iter().zip(frames) {
            let i = self.slot_for(&mut slots, card);
            let slot = &mut slots[i];
            let rect = [frame.min_x(), screen.size.1 - frame.max_y(), frame.width(), frame.height()];
            let fits = layout::contains(&screen.visible, &frame);
            if slot.rect != Some(rect) {
                slot.rect = Some(rect);
                let wh = (frame.width(), frame.height());
                slot.handle.update(move |p, _| p.size = wh);
                slot.handle.set_display(screen.target.clone());
                slot.handle.set_placement(Some(OverlayPlacement::Rect {
                    x: (rect[0] - m) as f32,
                    y: (rect[1] - m) as f32,
                    width: (rect[2] + 2.0 * m) as f32,
                    height: (rect[3] + 2.0 * m) as f32,
                }));
            }
            let show = fits && !hidden;
            if show && !slot.shown {
                if new == Some(card.id) {
                    slot.handle.fade_in(Duration::from_secs_f32(motion::FAST));
                } else {
                    slot.handle.show();
                }
            } else if !show && slot.shown {
                slot.handle.hide();
            }
            slot.shown = show;
        }
    }

    fn perform(&self, id: u64, action: CardAction) -> Outcome {
        let Some(card) = self.card(id) else { return Outcome::Done };
        let outcome = match (action, &card.recording) {
            (_, Some(recording)) => self.perform_recording(id, action, recording),
            (action, None) => self.perform_picture(id, action, &card),
        };
        if let Outcome::Unavailable(feature) = outcome {
            crate::log::error(&format!("quick access {}: {} unavailable", action.name(), feature.name()));
        }
        outcome
    }

    /// A recording's card (Swift `cardAction` with a recording's record).
    fn perform_recording(&self, id: u64, action: CardAction, recording: &output::DeliveredRecording) -> Outcome {
        use model::RecordingFormat;
        let actions = &self.services.actions;
        let file = recording.path.as_path();
        let gone = || {
            self.huds.show(Hud::warning(&tr("Recording not found. Look for it in the save folder.")));
            Outcome::Done
        };
        // Every action but Close needs the file (Swift `videoFile`).
        if action != CardAction::Close && !file.exists() {
            return gone();
        }
        match action {
            CardAction::Copy => {
                let outcome = (actions.copy_file)(file);
                if outcome == Outcome::Done {
                    self.huds.show(Hud::done(&tr("Copied")));
                }
                outcome
            }
            CardAction::Play => (actions.play)(file),
            CardAction::Reveal => (actions.reveal)(file),
            CardAction::MakeGif => (actions.make_gif)(recording),
            // A double click (Annotate) opens a project in the video editor and plays a video.
            CardAction::Edit | CardAction::Annotate if recording.format == RecordingFormat::Project => {
                self.close(id);
                (actions.edit_recording)(file)
            }
            CardAction::Annotate | CardAction::Edit => (actions.play)(file),
            CardAction::Close => {
                self.close(id);
                Outcome::Done
            }
            CardAction::Save | CardAction::Pin | CardAction::Ocr => Outcome::Done,
        }
    }

    fn perform_picture(&self, id: u64, action: CardAction, card: &Card) -> Outcome {
        match action {
            CardAction::Copy => {
                if self.services.outputs.copy_png(&self.png(card)) {
                    self.huds.show(Hud::done(&tr("Copied")));
                }
                Outcome::Done
            }
            CardAction::Save => {
                self.save(card);
                Outcome::Done
            }
            CardAction::Close => {
                self.close(id);
                Outcome::Done
            }
            CardAction::Annotate => {
                let outcome = (self.services.actions.annotate)(card);
                if outcome == Outcome::Done {
                    self.close(id);
                }
                outcome
            }
            CardAction::Pin => {
                let outcome = (self.services.actions.pin)(card);
                if outcome == Outcome::Done {
                    self.close(id);
                }
                outcome
            }
            CardAction::Ocr => (self.services.actions.recognize_text)(card),
            // A recording's card offers these; a picture's card never does.
            CardAction::Edit | CardAction::Play | CardAction::MakeGif | CardAction::Reveal => Outcome::Done,
        }
    }

    /// Saves the card's picture as the settings say and names the file (Swift `save`).
    fn save(&self, card: &Card) {
        let settings = lock(&self.settings).value().clone();
        let folder = settings.resolved_save_folder(&self.services.outputs.default_save_folder());
        let result = if settings.image_format == SaveFormat::Png {
            write_png(&self.png(card), &folder, self.services.outputs.now())
        } else {
            output::save(&card.image, settings.image_format, &folder, self.services.outputs.now())
        };
        match result {
            Ok(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.huds.show(Hud::done(&tr_args("Saved {name}", &[("name", name.into())])));
            }
            Err(e) => {
                crate::log::error(&format!("save failed: {e}"));
                self.huds.show(Hud::warning(&tr("Could not save")));
            }
        }
    }

    fn drag_file(&self, id: u64) -> Option<PathBuf> {
        let card = self.card(id)?;
        // A recording drags out as its file (Swift `dragFile` for a recording).
        if let Some(recording) = &card.recording {
            return recording.path.exists().then(|| recording.path.clone());
        }
        let png = self.png(&card);
        match write_png(&png, &self.services.drag_folder, card.created) {
            Ok(path) => Some(path),
            Err(e) => {
                crate::log::error(&format!("drag file not written: {e}"));
                None
            }
        }
    }

    fn heard(&self, id: u64, event: CardEvent) {
        match event {
            CardEvent::Action(action) => {
                let me = self.me();
                // Copy and Save reach the clipboard and the disk: off the UI thread.
                std::thread::spawn(move || {
                    me.perform(id, action);
                });
            }
            CardEvent::Hover(hovering) => self.stack().set_hovering(id, hovering),
            CardEvent::DragBegan => self.stack().begin_drag(id),
            CardEvent::DragEnded(dropped) => {
                if self.stack().end_drag(id, dropped) {
                    self.dismissed(id);
                    self.place(None);
                }
            }
            CardEvent::Swipe { dx, dy, ended } => self.swipe(id, dx, dy, ended),
        }
    }

    /// `dx` is the scroll step's content travel; the swipe follows the fingers.
    fn swipe(&self, id: u64, dx: f64, dy: f64, ended: bool) {
        let natural = (*self.natural_scrolling.lock().unwrap_or_else(|e| e.into_inner()))();
        let dx = model::finger_travel(dx, natural);
        let toward = layout::toward_edge(self.look().0);
        let width = layout::card_width(self.look().1);
        let step = self.swipes.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default().step(dx, dy, ended, width, toward);
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let Some(slot) = slots.iter_mut().find(|s| s.card == Some(id)) else { return };
        let Some(rect) = slot.rect else { return };
        let m = card::SHADOW_MARGIN;
        let move_to = |slot: &mut Slot, dx: f64| {
            slot.swiped = dx;
            slot.handle.set_placement(Some(OverlayPlacement::Rect {
                x: (rect[0] + dx - m) as f32,
                y: (rect[1] - m) as f32,
                width: (rect[2] + 2.0 * m) as f32,
                height: (rect[3] + 2.0 * m) as f32,
            }));
        };
        match step {
            SwipeStep::Ignored => {}
            SwipeStep::Moved { dx, alpha } => {
                move_to(slot, dx);
                slot.handle.update(move |p, _| p.alpha = alpha);
            }
            SwipeStep::SpringBack => {
                move_to(slot, 0.0);
                slot.handle.update(|p, _| p.alpha = 1.0);
            }
            SwipeStep::Dismiss => {
                drop(slots);
                self.close(id);
            }
        }
    }

    fn tick(&self) {
        let look = self.look();
        let changed = {
            let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            let changed = seen.is_some_and(|s| s != look);
            *seen = Some(look);
            changed
        };
        if changed {
            self.stack().settings_changed(look.2);
            self.place(None);
        }
        let expired = self.stack().tick((self.services.clock)());
        if !expired.is_empty() {
            for id in expired {
                self.dismissed(id);
            }
            self.place(None);
        }
    }

    /// Starts the 0.25 s countdown unless it runs. Call with the stack locked and not empty.
    fn start_timer(&self) {
        if !self.services.timer || self.timer_running.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(&self.me());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(TICK);
                let Some(inner) = weak.upgrade() else { return };
                {
                    let stack = inner.stack();
                    if stack.cards().is_empty() {
                        inner.timer_running.store(false, Ordering::SeqCst);
                        return;
                    }
                }
                inner.tick();
            }
        });
    }
}

/// Writes `png` into `folder` (made if missing) under the capture's file name for `when`, a free
/// one, and returns its path.
/// Where dragged pictures are written: the temporary folder's `CornermarkDrag`
/// (`CornermarkDevDrag` for the dev build); in an isolated instance, `<root>/drag`.
pub fn drag_folder() -> PathBuf {
    match crate::places::isolated_root() {
        Some(root) => root.join("drag"),
        None => {
            let name = if crate::identity::current() == crate::identity::DEV { "CornermarkDevDrag" } else { "CornermarkDrag" };
            std::env::temp_dir().join(name)
        }
    }
}

/// Writes `png` into `folder` (made if missing) under a screenshot's name for `when`, whole or
/// not at all.
pub(crate) fn write_png(png: &[u8], folder: &std::path::Path, when: [i32; 6]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = output::unique_path(folder, when, SaveFormat::Png);
    let partial = folder.join(format!(".{}.partial", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
    std::fs::write(&partial, png)?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// Adds Quick Access to `app`: a capture whose settings ask for the card shows one, and Restore
/// Last Overlay and Hide Overlays reach the cards.
pub fn install(app: &mut rune::App<Shell>, settings: SharedStore, capturer: &Capturer, services: Services) -> QuickAccess {
    let cards = QuickAccess::new(app.handle(), settings, capturer.huds(), services);
    let added = cards.clone();
    capturer.on_delivered(move |shot, done| {
        if done.show_card {
            match &done.recording {
                Some(recording) => added.add_recording(shot.image.clone(), shot.point_scale, recording.clone()),
                None => added.add_stored(shot.image.clone(), shot.point_scale, done.stored.clone()),
            };
        }
    });
    let (features, capture) = (cards.clone(), capturer.clone());
    app.handle().update(move |s, _| {
        s.features.quick_access = Some(features);
        s.features.capture.get_or_insert(capture);
    });
    cards
}

/// Moves a closing card's overlay from `rect` toward the screen edge over [`motion::FAST`]
/// seconds, a step a frame, on a thread of its own (Swift animates the panel's frame).
fn slide_out(handle: OverlayHandle<CardPane>, leaving: Arc<AtomicBool>, rect: [f64; 4], corner: ScreenCorner) {
    leaving.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let m = card::SHADOW_MARGIN;
        let total = Duration::from_secs_f32(motion::FAST);
        let start = Instant::now();
        loop {
            let progress = (start.elapsed().as_secs_f64() / total.as_secs_f64()).min(1.0);
            let r = layout::slid_out(rect, corner, progress);
            handle.set_placement(Some(OverlayPlacement::Rect {
                x: (r[0] - m) as f32,
                y: (r[1] - m) as f32,
                width: (r[2] + 2.0 * m) as f32,
                height: (r[3] + 2.0 * m) as f32,
            }));
            if progress >= 1.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        leaving.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_names_are_stable() {
        assert_eq!(slot_name(2), "quick-access-2");
        assert_eq!(slot_name(0), "quick-access-0");
    }

    #[test]
    fn png_files_take_the_capture_name_and_a_free_suffix() {
        let dir = std::env::temp_dir().join(format!("cornermark-qa-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let when = [2026, 11, 3, 14, 5, 9];
        let a = write_png(b"one", &dir, when).unwrap();
        let b = write_png(b"two", &dir, when).unwrap();
        assert_eq!(a.file_name().unwrap(), "Cornermark 2026-11-03 at 14.05.09.png");
        assert_eq!(b.file_name().unwrap(), "Cornermark 2026-11-03 at 14.05.09 2.png");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
