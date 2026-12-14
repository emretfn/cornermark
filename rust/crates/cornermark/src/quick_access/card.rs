//! One Quick Access card's overlay (Swift `QuickAccessCardView`, `QuickAccessPanel`): the
//! picture in its well, the size readout under it, and on hover a scrim with the round buttons.
//! The whole card drags out as a PNG file and slides away under a two-finger swipe toward its
//! screen edge. The overlay never takes focus: it takes no keys and only the card takes the
//! pointer, so the app in front keeps its key window.

use std::path::PathBuf;
use std::sync::Arc;

use cornermark_core::geometry::Size;
use cornermark_design::look::IconTone;
use cornermark_design::{Elevation, IconButton, ImageWell, Role, Theme, radius, text as type_};
use cornermark_l10n::{tr_args, tr_ctx};
use rune::{Cx, Direction, DragItem, DragOutcome, El, GesturePhase, Pixels, WheelEvent, el, row, text};

use super::model::{CardAction, CardLayout, fit};
use crate::capture::overlay::readout_size;

/// Room around the card for its shadow. Only the card takes the pointer; the margin passes
/// clicks on to what is under it.
pub const SHADOW_MARGIN: f64 = 40.0;

/// What a card tells the Quick Access controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardEvent {
    Action(CardAction),
    Hover(bool),
    DragBegan,
    /// The drag ended; `true` when an app took the file.
    DragEnded(bool),
    /// A two-finger scroll step: the fingers' travel and whether they lifted.
    Swipe {
        dx: f64,
        dy: f64,
        ended: bool,
    },
}

/// Hears a card's events: the card's id and the event. Runs on the UI thread.
pub type CardListener = Arc<dyn Fn(u64, CardEvent) + Send + Sync>;

/// Writes card `id`'s picture as a file to drag, and returns its path.
pub type DragFile = Arc<dyn Fn(u64) -> Option<PathBuf> + Send + Sync>;

/// A card overlay's state. An overlay is reused for later cards once its card closes.
#[derive(Default)]
pub struct CardPane {
    /// The card shown; 0 while the overlay is free.
    pub card: u64,
    pub thumbnail: Option<Pixels>,
    pub thumbnail_size: (u32, u32),
    /// The picture's size in pixels, which the readout states.
    pub pixel_size: (u32, u32),
    /// The card's size in points (the overlay adds the shadow margin).
    pub size: (f64, f64),
    pub actions: &'static [CardAction],
    pub hovering: bool,
    /// 1 at rest; lower while a swipe slides the card away.
    pub alpha: f64,
    pub listener: Option<CardListener>,
    pub drag_file: Option<DragFile>,
    /// Bumped to redraw from outside (a language change).
    pub revision: u64,
}

impl std::fmt::Debug for CardPane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardPane")
            .field("card", &self.card)
            .field("size", &self.size)
            .field("hovering", &self.hovering)
            .finish_non_exhaustive()
    }
}

impl CardPane {
    fn emit(&self, event: CardEvent) {
        if let Some(listener) = &self.listener {
            listener(self.card, event);
        }
    }

    /// The readout: the picture's size in pixels (Swift `card.info`).
    pub fn info(&self) -> String {
        readout_size(f64::from(self.pixel_size.0), f64::from(self.pixel_size.1))
    }

    /// What assistive technology reads for the card: "Capture, 1280 × 800".
    pub fn spoken(&self) -> String {
        tr_args("{kind}, {details}", &[("kind", tr_ctx("Capture", "item kind").into()), ("details", self.info().into())])
    }

    /// The overlay's size for this card.
    pub fn overlay_size(&self) -> (f32, f32) {
        ((self.size.0 + 2.0 * SHADOW_MARGIN) as f32, (self.size.1 + 2.0 * SHADOW_MARGIN) as f32)
    }
}

fn at(r: [f64; 4]) -> El {
    el().absolute(r[0] as f32, r[1] as f32).size(r[2] as f32, r[3] as f32)
}

