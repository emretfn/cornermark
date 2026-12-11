//! The components (`DESIGN.md`, "Bileşenler"). Each is a builder whose `build` returns a Rune
//! element. Components that are one control return it bare, so the caller adds its handler with
//! `.on_press(..)`, `.key(..)` and so on; components with several pickable parts take the handler
//! in `build`.
//!
//! Interaction follows the one state model: a component reads its look for an
//! [`InteractionState`] from [`crate::look`]. Live, the look for hover and press is handed to Rune
//! as hover and press styles, so the pointer changes the paint without a view run; `.state(..)`
//! pins one state instead, for the gallery and tests.

mod button;
mod controls;
mod parts;
mod segments;
mod select;
mod slider;

pub use button::{Button, IconButton};
pub use controls::{Checkbox, PositionGrid, SidebarItem, TextInput};
pub use parts::{Badge, ImageWell, KeyCaps, Separator, Surface, key_label, label};
pub use segments::{SegmentStyle, Segments, Tracking};
pub use select::{OpenedBy, Select, SelectItem, SelectKey, SelectOutcome, SelectState, place_menu};
pub use slider::{Slider, SliderStyle};

use rune::{Color, El};

use crate::look::{InteractionState, Look};
use crate::{Role, Theme, motion};

/// Whether a control is pinned to a state, disabled, or live.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Interaction {
    pub forced: Option<InteractionState>,
    pub disabled: bool,
}

impl Interaction {
    /// The state the control rests in: pinned, disabled, or normal.
    pub fn state(self) -> InteractionState {
        match self.forced {
            Some(s) => s,
            None if self.disabled => InteractionState::Disabled,
            None => InteractionState::Normal,
        }
    }

    /// The pointer drives hover and press.
    pub fn live(self) -> bool {
        self.forced.is_none() && !self.disabled
    }

    pub fn is_disabled(self) -> bool {
        self.state() == InteractionState::Disabled
    }
}

fn color_of(t: Theme, role: Option<Role>) -> Color {
    role.map_or(Color::TRANSPARENT, |r| t.c(r))
}

/// Paints `el`'s fill and 1pt inside border from `look` in the resting state and, live, in hover
/// and press. The element becomes a hover group, so its text and glyphs follow with [`ink`].
pub(crate) fn surface(el: El, t: Theme, i: Interaction, look: impl Fn(InteractionState) -> Look) -> El {
    let rest = look(i.state());
    // Swift redraws a state change at once: no colour springs, and parts that come and go (a
    // check) don't fade.
    let mut el = el.fill(color_of(t, rest.fill)).motion(rune::Spring::NONE).instant_changes();
    let any_border = rest.border.is_some() || (i.live() && (look(InteractionState::Hover).border.is_some()));
    if any_border {
        el = el.border(1.0, color_of(t, rest.border));
    }
    if i.live() {
        let (hover, press) = (look(InteractionState::Hover), look(InteractionState::Pressed));
        el = el.hover_group().hover_fill(color_of(t, hover.fill)).press_fill(color_of(t, press.fill));
        if any_border {
            el = el.hover_border(color_of(t, hover.border)).press_border(color_of(t, press.border));
        }
    }
    el
}

/// Colours text or a glyph inside a [`surface`]: the resting look's role, and live the hover one.
pub(crate) fn ink(el: El, t: Theme, i: Interaction, look: impl Fn(InteractionState) -> Role) -> El {
    let el = el.color(t.c(look(i.state())));
    if i.live() { el.group_color(t.c(look(InteractionState::Hover))) } else { el }
}

/// The press feedback: 96% while pressed, never under Reduce Motion. A pinned pressed state draws
/// it at once, as Swift draws a press.
pub(crate) fn press(el: El, t: Theme, i: Interaction) -> El {
    if i.live() {
        el.press_scale(motion::PRESS_SCALE)
    } else if i.state() == InteractionState::Pressed && !t.reduced_motion {
        el.scale(motion::PRESS_SCALE)
    } else {
        el
    }
}

/// Builder methods shared by every interactive component.
macro_rules! interaction_setters {
    () => {
        /// Pins the look to `state`, for the gallery and tests. A pinned control ignores the pointer.
        pub fn state(mut self, state: $crate::look::InteractionState) -> Self {
            self.interaction.forced = Some(state);
            if state == $crate::look::InteractionState::Disabled {
                self.interaction.disabled = true;
            }
            self
        }

        /// A control that can't be used now: drawn disabled, skipped by focus, read as dimmed.
        pub fn disabled(mut self, disabled: bool) -> Self {
            self.interaction.disabled = disabled;
            self
        }
    };
}
pub(crate) use interaction_setters;
