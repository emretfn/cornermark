//! `Checkbox`, `SidebarItem`, `TextInput` and `PositionGrid`.

use cornermark_l10n::tr;
use rune::{El, TextEdit, Tx, col, el, icon, row, text, text_input};

use super::{Interaction, ink, interaction_setters, press};
use crate::glyph::glyph;
use crate::look::{self, InteractionState};
use crate::{ComponentSize, Role, Theme, radius, size, space, text as type_};

/// The box's check, a control mark rather than an icon: the path Swift's `Checkbox.drawMark`
/// strokes, 2 points wide.
static CHECK_MARK: rune::Icon = rune::Icon {
    name: "cornermark-checkbox-mark",
    view: 16.0,
    body: r#"<path d="M3.84 7.68L6.88 10.88L12.16 4.8" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A 16-point box and its label. On, it is the graphite `bgInverse` with a light check. Add the
/// toggle with `.on_press(..)`.
pub struct Checkbox {
    title: String,
    on: bool,
    size: ComponentSize,
    interaction: Interaction,
}

impl Checkbox {
    pub fn new(title: impl Into<String>, on: bool) -> Checkbox {
        Checkbox { title: title.into(), on, size: ComponentSize::Regular, interaction: Interaction::default() }
    }

    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self
    }

    interaction_setters!();

    pub fn build(self, t: Theme) -> El {
        let i = self.interaction;
        let on = self.on;
        let look = move |s| look::checkbox(on, s);
        let rest = look(i.state());
        let side = size::ICON_LARGE;
        let fill = |r: Option<Role>| r.map_or(rune::Color::TRANSPARENT, |r| t.c(r));

        let mut boxed =
            el().size(side, side).center().radius(radius::XS).continuous_corners().fill(fill(rest.fill)).motion(rune::Spring::NONE);
        if rest.border.is_some() || (!on && i.live()) {
            boxed = boxed.border(1.0, fill(rest.border));
        }
        if i.live() {
            let (hover, pressed) = (look(InteractionState::Hover), look(InteractionState::Pressed));
            boxed = boxed.group_fill(fill(hover.fill)).press_fill(fill(pressed.fill));
        }
        if on {
            boxed = boxed.child(icon(&CHECK_MARK, side).color(t.c(rest.mark)).a11y_hidden());
        }
        let mut b = row()
            .h(self.size.height())
            .center_y()
            .gap(space::S8)
            .hover_group()
            .instant_changes()
            .role("checkbox")
            .checked(on)
            .label(self.title.clone())
            .child(boxed.a11y_hidden());
        if !self.title.is_empty() {
            b = b.child(ink(text(self.title).font(type_::LABEL).a11y_hidden(), t, i, move |s| look(s).text));
        }
        if i.is_disabled() { b.disabled(true) } else { b.focusable(true) }
    }
}

/// A sidebar row: a glyph and a title against the leading edge. Selected, a neutral fill, because a
/// sidebar is navigation. Add the action with `.on_press(..)`.
pub struct SidebarItem {
    symbol: &'static str,
    title: String,
    selected: bool,
    interaction: Interaction,
}

impl SidebarItem {
    pub fn new(symbol: &'static str, title: impl Into<String>) -> SidebarItem {
        SidebarItem { symbol, title: title.into(), selected: false, interaction: Interaction::default() }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    interaction_setters!();

    pub fn build(self, t: Theme) -> El {
        let i = self.interaction;
        let selected = self.selected;
        let look = move |s| look::sidebar_item(selected, s);
        let rest = look(i.state());
        let fill = |r: Option<Role>| r.map_or(rune::Color::TRANSPARENT, |r| t.c(r));
        let mut b = row()
            .h(size::CONTROL)
            .w_full()
            .center_y()
            .px(space::S8)
            .gap(space::S8)
            .radius(radius::MD)
            .continuous_corners()
            .fill(fill(rest.fill))
            .motion(rune::Spring::NONE)
            .instant_changes()
            .role("button")
            .label(self.title.clone())
            .a11y_selected(selected)
            .a11y_value(if selected { tr("Selected") } else { tr("Not selected") });
        if i.live() {
            b = b.hover_group().hover_fill(fill(look(InteractionState::Hover).fill)).press_fill(fill(look(InteractionState::Pressed).fill));
        }
        b = b.child(ink(glyph(self.symbol, size::ICON, t.c(rest.symbol)), t, i, move |s| look(s).symbol)).child(ink(
            text(self.title).font(type_::BODY).truncate().a11y_hidden(),
            t,
            i,
            move |s| look(s).title,
        ));
        let b = press(b, t, i);
        if i.is_disabled() { b.disabled(true) } else { b.focusable(true) }
    }
}

/// A one-line field on a `bgControl` ground: small or regular, proportional or monospaced (sizes),
/// optionally centred. The caller owns the [`TextEdit`].
pub struct TextInput<'a> {
    edit: &'a TextEdit,
    placeholder: String,
    size: ComponentSize,
    monospaced: bool,
    centered: bool,
    interaction: Interaction,
}

impl<'a> TextInput<'a> {
    pub fn new(edit: &'a TextEdit, placeholder: impl Into<String>) -> TextInput<'a> {
        TextInput {
            edit,
            placeholder: placeholder.into(),
            size: ComponentSize::Regular,
            monospaced: false,
            centered: false,
            interaction: Interaction::default(),
        }
    }

    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self
    }

