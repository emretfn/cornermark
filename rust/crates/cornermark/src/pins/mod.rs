//! Pins (C7; Swift `PinManager`, `PinController`): a capture pinned to the screen as a window
//! that floats over every app and Space. It opens at the picture's point size, centered on the
//! pointer's display (shrunk to 80% of it if larger). Drag to move it, drag an edge to resize it
//! (the picture's aspect kept), scroll or pinch to zoom, Option-scroll to fade it, arrow keys to
//! nudge it (Shift: 10 pt), Escape or the hover close button to close it. Its right-click menu
//! copies it, sets opacity and size, and locks it: a locked pin lets every click through to
//! the window behind until the menu bar panel unlocks it.
//!
//! [`model`] is the windowless logic, checked against the Swift golden fixtures; [`view`] is one
//! pin's overlay.

pub mod model;
pub mod view;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use cornermark_capture::Bitmap;
use cornermark_core::document::Uuid;
use cornermark_core::geometry::Rect;
use cornermark_l10n::tr;
use rune::{
    AppHandle, DisplayTarget, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, Pixels,
    Tx,
};

use crate::Shell;
use crate::capture::output::{self, Hud, Outputs};
use crate::dispatch::Outcome;
use crate::hud::Huds;
use crate::menu::model::{PanelItem, PinSummary};
use crate::quick_access::model::Card;
use crate::quick_access::{Desk, Screen};
use model::{Arrow, Geometry, MenuChoice};
use view::{PinEvent, PinPane, SHADOW_MARGIN};

/// AppKit's `.floating` window level, Swift's for pins: above ordinary windows, below the menu
/// bar and the Quick Access cards.
const FLOATING_LEVEL: isize = 3;

/// What pins reach outside the app. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    /// The clipboard (the capture's outputs).
    pub outputs: Arc<dyn Outputs>,
    /// The pointer's display, where a new pin opens.
    pub screen: Arc<dyn Fn() -> Option<Screen> + Send + Sync>,
    /// Every display and where it sits, so a pin dragged onto another display moves to it.
    pub displays: Arc<dyn Fn() -> Vec<(Screen, Desk)> + Send + Sync>,
}

impl Services {
    pub fn live(outputs: Arc<dyn Outputs>) -> Services {
        Services { outputs, screen: Arc::new(crate::quick_access::live_screen), displays: Arc::new(crate::quick_access::live_displays) }
    }
}

/// The overlay name of pin slot `n`: headless scripts select a pin by it (`pin-0` holds the
/// first pin).
pub fn slot_name(n: usize) -> &'static str {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    while names.len() <= n {
        let next = names.len();
        names.push(Box::leak(format!("pin-{next}").into_boxed_str()));
    }
    names[n]
}

/// One open pin.
struct Entry {
    id: u64,
    uuid: Uuid,
    image: Bitmap,
    geometry: Geometry,
    opacity: f64,
    locked: bool,
    screen: Screen,
    /// Where `screen` sits on the desktop; `None` when the displays did not list it.
    desk: Option<Desk>,
    /// The frame when a move or an edge drag began.
    drag_start: Option<Rect>,
}

impl Entry {
    /// The overlay's rect: the pin plus its shadow margin, in the display's points from its
    /// top-left.
    /// Moves the pin to the display its middle is over, if that is another one (Swift's pin is a
    /// window, free to go to any display). The frame keeps its size in points. True if it moved.
    fn rehome(&mut self, displays: &[(Screen, Desk)]) -> bool {
        let Some(from) = self.desk else { return false };
        let f = self.geometry.frame;
        let (cx, cy) = (f.mid_x(), self.screen.size.1 - f.mid_y());
        let (x, y) = (from.bounds[0] + cx * from.per_point, from.bounds[1] + cy * from.per_point);
        let inside = |b: &[f64; 4]| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3];
        if inside(&from.bounds) {
            return false;
        }
        let Some((screen, desk)) = displays.iter().find(|(_, d)| inside(&d.bounds)) else { return false };
        let (cx, cy) = ((x - desk.bounds[0]) / desk.per_point, (y - desk.bounds[1]) / desk.per_point);
        let (w, h) = (f.width(), f.height());
        self.geometry.frame = Rect::new(cx - w / 2.0, screen.size.1 - cy - h / 2.0, w, h);
        self.screen = screen.clone();
        self.desk = Some(*desk);
        true
    }

    fn placement(&self) -> [f32; 4] {
        let f = self.geometry.frame;
        let m = SHADOW_MARGIN;
        let top = self.screen.size.1 - f.max_y();
        [(f.min_x() - m) as f32, (top - m) as f32, (f.width() + 2.0 * m) as f32, (f.height() + 2.0 * m) as f32]
    }
}

