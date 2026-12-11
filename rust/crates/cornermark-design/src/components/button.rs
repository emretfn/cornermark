//! `Button` and `IconButton`.

use cornermark_l10n::tr;
use rune::{El, el, row, text};

use super::{Interaction, ink, interaction_setters, press, surface};
use crate::glyph::glyph;
use crate::look::{self, ButtonVariant, IconTone, InteractionState, Selection};
use crate::{ComponentSize, Role, Theme, size, space, text as type_};

/// A text button: `primary` (the one filled accent action of a view), `secondary`, `ghost`,
/// `danger`, `dangerGhost`; small, regular or large; an optional leading glyph and a trailing
/// shortcut in the readout face. Add the action with `.on_press(..)` on what `build` returns.
pub struct Button {
    title: String,
    variant: ButtonVariant,
    size: ComponentSize,
    symbol: Option<String>,
    shortcut: Option<String>,
    interaction: Interaction,
}

impl Button {
    pub fn new(title: impl Into<String>) -> Button {
        Button {
            title: title.into(),
            variant: ButtonVariant::default(),
            size: ComponentSize::Regular,
            symbol: None,
            shortcut: None,
            interaction: Interaction::default(),
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self
    }

    /// A glyph before the title (an SF Symbol name from [`crate::glyph`]).
    pub fn symbol(mut self, name: impl Into<String>) -> Self {
        self.symbol = Some(name.into());
        self
    }

    /// The key that does the same thing, written after the title, such as "↩".
    pub fn shortcut(mut self, keys: impl Into<String>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    interaction_setters!();

    pub fn build(self, t: Theme) -> El {
        let i = self.interaction;
        let small = self.size == ComponentSize::Small;
        let style = if small { type_::LABEL } else { type_::BODY_STRONG };
        let pad = if small { space::S12 } else { space::S16 };
        let lead = if self.symbol.is_some() { pad - 2.0 } else { pad };
        let gap = if small { space::S4 } else { space::S6 };
        let variant = self.variant;
        let text_role = move |s: InteractionState| variant.look(s).text;

        let mut b = row()
            .h(self.size.height())
            .center_y()
            .justify_center()
            .pl(lead)
            .pr(pad)
            .radius(self.size.radius())
            .continuous_corners()
            .role("button")
            .label(self.title.clone());
        b = surface(b, t, i, |s| variant.look(s));
        if let Some(name) = self.symbol {
            let g = glyph(&name, self.size.icon_size(), t.c(text_role(i.state())));
            b = b.child(ink(g, t, i, text_role).mr(gap));
        }
        b = b.child(ink(text(self.title).font(style).a11y_hidden(), t, i, text_role));
        if let Some(keys) = self.shortcut {
            // Key symbols are drawn from the icon set, not the font (`key_label`).
            b = b.child(crate::key_label(t, &keys, type_::READOUT, text_role(i.state())).ml(space::S8));
        }
        finish(press(b, t, i), i)
    }
}

/// Disabled controls drop out of focus and read as dimmed; live ones take focus.
fn finish(el: El, i: Interaction) -> El {
    if i.is_disabled() { el.disabled(true) } else { el.focusable(true) }
}

/// A square glyph button. `plain` sits on a shell surface; `overlay` is circular and always dark,
/// over a screenshot; `round` is circular on a neutral fill (Play). Selected, it takes the
/// accent, a neutral fill, the inverse graphite tile, or a bordered tile (`selection`). Its label
/// is the tooltip and the spoken name. Add the action with `.on_press(..)`.
pub struct IconButton {
    symbol: String,
    label: String,
    size: ComponentSize,
    tone: IconTone,
    selection: Selection,
    selected: Option<bool>,
    glyph_size: Option<f32>,
    side: Option<f32>,
    marks_selection: bool,
    mark_backdrop: Role,
    slashes_glyph: bool,
    value: Option<String>,
    interaction: Interaction,
}

/// The check's outer size, its ring included, and how far it reaches past the tile.
const MARK_DIAMETER: f32 = 12.0;
/// How far a selected toggle's check reaches past its trailing and bottom edges: a row of them
/// needs a wider gap than this.
pub const MARK_OVERFLOW: f32 = 4.0;

impl IconButton {
    pub fn new(symbol: impl Into<String>, label: impl Into<String>) -> IconButton {
        IconButton {
            symbol: symbol.into(),
            label: label.into(),
            size: ComponentSize::Regular,
            tone: IconTone::Plain,
            selection: Selection::Accent,
            selected: None,
            glyph_size: None,
            side: None,
            marks_selection: false,
            mark_backdrop: Role::BgWindow,
            slashes_glyph: false,
            value: None,
            interaction: Interaction::default(),
        }
    }

    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self
    }

    pub fn tone(mut self, tone: IconTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// A toggle or tool: selected or not. Assistive technology reads it as selected or not.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Replaces the size's glyph size, for a button whose frame its context sets.
    pub fn glyph_size(mut self, points: f32) -> Self {
        self.glyph_size = Some(points);
        self
    }

    /// Replaces the size's side, for a button whose context sets its frame (the Quick Access card's
    /// buttons grow with the card, up to 44 points).
    pub fn side(mut self, points: f32) -> Self {
        self.side = Some(points);
        self
    }

    /// While selected, a small check over the bottom trailing corner, ringed in `backdrop` (the
    /// colour behind the button), so a toggle that is on says it in shape as well as fill.
    pub fn marks_selection(mut self, backdrop: Role) -> Self {
        self.marks_selection = true;
        self.mark_backdrop = backdrop;
        self
    }

    /// A slash across the glyph, cut out of it with the button's fill, for an off state whose
    /// symbol has no slashed form (the keyboard).
    pub fn slashes_glyph(mut self, on: bool) -> Self {
        self.slashes_glyph = on;
        self
    }

    /// What screen readers read as the value in place of "Selected" / "Not selected", such as
    /// a toggle's "Waiting for permission".
    pub fn value(mut self, text: impl Into<String>) -> Self {
        self.value = Some(text.into());
        self
    }

    interaction_setters!();

    pub fn build(self, t: Theme) -> El {
        // A button over a screenshot is always dark.
        let t = if self.tone == IconTone::Overlay { t.dark() } else { t };
        let i = self.interaction;
        let side = self.side.unwrap_or(self.size.height());
        let (tone, selection, selected) = (self.tone, self.selection, self.selected.unwrap_or(false));
        let look = move |s: InteractionState| look::icon_button(tone, selected, selection, s);
        let point = self.glyph_size.unwrap_or(if tone == IconTone::Overlay { size::ICON_SMALL } else { self.size.icon_size() });
        let radius = if tone == IconTone::Plain { self.size.radius() } else { side / 2.0 };

        let mut b = el().size(side, side).center().radius(radius).role("button").label(self.label.clone()).help(self.label);
        if tone == IconTone::Plain {
            b = b.continuous_corners();
        }
        // Swift reads every icon button's value: "Selected" or "Not selected", in the current
        // language, unless the screen worded its own.
        if let Some(sel) = self.selected {
            b = b.a11y_selected(sel);
        }
        b = b.a11y_value(self.value.unwrap_or_else(|| if selected { tr("Selected") } else { tr("Not selected") }));
        b = surface(b, t, i, look);
        let rest = look(i.state());
        // As in Swift, a glyph is drawn as named; a screen that wants it to turn in a right-to-left
        // language names it through `glyph::directional`.
        let symbol = self.symbol.clone();
        b = b.child(ink(glyph(&symbol, point, t.c(rest.text)), t, i, move |s| look(s).text));
        if self.slashes_glyph {
            // Drawn top-left to bottom-right over the glyph: a 4pt cut in the button's fill, then
            // a 1.5pt line in the glyph's colour.
            let length = point * 1.2 * std::f32::consts::SQRT_2;
            let cut = rest.fill.unwrap_or(Role::BgWindow);
            let bar = |w: f32, role: Role| {
                el().absolute((side - length) / 2.0, (side - w) / 2.0)
                    .size(length, w)
                    .radius(w / 2.0)
                    .fill(t.c(role))
                    .rotate(std::f32::consts::FRAC_PI_4)
            };
            b = b.child(bar(space::S4, cut).a11y_hidden()).child(bar(space::S2 - 0.5, rest.text).a11y_hidden());
        }
        if self.marks_selection && selected && !i.is_disabled() {
            let inside = MARK_DIAMETER - MARK_OVERFLOW;
            let ring = 1.5;
            b = b.child(
                el().absolute(side - inside, side - inside)
                    .size(MARK_DIAMETER, MARK_DIAMETER)
                    .radius(MARK_DIAMETER / 2.0)
                    .fill(t.c(self.mark_backdrop))
                    .padding(ring)
                    .a11y_hidden()
                    .child(
                        el().w_full().h_full().center().radius((MARK_DIAMETER - 2.0 * ring) / 2.0).fill(t.c(Role::BgInverse)).child(glyph(
                            "checkmark",
                            6.0,
                            t.c(Role::OnInverse),
                        )),
                    ),
            );
        }
        finish(press(b, t, i), i)
    }
}
