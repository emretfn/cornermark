//! One pin's overlay (Swift `PinWindow`, `PinContentView`): the picture filling the window with
//! a 1pt outline, and on hover a close button in the corner the language starts from. The
//! picture is never mirrored. Dragging it moves the pin, its edges resize it, scrolling zooms
//! it (with Option, fades it), a pinch zooms, a right click opens its menu.

use std::sync::Arc;

use cornermark_design::look::IconTone;
use cornermark_design::{Elevation, IconButton, Role, Theme};
use rune::{Cursor, Cx, Direction, Drag, El, MagnifyEvent, Phase, Pixels, PointerPress, Tx, WheelEvent, el};

use super::model::{self, MenuChoice};
use crate::quick_access::model::CardAction;

/// Room around the pin for its shadow; only the picture takes the pointer.
pub const SHADOW_MARGIN: f64 = 24.0;
/// How far inside the picture's edges a drag resizes instead of moving.
pub const EDGE: f32 = 5.0;
/// The close button's side and inset (Swift `PinContentView.layout`).
const CLOSE_SIDE: f32 = 22.0;
const CLOSE_INSET: f32 = 6.0;

/// What a pin tells its controller. Runs on the UI thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PinEvent {
    /// A press on the picture: the pin takes the keys.
    Pressed,
    /// The picture dragged by points since the press (y down); `ended` on release.
    Moved {
        dx: f64,
        dy: f64,
        ended: bool,
    },
    /// An edge dragged: which sides follow (`sx` -1 left / 1 right, `sy` -1 top / 1 bottom, y
    /// down) and the pointer's travel since the press.
    Resized {
        sx: i8,
        sy: i8,
        dx: f64,
        dy: f64,
        ended: bool,
    },
    /// A scroll: Swift's amount (see [`model::scroll_amount`]) and whether Option was held.
    Scrolled {
        amount: f64,
        option: bool,
    },
    /// A pinch: scale by `1 + delta`.
    Magnified(f64),
    /// An arrow key, and whether Shift was held.
    Nudge(super::model::Arrow, bool),
    Hover(bool),
    Menu(MenuChoice),
    Close,
}

/// Hears a pin's events: its id and the event.
pub type PinListener = Arc<dyn Fn(u64, PinEvent) + Send + Sync>;

/// A pin overlay's state. The overlay is reused for a later pin once its pin closes.
#[derive(Default)]
pub struct PinPane {
    /// The pin shown; 0 while the overlay is free.
    pub pin: u64,
    pub picture: Option<Pixels>,
    /// The pin's size in points (the overlay adds the shadow margin).
    pub size: (f64, f64),
    pub opacity: f64,
    pub hovering: bool,
    pub listener: Option<PinListener>,
    /// Bumped to redraw from outside (a language change).
    pub revision: u64,
}

impl std::fmt::Debug for PinPane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PinPane").field("pin", &self.pin).field("size", &self.size).field("opacity", &self.opacity).finish_non_exhaustive()
    }
}

impl PinPane {
    pub fn emit(&self, event: PinEvent) {
        if let Some(listener) = &self.listener {
            listener(self.pin, event);
        }
    }
}

/// The pointer's travel since the press in points, y down. Rune keeps it right while the
/// window moves under the pointer (`Drag::dx` after the host's `window_moved`).
fn travel(d: &Drag) -> (f64, f64) {
    (f64::from(d.dx), f64::from(d.dy))
}

/// A resize strip along an edge or at a corner.
fn edge(sx: i8, sy: i8, cursor: Cursor) -> El {
    el().hit().cursor(cursor).on_drag(move |s: &mut PinPane, d: &mut Drag, _| {
        if d.phase == Phase::Down {
            s.emit(PinEvent::Pressed);
        }
        let (dx, dy) = travel(d);
        s.emit(PinEvent::Resized { sx, sy, dx, dy, ended: d.phase == Phase::Up });
    })
}