struct Slot {
    handle: OverlayHandle<PinPane>,
    pin: Option<u64>,
}

/// The pins. Cheap to clone; every clone is the same set.
#[derive(Clone)]
pub struct Pins(Arc<Inner>);

impl std::fmt::Debug for Pins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pins")
    }
}

struct Inner {
    app: AppHandle<Shell>,
    services: Services,
    huds: Huds,
    /// In the order they were made.
    pins: Mutex<Vec<Entry>>,
    slots: Mutex<Vec<Slot>>,
    next: AtomicU64,
    me: OnceLock<Weak<Inner>>,
}

impl Pins {
    pub fn new(app: AppHandle<Shell>, huds: Huds, services: Services) -> Pins {
        let inner = Arc::new(Inner {
            app,
            services,
            huds,
            pins: Mutex::default(),
            slots: Mutex::default(),
            next: AtomicU64::new(1),
            me: OnceLock::new(),
        });
        inner.me.set(Arc::downgrade(&inner)).ok();
        // The close button's name and the panel's rows follow a language change.
        let weak = Arc::downgrade(&inner);
        cornermark_l10n::on_change(move |_| {
            if let Some(inner) = weak.upgrade() {
                for slot in inner.slots.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                    slot.handle.update(|p, _| p.revision += 1);
                }
                inner.changed();
            }
        })
        .forever();
        Pins(inner)
    }

    /// Pins `image`, captured at `point_scale`, on the pointer's display (Swift `pin(_:pointScale:)`).
    /// Any thread. Returns the pin's id; `None` without a display.
    pub fn pin(&self, image: Bitmap, point_scale: f64) -> Option<u64> {
        self.0.pin(image, point_scale)
    }

    /// The open pins' ids, oldest first.
    pub fn ids(&self) -> Vec<u64> {
        self.0.pins().iter().map(|e| e.id).collect()
    }

    /// Pin `id`'s frame: its display's points from the bottom-left, y up (Swift's window frame).
    pub fn frame(&self, id: u64) -> Option<Rect> {
        self.0.with(id, |e| e.geometry.frame)
    }

    /// Where pin `id`'s overlay sits: its name and its rect (shadow margin included) in its
    /// display's points from the top-left.
    pub fn placement(&self, id: u64) -> Option<(&'static str, [f32; 4])> {
        let rect = self.0.with(id, Entry::placement)?;
        let slots = self.0.slots.lock().unwrap_or_else(|e| e.into_inner());
        let n = slots.iter().position(|s| s.pin == Some(id))?;
        Some((slot_name(n), rect))
    }

    /// The display pin `id` is on.
    pub fn display(&self, id: u64) -> Option<DisplayTarget> {
        self.0.with(id, |e| e.screen.target.clone())
    }

    pub fn opacity(&self, id: u64) -> Option<f64> {
        self.0.with(id, |e| e.opacity)
    }

    pub fn is_locked(&self, id: u64) -> bool {
        self.0.with(id, |e| e.locked).unwrap_or(false)
    }

    pub fn has_locked(&self) -> bool {
        self.0.pins().iter().any(|e| e.locked)
    }

    pub fn zoom(&self, id: u64, factor: f64) {
        self.0.change(id, |e| e.geometry.zoom(factor));
    }

    /// Actual Size.
    pub fn reset_size(&self, id: u64) {
        self.0.change(id, |e| e.geometry.reset_size());
    }

    pub fn nudge(&self, id: u64, arrow: Arrow, shift: bool) {
        self.0.change(id, |e| e.geometry.nudge(arrow, shift));
        self.0.settle(id);
    }

    pub fn set_opacity(&self, id: u64, value: f64) {
        self.0.change(id, |e| e.opacity = model::opacity(value));
    }

    /// Lock Mode: clicks pass through the pin to the window behind (Swift `ignoresMouseEvents`).
    pub fn set_locked(&self, id: u64, locked: bool) {
        self.0.set_locked(id, locked);
    }

    /// Puts pin `id`'s picture on the clipboard and says so. Blocks on the encoder and the
    /// clipboard: call it off the UI thread.
    pub fn copy(&self, id: u64) {
        self.0.copy(id);
    }

    pub fn close(&self, id: u64) {
        self.0.close(id);
    }

    pub fn close_all(&self) {
        for id in self.ids() {
            self.0.close(id);
        }
    }

    pub fn unlock_all(&self) {
        for id in self.ids() {
            self.0.set_locked(id, false);
        }
    }

    /// What the menu bar panel lists, in the order the pins were made (Swift `summaries`).
    pub fn summaries(&self) -> Vec<PinSummary> {
        self.0
            .pins()
            .iter()
            .enumerate()
            .map(|(i, e)| PinSummary { id: e.uuid, title: model::title(i + 1, (e.image.width(), e.image.height())), is_locked: e.locked })
            .collect()
    }

    /// Runs a pin row of the menu bar panel (Swift `perform(menu:)`); other items do nothing.
    pub fn perform(&self, item: PanelItem) {
        let by_uuid = |uuid: Uuid| self.0.pins().iter().find(|e| e.uuid == uuid).map(|e| (e.id, e.locked));
        match item {
            PanelItem::TogglePinLock(uuid) => {
                if let Some((id, locked)) = by_uuid(uuid) {
                    self.set_locked(id, !locked);
                }
            }
            PanelItem::ClosePin(uuid) => {
                if let Some((id, _)) = by_uuid(uuid) {
                    self.close(id);
                }
            }
            PanelItem::UnlockAllPins => self.unlock_all(),
            PanelItem::CloseAllPins => self.close_all(),
            PanelItem::Action(_) | PanelItem::Recent(_) => {}
        }
    }

    /// What pin `id` hears from its overlay, as if the pointer or the keys did it. UI thread.
    pub fn heard(&self, id: u64, event: PinEvent) {
        self.0.heard(id, event);
    }
}