pub fn view(p: &CardPane, cx: &mut Cx<CardPane>) -> El {
    let root = el().w_full().h_full().dir(Direction::Ltr);
    if p.card == 0 || p.size.0 <= 0.0 {
        return root;
    }
    let t = Theme::from_cx(cx);
    let rtl = cornermark_l10n::is_right_to_left();
    let layout = CardLayout::new(Size::new(p.size.0, p.size.1), p.actions, rtl);
    let area = layout.image_area;
    let m = SHADOW_MARGIN as f32;

    let picture = p.thumbnail.as_ref().map(|px| {
        let f = fit(p.thumbnail_size, [0.0, 0.0, area[2], area[3]]);
        el().size(f[2] as f32, f[3] as f32).pixels(px)
    });
    let mut card = Elevation::FLOATING
        .apply(el())
        .key("quickaccess.card")
        .absolute(m, m)
        .size(p.size.0 as f32, p.size.1 as f32)
        .radius(radius::XL)
        .continuous_corners()
        .fill(t.c(Role::BgSurface))
        .opacity(p.alpha as f32)
        .role("group")
        .label(p.spoken())
        .hit()
        .child(at(area).child(ImageWell::new(picture).build(t).w_full().h_full()))
        .on_hover_change(|s: &mut CardPane, hovering, _| {
            s.hovering = hovering;
            s.emit(CardEvent::Hover(hovering));
        })
        // A double click opens the picture in the editor (Swift `openAction`).
        .on_double_press(|s: &mut CardPane| s.emit(CardEvent::Action(CardAction::Annotate)))
        .drag_out(|s: &CardPane| {
            let file = s.drag_file.as_ref().and_then(|f| f(s.card))?;
            Some(DragItem::new().file(file))
        })
        .on_drag_start(|s: &mut CardPane, _| s.emit(CardEvent::DragBegan))
        .on_drag_end(|s: &mut CardPane, outcome, _| {
            let dropped = matches!(outcome, DragOutcome::Copied | DragOutcome::Moved | DragOutcome::Linked);
            s.emit(CardEvent::DragEnded(dropped));
        })
        .on_wheel(|s: &mut CardPane, e: WheelEvent, _| {
            // A mouse wheel's notches and momentum after the fingers lift never swipe.
            if !e.precise || e.momentum {
                return e.momentum;
            }
            let ended = e.phase == GesturePhase::Ended;
            s.emit(CardEvent::Swipe { dx: f64::from(e.dx), dy: f64::from(e.dy), ended });
            true
        });
    if p.hovering {
        card = card.child(at(area).radius(radius::MD).continuous_corners().fill(t.c(Role::BgScrim)).a11y_hidden());
    }
    let line = layout.info_line;
    // The line starts at the reading side: the right in a right-to-left language.
    card = card.child(
        row()
            .absolute(line[0] as f32, line[1] as f32)
            .size(line[2] as f32, line[3] as f32)
            .dir(if rtl { Direction::Rtl } else { Direction::Ltr })
            .items_center()
            .child(text(p.info()).key("quickaccess.info").font(type_::READOUT).color(t.c(Role::TextSecondary)).truncate().a11y_hidden()),
    );
    if p.hovering {
        for &(action, frame, glyph) in &layout.buttons {
            let button = IconButton::new(action.symbol(), action.title())
                .tone(IconTone::Overlay)
                .side(frame[2] as f32)
                .glyph_size(glyph as f32)
                .build(t)
                .key(action.key())
                .on_press(move |s: &mut CardPane| s.emit(CardEvent::Action(action)));
            card = card.child(el().absolute(frame[0] as f32, frame[1] as f32).child(button));
        }
    }
    // The card's own edge, a 1pt line inside its shape, over the picture's well.
    card = card.child(
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(radius::XL)
            .continuous_corners()
            .border(1.0, t.c(Role::BorderSubtle))
            .a11y_hidden(),
    );
    // A new card springs in from a little smaller (Swift `springIn`: a critically damped spring,
    // stiffness 320, mass 1, while the overlay fades in); keyed by the card, so a reused overlay
    // springs again for the next card.
    root.child(el().key(format!("quickaccess.enter.{}", p.card)).absolute(0.0, 0.0).w_full().h_full().transition(spring_in()).child(card))
}

/// The entrance: from [`motion::ENTER_SCALE`] to full size on a spring of stiffness 320 and
/// critical damping (a 0.35 s response, no bounce); nothing on the way out, where the overlay
/// fades or slides.
fn spring_in() -> rune::Transition {
    let response = std::f32::consts::TAU / 320f32.sqrt();
    let spring = rune::Spring::new(response, 0.0);
    rune::Transition {
        insertion: rune::Effect::scale(cornermark_design::motion::ENTER_SCALE),
        removal: rune::Effect::IDENTITY,
        pop_layout: true,
        springs: rune::SpringPair::new(spring, spring),
    }
}

/// A card for previews and snapshots: the first synthetic golden display (600 × 400) at the medium size.
pub fn preview_pane() -> CardPane {
    let image = cornermark_capture::synthetic::golden_displays()[0].image.clone();
    let thumb = super::model::thumbnail(&image, super::model::THUMBNAIL_PIXELS);
    let size = super::model::layout::card_size(super::model::layout::card_width(crate::settings::Size3::Medium));
    CardPane {
        card: 1,
        thumbnail: Some(Pixels::from_shared(thumb.width(), thumb.height(), thumb.shared())),
        thumbnail_size: (thumb.width(), thumb.height()),
        pixel_size: (image.width(), image.height()),
        size: (size.width, size.height),
        actions: CardAction::offered(None, false),
        hovering: false,
        alpha: 1.0,
        listener: None,
        drag_file: None,
        revision: 0,
    }
}

/// A named state of the card, for `--scene`.
pub type Scene = (&'static str, fn(&mut CardPane));

pub const SCENES: &[Scene] = &[
    ("card", |_| {}),
    ("card-hover", |p| p.hovering = true),
    ("card-large-hover", |p| {
        let size = super::model::layout::card_size(super::model::layout::card_width(crate::settings::Size3::Large));
        p.size = (size.width, size.height);
        p.hovering = true;
    }),
];

/// The card alone, headless (`cornermark --quick-access --snap x.png --scene card-hover`).
pub fn preview_app() -> rune::App<CardPane> {
    cornermark_design::register_fonts();
    let pane = preview_pane();
    let size = pane.overlay_size();
    let spec = rune::AppSpec {
        families: cornermark_design::FAMILIES,
        scenes: SCENES,
        ..rune::AppSpec::new("Quick Access", size, preview_pane, view)
    };
    rune::App::new(spec)
}
