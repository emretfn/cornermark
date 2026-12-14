//! `Segments`: separate tiles (tools) or one track with a sliding thumb (settings).

use rune::{Curve, Easing, El, Tx, el, row, text};

use super::{Interaction, ink, press};
use crate::glyph::glyph;
use crate::look::{self, InteractionState};
use crate::{ComponentSize, Elevation, Role, Theme, motion, radius, space, text as type_};

/// How the choices look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SegmentStyle {
    /// Separate tiles, the picked one in the accent. For tools.
    #[default]
    Tiles,
    /// One `bgControl` track holding every choice, a raised neutral thumb behind the pick. For
    /// settings.
    Track,
}

/// What a click does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tracking {
    /// One choice is picked.
    #[default]
    SelectOne,
    /// Each tile is an action, nothing stays picked (Rotate, Undo).
    Momentary,
}

enum Content {
    Symbols(Vec<String>),
    Labels,
}

/// A row of choices. Symbol tiles are named by `labels` for tooltips and screen readers.
pub struct Segments {
    content: Content,
    labels: Vec<String>,
    /// Each tile's tooltip, when it says more than its label (AppKit `setToolTip(_:forSegment:)`).
    helps: Vec<String>,
    style: SegmentStyle,
    tracking: Tracking,
    size: ComponentSize,
    quiet: bool,
    selected: Option<usize>,
    dividers: Vec<usize>,
    widths: Vec<f32>,
    forced: Vec<(usize, InteractionState)>,
    disabled: bool,
}

/// The track's inset around its thumb.
const TRACK_PADDING: f32 = space::S2;
/// A divider: 4 clear, the 1pt line 16 tall, 8 clear, after the normal 4pt gap.
const DIVIDER_LENGTH: f32 = space::S16;

impl Segments {
    /// One tile per symbol, `size` square (or `tile_width` wide).
    pub fn symbols(symbols: &[&str], labels: &[&str]) -> Segments {
        assert_eq!(symbols.len(), labels.len(), "one label per symbol");
        Segments::with(Content::Symbols(symbols.iter().map(|s| (*s).to_owned()).collect()), labels, ComponentSize::Regular)
    }

    /// One tile per label: its text plus 12 points each side, small by default.
    pub fn labels(labels: &[&str]) -> Segments {
        Segments::with(Content::Labels, labels, ComponentSize::Small)
    }

    fn with(content: Content, labels: &[&str], size: ComponentSize) -> Segments {
        Segments {
            content,
            labels: labels.iter().map(|s| (*s).to_owned()).collect(),
            helps: Vec::new(),
            style: SegmentStyle::Tiles,
            tracking: Tracking::SelectOne,
            size,
            quiet: false,
            selected: None,
            dividers: Vec::new(),
            widths: Vec::new(),
            forced: Vec::new(),
            disabled: false,
        }
    }

    /// A tooltip per tile, in order, in place of its label.
    pub fn helps(mut self, helps: &[String]) -> Self {
        self.helps = helps.to_vec();
        self
    }

    pub fn style(mut self, style: SegmentStyle) -> Self {
        self.style = style;
        self
    }

    pub fn tracking(mut self, tracking: Tracking) -> Self {
        self.tracking = tracking;
        self
    }

    pub fn size(mut self, size: ComponentSize) -> Self {
        self.size = size;
        self
    }

    /// Symbol tiles rest in `textSecondary`, for groups beside the main tools.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    pub fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Indices that get a 1pt line after them.
    pub fn dividers(mut self, after: &[usize]) -> Self {
        self.dividers = after.to_vec();
        self
    }

    /// Every tile `w` points wide.
    pub fn tile_width(mut self, w: f32) -> Self {
        self.widths = vec![w; self.labels.len()];
        self
    }

    /// Choices that together fill exactly `width`, so a row ends on the edge of the rows around
    /// it: each gets its text's width plus an equal share of the room left (`text_widths` measured
    /// by the caller in [`crate::text::LABEL`]; symbol tracks share equally).
    pub fn fill_width(mut self, width: f32, text_widths: &[f32]) -> Self {
        let n = self.labels.len().max(1) as f32;
        let room = if self.style == SegmentStyle::Track { width - 2.0 * TRACK_PADDING } else { width - (n - 1.0) * space::S4 };
        let texts: Vec<f32> =
            if text_widths.is_empty() { vec![0.0; self.labels.len()] } else { text_widths.iter().map(|w| w.ceil()).collect() };
        let share = ((room - texts.iter().sum::<f32>()) / n).floor().max(0.0);
        let mut widths: Vec<f32> = texts.iter().map(|w| w + share).collect();
        let left = (room - widths.iter().sum::<f32>()).max(0.0);
        if let Some(last) = widths.last_mut() {
            *last += left;
        }
        self.widths = widths;
        self
    }