impl Inner {
    fn me(&self) -> Arc<Inner> {
        self.me.get().and_then(Weak::upgrade).expect("the pins outlive their overlays")
    }

    fn pins(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        self.pins.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with<R>(&self, id: u64, f: impl FnOnce(&Entry) -> R) -> Option<R> {
        self.pins().iter().find(|e| e.id == id).map(f)
    }

    /// Changes pin `id` and moves its overlay to match.
    fn change(&self, id: u64, f: impl FnOnce(&mut Entry)) {
        let shown = {
            let mut pins = self.pins();
            let Some(e) = pins.iter_mut().find(|e| e.id == id) else { return };
            f(e);
            (e.placement(), (e.geometry.frame.width(), e.geometry.frame.height()), e.opacity)
        };
        self.show(id, shown);
    }

    /// A move of pin `id` came to rest: over another display, the pin goes to that display.
    fn settle(&self, id: u64) {
        let displays = (self.services.displays)();
        let target = {
            let mut pins = self.pins();
            let Some(e) = pins.iter_mut().find(|e| e.id == id) else { return };
            if !e.rehome(&displays) {
                return;
            }
            e.screen.target.clone()
        };
        if let Some(slot) = self.slots.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|s| s.pin == Some(id)) {
            slot.handle.set_display(target);
        }
        self.change(id, |_| {});
    }

    fn show(&self, id: u64, (rect, size, opacity): ([f32; 4], (f64, f64), f64)) {
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let Some(slot) = slots.iter().find(|s| s.pin == Some(id)) else { return };
        slot.handle.update(move |p, _| {
            p.size = size;
            p.opacity = opacity;
        });
        slot.handle.set_placement(Some(OverlayPlacement::Rect { x: rect[0], y: rect[1], width: rect[2], height: rect[3] }));
    }