pub fn view(p: &PinPane, cx: &mut Cx<PinPane>) -> El {
    let root = el().w_full().h_full().dir(Direction::Ltr);
    if p.pin == 0 || p.size.0 <= 0.0 {
        return root;
    }
    let t = Theme::from_cx(cx);
    let (w, h) = (p.size.0 as f32, p.size.1 as f32);
    let m = SHADOW_MARGIN as f32;
    let image = p.picture.as_ref().map(|px| el().w_full().h_full().pixels(px));
    let mut pin = Elevation::FLOATING
        .apply(el())
        .key("pin.content")
        .absolute(m, m)
        .size(w, h)
        .role("image")
        .label(model::window_title())
        .hit()
        .on_hover_change(|s: &mut PinPane, hovering, _| {
            s.hovering = hovering;
            s.emit(PinEvent::Hover(hovering));
        })
        .on_drag(|s: &mut PinPane, d: &mut Drag, _| {
            if d.phase == Phase::Down {
                s.emit(PinEvent::Pressed);
            }
            let (dx, dy) = travel(d);
            s.emit(PinEvent::Moved { dx, dy, ended: d.phase == Phase::Up });
        })
        .on_wheel(|s: &mut PinPane, e: WheelEvent, _| {
            // A wheel's notches count as lines, as AppKit's `scrollingDeltaY` gives them.
            let units = if e.precise { f64::from(e.dy) } else { f64::from(e.ticks.unwrap_or(e.dy)) };
            s.emit(PinEvent::Scrolled { amount: model::scroll_amount(units, e.precise), option: e.mods.alt });
            true
        })
        .on_magnify(|s: &mut PinPane, e: MagnifyEvent, _| {
            s.emit(PinEvent::Magnified(f64::from(e.delta)));
            true
        })
        .on_secondary_press(|s: &mut PinPane, at: PointerPress, tx: &mut Tx| {
            tx.popup_menu(model::menu(s.opacity), at, |s: &mut PinPane, picked, _| {
                if let Some(choice) = picked.and_then(MenuChoice::from_id) {
                    s.emit(PinEvent::Menu(choice));
                }
            });
        });
    if let Some(image) = image {
        pin = pin.child(image);
    }
    pin = pin.child(el().absolute(0.0, 0.0).w_full().h_full().border(1.0, t.c(Role::ImageOutline)).a11y_hidden());
    // Edges, then corners over them.
    let (e, c) = (EDGE, 2.0 * EDGE);
    pin = pin
        .child(edge(-1, 0, Cursor::ResizeEw).absolute(0.0, c).size(e, (h - 2.0 * c).max(0.0)))
        .child(edge(1, 0, Cursor::ResizeEw).absolute(w - e, c).size(e, (h - 2.0 * c).max(0.0)))
        .child(edge(0, -1, Cursor::ResizeNs).absolute(c, 0.0).size((w - 2.0 * c).max(0.0), e))
        .child(edge(0, 1, Cursor::ResizeNs).absolute(c, h - e).size((w - 2.0 * c).max(0.0), e))
        .child(edge(-1, -1, Cursor::ResizeNwse).absolute(0.0, 0.0).size(c, c))
        .child(edge(1, 1, Cursor::ResizeNwse).absolute(w - c, h - c).size(c, c))
        .child(edge(1, -1, Cursor::ResizeNesw).absolute(w - c, 0.0).size(c, c))
        .child(edge(-1, 1, Cursor::ResizeNesw).absolute(0.0, h - c).size(c, c));
    if p.hovering {
        // Chrome, not picture: the corner the language starts from.
        let x = if cornermark_l10n::is_right_to_left() { w - CLOSE_INSET - CLOSE_SIDE } else { CLOSE_INSET };
        let close = IconButton::new(CardAction::Close.symbol(), CardAction::Close.title())
            .tone(IconTone::Overlay)
            .side(CLOSE_SIDE)
            .build(t)
            .key(CardAction::Close.key())
            .on_press(|s: &mut PinPane| s.emit(PinEvent::Close));
        pin = pin.child(el().absolute(x, CLOSE_INSET).child(close));
    }
    root.child(pin.opacity(p.opacity as f32))
}

/// A pin for previews and snapshots: the first synthetic golden display (600 × 400) at 50%.
pub fn preview_pane() -> PinPane {
    let image = cornermark_capture::synthetic::golden_displays()[0].image.clone();
    PinPane {
        pin: 1,
        picture: Some(Pixels::from_shared(image.width(), image.height(), image.shared())),
        size: (f64::from(image.width()) / 2.0, f64::from(image.height()) / 2.0),
        opacity: 1.0,
        hovering: false,
        listener: None,
        revision: 0,
    }
}

/// A named state of the pin, for `--scene`.
pub type Scene = (&'static str, fn(&mut PinPane));

pub const SCENES: &[Scene] = &[("pin", |_| {}), ("pin-hover", |p| p.hovering = true), ("pin-faded", |p| p.opacity = 0.5)];

/// The pin alone, headless (`cornermark --pin --snap x.png --scene pin-hover`).
pub fn preview_app() -> rune::App<PinPane> {
    cornermark_design::register_fonts();
    let pane = preview_pane();
    let size = ((pane.size.0 + 2.0 * SHADOW_MARGIN) as f32, (pane.size.1 + 2.0 * SHADOW_MARGIN) as f32);
    let spec =
        rune::AppSpec { families: cornermark_design::FAMILIES, scenes: SCENES, ..rune::AppSpec::new("Pin", size, preview_pane, view) };
    rune::App::new(spec)
}
