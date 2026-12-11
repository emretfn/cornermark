//! `Select`: a field that picks one item of a list, with its own menu instead of the system's.

use rune::{El, Tx, col, el, row, text};

use super::Interaction;
use crate::glyph::glyph;
use crate::look::{self, InteractionState};
use crate::{Role, Theme, radius, size, space, text as type_};

/// One row of a [`Select`]'s menu.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectItem {
    Item { title: String, swatch: Option<crate::Srgb>, enabled: bool },
    Separator,
}

impl SelectItem {
    pub fn new(title: impl Into<String>) -> SelectItem {
        SelectItem::Item { title: title.into(), swatch: None, enabled: true }
    }

    /// An item with a colour sample before its title (Ratio, Color).
    pub fn swatch(title: impl Into<String>, color: crate::Srgb) -> SelectItem {
        SelectItem::Item { title: title.into(), swatch: Some(color), enabled: true }
    }

    fn title(&self) -> Option<&str> {
        match self {
            SelectItem::Item { title, .. } => Some(title),
            SelectItem::Separator => None,
        }
    }
}

const ROW: f32 = size::CONTROL;
const SEPARATOR_ROW: f32 = space::S4 * 2.0 + 1.0;
const PADDING: f32 = space::S6;
const SWATCH: f32 = size::ICON_SMALL;

/// A 28pt `bgControl` field: the picked item's title (and swatch) leading, `chevron.down`
/// trailing. Open, its menu hangs under it, leading edges aligned and at least as wide: opaque
/// `bgRaised`, a `separator` edge, `Radius.lg`, 28pt rows, the highlighted row `bgControl`, the
/// picked item in `bodyStrong` with a trailing check. Screen readers read a pop-up button with
/// its value, expanded while open; the rows are menu items.
pub struct Select {
    label: String,
    items: Vec<SelectItem>,
    selected: usize,
    highlighted: Option<usize>,
    open: bool,
    width: Option<f32>,
    interaction: Interaction,
}

impl Select {
    /// `label` names the field for screen readers (Ratio, Resolution).
    pub fn new(label: impl Into<String>, items: Vec<SelectItem>, selected: usize) -> Select {
        Select { label: label.into(), items, selected, highlighted: None, open: false, width: None, interaction: Interaction::default() }
    }

    /// Whether the menu shows. The caller keeps it in its state and flips it in `on_open`.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The row the keys or pointer are on; the picked one when unset.
    pub fn highlighted(mut self, index: usize) -> Self {
        self.highlighted = Some(index);
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    super::interaction_setters!();

    /// `on_open` gets whether the menu should now show; `on_pick` gets the picked item's index.
    pub fn build<S: 'static>(
        self,
        t: Theme,
        on_open: impl Fn(&mut S, bool, &mut Tx) + Clone + 'static,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let i = self.interaction;
        // Open, the trigger shows pressed.
        let state = if self.open && i.forced.is_none() && !i.disabled { InteractionState::Pressed } else { i.state() };
        let rest = look::select(state);
        let picked = self.items.get(self.selected).cloned();
        let title = picked.as_ref().and_then(|p| p.title().map(str::to_owned)).unwrap_or_default();
        let ink = t.c(rest.text);

        let mut trigger = row()
            .h(size::CONTROL)
            .center_y()
            .px(space::S8)
            .gap(space::S6)
            .radius(radius::MD)
            .continuous_corners()
            .fill(t.c(rest.fill.unwrap_or(Role::BgControl)))
            .role("combobox")
            .label(self.label.clone())
            .help(title.clone())
            .expanded(self.open);
        if let Some(w) = self.width {
            trigger = trigger.w(w);
        }
        if i.live() && !self.open {
            trigger = trigger.hover_fill(t.c(Role::BgControlHover));
        }
        if let Some(SelectItem::Item { swatch: Some(c), .. }) = &picked {
            trigger = trigger.child(el().size(SWATCH, SWATCH).radius(radius::XS / 2.0).fill(c.to_rune()).a11y_hidden());
        }
        trigger = trigger.child(text(title).font(type_::LABEL).color(ink).grow(1.0).truncate().a11y_hidden()).child(glyph(
            "chevron.down",
            size::ICON_SMALL,
            t.c(if state == InteractionState::Disabled { Role::TextDisabled } else { Role::TextSecondary }),
        ));
        if i.is_disabled() {
            return trigger.disabled(true);
        }
        let open = self.open;
        let toggle = on_open.clone();
        trigger = trigger.focusable(true).on_press(move |s: &mut S, tx: &mut Tx| toggle(s, !open, tx));
        if !self.open {
            return trigger;
        }
        let close = on_open.clone();
        col().child(trigger).child(self.menu(t, on_pick, on_open).on_escape(move |s: &mut S, tx: &mut Tx| close(s, false, tx)))
    }