    /// Tells the menu bar panel, if it is open, that the pins changed.
    fn changed(&self) {
        self.app.update(|s, _| crate::panel::refresh(s.panel_inputs()));
    }

    fn pin(&self, image: Bitmap, point_scale: f64) -> Option<u64> {
        let screen = (self.services.screen)()?;
        let geometry = Geometry::open((image.width(), image.height()), point_scale, &screen.visible);
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let entry = Entry {
            id,
            uuid: new_uuid(id),
            image: image.clone(),
            geometry,
            opacity: 1.0,
            locked: false,
            screen: screen.clone(),
            desk: (self.services.displays)().into_iter().find(|(s, _)| s.target == screen.target).map(|(_, d)| d),
            drag_start: None,
        };
        let rect = entry.placement();
        self.pins().push(entry);
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let n = self.slot_for(&mut slots, id);
        let slot = &slots[n];
        let size = (geometry.frame.width(), geometry.frame.height());
        slot.handle.update(move |p, _| {
            p.pin = id;
            p.picture = Some(Pixels::from_shared(image.width(), image.height(), image.shared()));
            p.size = size;
            p.opacity = 1.0;
            p.hovering = false;
        });
        slot.handle.set_display(screen.target.clone());
        slot.handle.set_placement(Some(OverlayPlacement::Rect { x: rect[0], y: rect[1], width: rect[2], height: rect[3] }));
        slot.handle.set_input(OverlayInput::Regions);
        slot.handle.show();
        drop(slots);
        self.changed();
        Some(id)
    }

    /// A free overlay for pin `id`, made when none is free.
    fn slot_for(&self, slots: &mut Vec<Slot>, id: u64) -> usize {
        let n = match slots.iter().position(|s| s.pin.is_none()) {
            Some(n) => n,
            None => {
                let name = slot_name(slots.len());
                let me = Arc::downgrade(&self.me());
                let listener: view::PinListener = Arc::new(move |id, event| {
                    if let Some(inner) = me.upgrade() {
                        inner.heard(id, event);
                    }
                });
                let handle = self.app.overlay(move || {
                    let spec = OverlaySpec::new(name, (1.0, 1.0), view::view)
                        .options(OverlayOptions {
                            display: DisplayTarget::Primary,
                            // Only the picture takes the pointer; its shadow passes clicks on.
                            input: OverlayInput::Regions,
                            // A click makes the pin key without activating the app (Swift's
                            // non-activating panel), so the arrow keys reach it.
                            keys: KeyPolicy::OnDemand,
                            // Swift pins are part of screenshots.
                            exclude_from_capture: false,
                            ..Default::default()
                        })
                        .srgb_blend(true)
                        .on_key(on_key);
                    (spec, PinPane { listener: Some(listener), opacity: 1.0, ..PinPane::default() })
                });
                handle.set_macos_level(FLOATING_LEVEL);
                slots.push(Slot { handle, pin: None });
                slots.len() - 1
            }
        };
        slots[n].pin = Some(id);
        n
    }

    fn set_locked(&self, id: u64, locked: bool) {
        let changed = {
            let mut pins = self.pins();
            match pins.iter_mut().find(|e| e.id == id) {
                Some(e) => {
                    e.locked = locked;
                    true
                }
                None => false,
            }
        };
        if !changed {
            return;
        }
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = slots.iter().find(|s| s.pin == Some(id)) {
            if locked {
                slot.handle.release_keys();
                slot.handle.update(|p, _| p.hovering = false);
            }
            slot.handle.set_input(if locked { OverlayInput::None } else { OverlayInput::Regions });
        }
        drop(slots);
        self.changed();
    }

    fn copy(&self, id: u64) {
        let Some(image) = self.with(id, |e| e.image.clone()) else { return };
        if self.services.outputs.copy_png(&output::png(&image)) {
            self.huds.show(Hud::done(&tr("Copied")));
        }
    }