    /// Pins choice `index` to `state`, for the gallery and tests.
    pub fn segment_state(mut self, index: usize, state: InteractionState) -> Self {
        self.forced.push((index, state));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn tile_width_of(&self, i: usize) -> f32 {
        if let Some(w) = self.widths.get(i) {
            return *w;
        }
        match self.content {
            Content::Symbols(_) => self.size.height(),
            // Without a measured width, the label tile hugs its text with 12 points each side.
            Content::Labels => 0.0,
        }
    }

    /// `on_pick` gets the index clicked: the new pick, or the action of a momentary tile.
    pub fn build<S: 'static>(self, t: Theme, on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static) -> El {
        let track = self.style == SegmentStyle::Track;
        let size = if track { ComponentSize::Regular } else { self.size };
        let n = self.labels.len();
        let momentary = self.tracking == Tracking::Momentary;

        let mut out = row().h(size.height()).center_y();
        out = match (track, momentary) {
            (true, _) => out.role("segmented"),
            (false, true) => out.role("toolbar"),
            (false, false) => out.role("radiogroup"),
        };
        if track {
            out = out.padding(TRACK_PADDING).radius(radius::MD).continuous_corners().fill(t.c(Role::BgControl));
            if let Some(pick) = self.selected {
                // The thumb sits behind the pick. A click slides it there from the old pick, 0.20 s
                // ease-out; keys, code and Reduce Motion move it at once (the press handler makes
                // a key's commit instant, a commit no input caused is instant, and Rune lands
                // frame motion at once under Reduce Motion).
                let x = TRACK_PADDING + (0..pick).map(|i| self.tile_width_of(i)).sum::<f32>();
                let inner = size.height() - 2.0 * TRACK_PADDING;
                let mut thumb = el()
                    .absolute(x, TRACK_PADDING)
                    .size(self.tile_width_of(pick), inner)
                    .radius(radius::SM)
                    .continuous_corners()
                    .test_id("segments-thumb")
                    .frame_motion({
                        let [x1, y1, x2, y2] = motion::EASE_OUT;
                        Curve::tween(motion::BASE, Easing::cubic(x1, y1, x2, y2))
                    })
                    .a11y_hidden();
                thumb = if self.disabled {
                    thumb.fill(t.c(Role::BgControlActive))
                } else {
                    Elevation::RAISED.apply(thumb.fill(t.c(Role::BgControlThumb)))
                };
                out = out.child(thumb);
            }
        } else if !momentary {
            out = out.gap(0.0);
        }

        for i in 0..n {
            let forced = self.forced.iter().find(|(j, _)| *j == i).map(|(_, s)| *s);
            let inter = Interaction { forced, disabled: self.disabled };
            let selected = !momentary && self.selected == Some(i);
            let labelled = matches!(self.content, Content::Labels);
            let quiet = self.quiet;
            let look = move |s| if track { look::segment_track(selected, s) } else { look::segment_tile(selected, s, labelled, quiet) };
            let rest = look(inter.state());
            let tile_h = if track { size.height() - 2.0 * TRACK_PADDING } else { size.height() };
            let width = self.tile_width_of(i);
            let fill = |r: Option<Role>| r.map_or(rune::Color::TRANSPARENT, |r| t.c(r));

            let mut tile = el()
                .h(tile_h)
                .center()
                .radius(if size == ComponentSize::Small { radius::SM } else { radius::MD })
                .continuous_corners()
                .fill(fill(rest.fill))
                .motion(rune::Spring::NONE)
                .instant_changes()
                .label(self.labels[i].clone())
                .help(self.helps.get(i).unwrap_or(&self.labels[i]).clone());
            tile = if width > 0.0 { tile.w(width) } else { tile.px(space::S12) };
            tile = match (track, momentary) {
                (true, _) => tile.role("segment").checked(selected),
                (false, true) => tile.role("button"),
                (false, false) => tile.role("radio").checked(selected),
            };
            if rest.border.is_some() {
                tile = tile.border(1.0, fill(rest.border));
            }
            if inter.live() && !selected {
                tile = tile
                    .hover_group()
                    .hover_fill(fill(look(InteractionState::Hover).fill))
                    .press_fill(fill(look(InteractionState::Pressed).fill));
            } else if inter.live() {
                tile = tile.hover_group();
            }
            let content = match &self.content {
                Content::Symbols(symbols) => glyph(&symbols[i], size.icon_size(), t.c(rest.text)),
                Content::Labels => text(self.labels[i].clone()).font(type_::LABEL).color(t.c(rest.text)).a11y_hidden(),
            };
            tile = tile.child(ink(content, t, inter, move |s| look(s).text));
            tile = press(tile, t, inter);
            tile = if inter.is_disabled() {
                tile.disabled(true)
            } else {
                let pick = on_pick.clone();
                tile.focusable(true).on_press(move |s: &mut S, tx: &mut Tx| {
                    // Only a pointer press slides the thumb; Space or assistive technology moves it at once.
                    if tx.press_point().is_none() {
                        tx.instant();
                    }
                    pick(s, i, tx)
                })
            };
            if !track && i + 1 < n {
                tile = tile.mr(space::S4);
            }
            out = out.child(tile);
            if !track && i + 1 < n && self.dividers.contains(&i) {
                out = out.child(el().w(1.0).h(DIVIDER_LENGTH).ml(space::S4).mr(space::S8).fill(t.c(Role::Separator)).a11y_hidden());
            }
        }
        out
    }
}