    fn menu<S: 'static>(
        &self,
        t: Theme,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
        on_open: impl Fn(&mut S, bool, &mut Tx) + Clone + 'static,
    ) -> El {
        let highlighted = self.highlighted.unwrap_or(self.selected);
        let mut menu = col()
            .absolute(0.0, size::CONTROL + space::S4)
            .min_w(self.width.unwrap_or(0.0))
            .padding(PADDING)
            .radius(radius::LG)
            .continuous_corners()
            .fill(t.c(Role::BgRaised))
            .border(1.0, t.c(Role::Separator))
            .role("menu")
            .label(self.label.clone());
        // The system's window shadow under a menu panel.
        menu = menu
            .box_shadow(rune::Shadow {
                x: 0.0,
                y: 0.0,
                blur: 1.0,
                spread: 0.0,
                color: rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.12 },
                inset: false,
            })
            .box_shadow(rune::Shadow {
                x: 0.0,
                y: 8.0,
                blur: 24.0,
                spread: 0.0,
                color: rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.22 },
                inset: false,
            });
        for (index, item) in self.items.iter().enumerate() {
            match item {
                SelectItem::Separator => {
                    menu = menu.child(
                        el().h(SEPARATOR_ROW).px(space::S8).center_y().a11y_hidden().child(el().h(1.0).w_full().fill(t.c(Role::Separator))),
                    );
                }
                SelectItem::Item { title, swatch, enabled } => {
                    let picked = index == self.selected;
                    let ink = t.c(if *enabled { Role::TextPrimary } else { Role::TextDisabled });
                    let mut r = row()
                        .h(ROW)
                        .center_y()
                        .px(space::S8)
                        .gap(space::S8)
                        .radius(radius::SM)
                        .continuous_corners()
                        .role("menuitemradio")
                        .checked(picked)
                        .label(title.clone());
                    if index == highlighted && *enabled {
                        r = r.fill(t.c(Role::BgControl));
                    } else if *enabled {
                        r = r.hover_fill(t.c(Role::BgControl));
                    }
                    if let Some(c) = swatch {
                        r = r.child(el().size(SWATCH, SWATCH).radius(radius::XS / 2.0).fill(c.to_rune()).a11y_hidden());
                    }
                    r = r.child(
                        text(title.clone()).font(if picked { type_::BODY_STRONG } else { type_::BODY }).color(ink).grow(1.0).a11y_hidden(),
                    );
                    r = r.child(if picked {
                        glyph("checkmark", size::ICON_SMALL, t.c(Role::TextPrimary))
                    } else {
                        el().size(SWATCH, SWATCH)
                    });
                    if *enabled {
                        let (pick, close) = (on_pick.clone(), on_open.clone());
                        r = r.focusable(true).on_press(move |s: &mut S, tx: &mut Tx| {
                            close(s, false, tx);
                            pick(s, index, tx);
                        });
                    } else {
                        r = r.disabled(true);
                    }
                    menu = menu.child(r);
                }
            }
        }
        menu
    }
}