    fn close(&self, id: u64) {
        let removed = {
            let mut pins = self.pins();
            let before = pins.len();
            pins.retain(|e| e.id != id);
            pins.len() != before
        };
        if !removed {
            return;
        }
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = slots.iter_mut().find(|s| s.pin == Some(id)) {
            slot.pin = None;
            slot.handle.release_keys();
            slot.handle.hide();
            slot.handle.update(|p, _| {
                p.pin = 0;
                p.picture = None;
                p.hovering = false;
            });
        }
        drop(slots);
        self.changed();
    }

    fn heard(&self, id: u64, event: PinEvent) {
        match event {
            PinEvent::Pressed => {
                let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = slots.iter().find(|s| s.pin == Some(id)) {
                    slot.handle.request_keys();
                }
            }
            PinEvent::Moved { dx, dy, ended } => {
                self.change(id, |e| {
                    let start = *e.drag_start.get_or_insert(e.geometry.frame);
                    e.geometry.frame = start.offset_by(dx, -dy);
                    if ended {
                        e.drag_start = None;
                    }
                });
                if ended {
                    self.settle(id);
                }
            }
            PinEvent::Resized { sx, sy, dx, dy, ended } => self.change(id, |e| {
                let start = *e.drag_start.get_or_insert(e.geometry.frame);
                e.geometry.resize_from(start, sx, -sy, dx, -dy);
                if ended {
                    e.drag_start = None;
                }
            }),
            PinEvent::Scrolled { amount, option: true } => {
                let Some(opacity) = self.with(id, |e| e.opacity) else { return };
                Pins(self.me()).set_opacity(id, opacity + amount);
            }
            PinEvent::Scrolled { amount, option: false } => self.change(id, |e| e.geometry.zoom(amount.exp())),
            PinEvent::Magnified(delta) => self.change(id, |e| e.geometry.zoom(1.0 + delta)),
            PinEvent::Nudge(arrow, shift) => {
                self.change(id, |e| e.geometry.nudge(arrow, shift));
                self.settle(id);
            }
            PinEvent::Hover(_) => {}
            PinEvent::Close => self.close(id),
            PinEvent::Menu(choice) => match choice {
                MenuChoice::Copy => {
                    let me = self.me();
                    std::thread::spawn(move || me.copy(id));
                }
                MenuChoice::Opacity(v) => self.change(id, |e| e.opacity = model::opacity(v)),
                MenuChoice::ActualSize => self.change(id, |e| e.geometry.reset_size()),
                MenuChoice::Zoom(f) => self.change(id, |e| e.geometry.zoom(f)),
                MenuChoice::Lock => self.set_locked(id, true),
                MenuChoice::Close => self.close(id),
            },
        }
    }
}

/// A pin's keys (Swift `handleKey`): the arrows nudge it, Escape closes it; others pass on.
pub fn on_key(p: &mut PinPane, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.mods.cmd || e.mods.ctrl || e.mods.alt {
        return false;
    }
    let arrow = match e.key {
        Key::Left => Arrow::Left,
        Key::Right => Arrow::Right,
        Key::Up => Arrow::Up,
        Key::Down => Arrow::Down,
        Key::Escape => {
            p.emit(PinEvent::Close);
            return true;
        }
        _ => return false,
    };
    p.emit(PinEvent::Nudge(arrow, e.mods.shift));
    tx.instant();
    true
}

/// A pin's id for the panel: unique in this run.
fn new_uuid(id: u64) -> Uuid {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Uuid((nanos << 32) ^ u128::from(id))
}

impl Pins {
    /// The Quick Access card's Pin button: the card's picture becomes a pin, and the card closes.
    pub fn card_action(&self) -> crate::quick_access::Action<Card> {
        let pins = self.clone();
        std::sync::Arc::new(move |card: &Card| {
            pins.pin(card.image.clone(), card.point_scale);
            Outcome::Done
        })
    }
}

/// Adds pins to `app`: the menu bar panel lists them and runs their rows. [`Pins::card_action`]
/// is the card's Pin button.
pub fn install(app: &mut rune::App<Shell>, huds: Huds, services: Services) -> Pins {
    let pins = Pins::new(app.handle(), huds, services);
    let shell = pins.clone();
    app.handle().update(move |s, _| s.pins = Some(shell));
    pins
}