    pub fn monospaced(mut self, on: bool) -> Self {
        self.monospaced = on;
        self
    }

    pub fn centered(mut self, on: bool) -> Self {
        self.centered = on;
        self
    }

    interaction_setters!();

    /// `bind` names where the edits go, such as `|s: &mut State| &mut s.width`.
    pub fn build<S: 'static>(self, t: Theme, bind: impl Fn(&mut S) -> &mut TextEdit + 'static) -> El {
        let disabled = self.interaction.is_disabled();
        let style = if self.monospaced {
            type_::READOUT
        } else if self.size == ComponentSize::Small {
            type_::LABEL
        } else {
            type_::BODY
        };
        let mut field = text_input(self.edit, style)
            .single_line()
            .placeholder(self.placeholder.clone(), t.c(if disabled { Role::TextDisabled } else { Role::TextSecondary }))
            .color(t.c(if disabled { Role::TextDisabled } else { Role::TextPrimary }))
            .w_full()
            .label(self.placeholder);
        if self.centered {
            field = field.align(rune::Align::Center);
        }
        field = if disabled { field.disabled(true) } else { field.on_edit(bind) };
        row()
            .h(self.size.height())
            .w_full()
            .center_y()
            .px(if self.centered { 0.0 } else { space::S8 })
            .radius(radius::SM)
            .continuous_corners()
            .fill(t.c(Role::BgControl))
            .child(field)
    }
}

/// A picker for one of nine places in a picture: a well shaped like the frame holding a 3×3 grid.
/// The grid is a picture of the frame, so its first cell is the top left in every language.
pub struct PositionGrid {
    labels: [String; 9],
    selected: usize,
    forced: Vec<(usize, InteractionState)>,
    disabled: bool,
}

/// A cell, the gap between cells and the well's inset.
pub const CELL: (f32, f32) = (28.0, 20.0);

impl PositionGrid {
    /// `labels` name the nine cells row by row from the top left.
    pub fn new(labels: [String; 9], selected: usize) -> PositionGrid {
        PositionGrid { labels, selected, forced: Vec::new(), disabled: false }
    }

    /// Pins cell `index` to `state`, for the gallery and tests.
    pub fn cell_state(mut self, index: usize, state: InteractionState) -> Self {
        self.forced.push((index, state));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn build<S: 'static>(self, t: Theme, on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static) -> El {
        let gap = space::S4;
        let inset = space::S4;
        let mut well = col()
            .size(3.0 * CELL.0 + 2.0 * gap + 2.0 * inset, 3.0 * CELL.1 + 2.0 * gap + 2.0 * inset)
            .padding(inset)
            .gap(gap)
            .radius(radius::concentric(radius::XS, inset))
            .continuous_corners()
            .fill(t.c(Role::BgSunken))
            .border(1.0, t.c(if self.disabled { Role::BorderSubtle } else { Role::Border }))
            .dir(rune::Direction::Ltr)
            .role("radiogroup");
        for r in 0..3 {
            let mut line = row().gap(gap);
            for c in 0..3 {
                let index = r * 3 + c;
                let forced = self.forced.iter().find(|(i, _)| *i == index).map(|(_, s)| *s);
                let i = Interaction { forced, disabled: self.disabled };
                let on = index == self.selected;
                line = line.child(cell(t, i, on, &self.labels[index], index, on_pick.clone()));
            }
            well = well.child(line);
        }
        well
    }
}

fn cell<S: 'static>(
    t: Theme,
    i: Interaction,
    on: bool,
    label: &str,
    index: usize,
    on_pick: impl Fn(&mut S, usize, &mut Tx) + 'static,
) -> El {
    let state = i.state();
    let disabled = state == InteractionState::Disabled;
    let fill = match (on, state) {
        (true, InteractionState::Disabled) => Some(Role::BgControl),
        (true, _) => Some(Role::AccentSubtle),
        (false, InteractionState::Hover) => Some(Role::BgControlHover),
        (false, InteractionState::Pressed) => Some(Role::BgControlActive),
        _ => None,
    };
    let mut c = el()
        .size(CELL.0, CELL.1)
        .center()
        .radius(radius::XS)
        .continuous_corners()
        .fill(fill.map_or(rune::Color::TRANSPARENT, |r| t.c(r)))
        .motion(rune::Spring::NONE)
        .instant_changes()
        .role("radio")
        .checked(on)
        .label(label.to_owned())
        .help(label.to_owned());
    if on && !disabled {
        c = c.border(1.0, t.c(Role::AccentBorder));
    }
    if i.live() && !on {
        c = c.hover_fill(t.c(Role::BgControlHover)).press_fill(t.c(Role::BgControlActive));
    }
    let mark = if on {
        el().size(CELL.0 / 2.0, CELL.1 / 2.0).radius(radius::XS / 2.0).fill(t.c(if disabled {
            Role::TextDisabled
        } else {
            Role::AccentMark
        }))
    } else {
        el().size(size::DOT, size::DOT).radius(size::DOT / 2.0).fill(t.c(if disabled { Role::TextDisabled } else { Role::TextSecondary }))
    };
    c = c.child(mark.a11y_hidden());
    let c = press(c, t, i);
    if disabled { c.disabled(true) } else { c.focusable(true).on_press(move |s: &mut S, tx: &mut Tx| on_pick(s, index, tx)) }
}
