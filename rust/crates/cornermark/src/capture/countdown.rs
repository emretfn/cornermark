//! The timer's countdown (Swift `CountdownPanel` + `CountdownView`): large digits on a card in the
//! middle of the display the pointer was on, with "Esc to cancel" under them. It takes the keys so
//! Escape cancels; it is never part of a capture.

use std::sync::Arc;

use cornermark_design::{Elevation, Role, Theme, radius, space, text as type_};
use cornermark_l10n::tr;
use rune::{Cx, Direction, El, Key, KeyEvent, Tx, el, text};

use super::overlay::readout_number;

/// The card's side, in points.
pub const CARD: f32 = 160.0;
/// The transparent margin around the card that holds its shadow.
pub const INSET: f32 = space::S32;
/// The overlay's side: the card and its margin.
pub const SIZE: f32 = CARD + 2.0 * INSET;

/// The countdown overlay's state.
#[derive(Default)]
pub struct Countdown {
    pub remaining: i32,
    /// Hears Escape.
    pub on_escape: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for Countdown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Countdown").field("remaining", &self.remaining).finish_non_exhaustive()
    }
}

/// Where the overlay goes on a display `size` points large: its middle, `[x, y, w, h]` from the
/// display's top-left (Swift centres the panel on the display's frame).
pub fn placement(size: (f64, f64)) -> [f32; 4] {
    let s = f64::from(SIZE);
    [((size.0 - s) / 2.0) as f32, ((size.1 - s) / 2.0) as f32, SIZE, SIZE]
}

pub fn view(s: &Countdown, cx: &mut Cx<Countdown>) -> El {
    let t = Theme::from_cx(cx).dark();
    let rtl = cornermark_l10n::is_right_to_left();
    // Swift draws, from the card's bottom: 16 pt, the hint's line, 8 pt, the digits' line.
    let hint_line = type_::LABEL.line_height;
    let digit_line = type_::NUMERAL.line_height;
    let hint_top = CARD - space::S16 - hint_line;
    let digit_top = hint_top - space::S8 - digit_line;
    let card = Elevation::HUD
        .apply(
            el().key("capture.countdown")
                .size(CARD, CARD)
                .pin(Some(INSET), Some(INSET), None, None)
                .radius(radius::XL)
                .continuous_corners()
                .fill(t.c(Role::BgHud)),
        )
        .child(el().size(CARD, digit_line).pin(Some(0.0), Some(digit_top), None, None).center().child(
            text(readout_number(i64::from(s.remaining))).key("capture.countdown.digits").font(type_::NUMERAL).color(t.c(Role::TextPrimary)),
        ))
        .child(
            el().size(CARD, hint_line)
                .pin(Some(0.0), Some(hint_top), None, None)
                .center()
                .child(text(tr("Esc to cancel")).key("capture.countdown.hint").font(type_::LABEL).color(t.c(Role::TextSecondary))),
        );
    el().w_full().h_full().dir(if rtl { Direction::Rtl } else { Direction::Ltr }).motion(rune::Spring::NONE).instant_changes().child(card)
}

/// Escape cancels; every other key is left alone.
pub fn on_key(s: &mut Countdown, event: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if event.key != Key::Escape {
        return false;
    }
    if let Some(f) = &s.on_escape {
        f();
    }
    true
}

/// The countdown alone, headless (`cornermark --capture-countdown --snap x.png`).
pub fn preview_app() -> rune::App<Countdown> {
    cornermark_design::register_fonts();
    let spec = rune::AppSpec {
        families: cornermark_design::FAMILIES,
        on_key: Some(on_key),
        ..rune::AppSpec::new("Countdown", (SIZE, SIZE), || Countdown { remaining: 3, on_escape: None }, view)
    };
    rune::App::new(spec)
}
