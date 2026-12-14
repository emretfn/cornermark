//! The state model and the look tables (`DESIGN.md`, "Durum modeli"): a component reads its
//! colours from a table keyed on one [`InteractionState`] and its variant, never from parallel
//! flags. The tables are the Swift components' `look`/`appearance` functions, one for one.

use crate::color::Role::{self, *};

/// The one interaction model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InteractionState {
    #[default]
    Normal,
    Hover,
    Pressed,
    Disabled,
}

impl InteractionState {
    pub const ALL: [InteractionState; 4] =
        [InteractionState::Normal, InteractionState::Hover, InteractionState::Pressed, InteractionState::Disabled];

    pub fn name(self) -> &'static str {
        match self {
            InteractionState::Normal => "normal",
            InteractionState::Hover => "hover",
            InteractionState::Pressed => "pressed",
            InteractionState::Disabled => "disabled",
        }
    }
}

use InteractionState::{Disabled, Hover, Normal, Pressed};

/// The colours a control takes in one state. `fill: None` draws nothing behind the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub fill: Option<Role>,
    pub text: Role,
    pub border: Option<Role>,
}

const fn look(fill: Option<Role>, text: Role) -> Look {
    Look { fill, text, border: None }
}

const fn bordered(fill: Option<Role>, text: Role, border: Role) -> Look {
    Look { fill, text, border: Some(border) }
}

/// [`crate::Button`]'s variants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonVariant {
    /// The one filled accent action of a view.
    Primary,
    #[default]
    Secondary,
    Ghost,
    Danger,
    DangerGhost,
}

impl ButtonVariant {
    pub const ALL: [ButtonVariant; 5] =
        [ButtonVariant::Primary, ButtonVariant::Secondary, ButtonVariant::Ghost, ButtonVariant::Danger, ButtonVariant::DangerGhost];

    pub fn look(self, state: InteractionState) -> Look {
        use ButtonVariant::*;
        match (self, state) {
            (Primary, Normal) => look(Some(AccentSolid), OnAccent),
            (Primary, Hover | Pressed) => look(Some(AccentSolidHover), OnAccent),
            (Secondary, Normal) => look(Some(BgControl), TextPrimary),
            (Secondary, Hover) => look(Some(BgControlHover), TextPrimary),
            (Secondary, Pressed) => look(Some(BgControlActive), TextPrimary),
            (Ghost, Normal) => look(None, TextSecondary),
            (Ghost, Hover) => look(Some(BgControlHover), TextPrimary),
            (Ghost, Pressed) => look(Some(BgControlActive), TextPrimary),
            (DangerGhost, Normal) => look(None, DangerText),
            (DangerGhost, Hover | Pressed) => look(Some(DangerSubtle), DangerText),
            (Danger, Normal | Hover | Pressed) => look(Some(DangerSolid), OnDanger),
            (Ghost | DangerGhost, Disabled) => look(None, TextDisabled),
            (_, Disabled) => look(Some(BgControl), TextDisabled),
        }
    }
}

/// [`crate::IconButton`]'s shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconTone {
    /// On a surface of the shell.
    #[default]
    Plain,
    /// Circular and always dark, laid over a screenshot.
    Overlay,
    /// Circular on a neutral fill, the one button a row is built around (Play).
    Round,
}

/// How a selected [`crate::IconButton`] looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Selection {
    /// A tool picks with the accent.
    #[default]
    Accent,
    /// A button that only switches what a panel shows stays neutral.
    Neutral,
    /// A rail's open section: a graphite tile.
    Inverse,
    /// A toggle that keeps its tile while off.
    Tile,
}

pub fn icon_button(tone: IconTone, selected: bool, selection: Selection, state: InteractionState) -> Look {
    if selected && state != Disabled {
        return match selection {
            Selection::Accent => bordered(Some(AccentSubtle), AccentText, AccentBorder),
            Selection::Neutral => look(Some(BgControlActive), TextPrimary),
            Selection::Inverse => look(Some(if state == Normal { BgInverse } else { BgInverseHover }), OnInverse),
            Selection::Tile => bordered(Some(BgControlActive), TextPrimary, BorderStrong),
        };
    }
    if selection == Selection::Tile {
        return match state {
            Normal => look(Some(BgControl), TextSecondary),
            Hover => look(Some(BgControlHover), TextPrimary),
            Pressed => look(Some(BgControlActive), TextPrimary),
            Disabled => look(Some(BgControl), TextDisabled),
        };
    }
    match (tone, state) {
        (IconTone::Plain, Normal) => look(None, TextSecondary),
        (IconTone::Plain, Disabled) => look(None, TextDisabled),
        (IconTone::Overlay, Normal) => look(Some(BgHud), TextPrimary),
        (IconTone::Overlay, Disabled) => look(Some(BgHud), TextDisabled),
        (IconTone::Round, Normal) => look(Some(BgControl), TextPrimary),
        (IconTone::Round, Disabled) => look(Some(BgControl), TextDisabled),
        (_, Hover) => look(Some(BgControlHover), TextPrimary),
        (_, Pressed) => look(Some(BgControlActive), TextPrimary),
    }
}

/// A checkbox's box, mark and label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckboxLook {
    pub fill: Option<Role>,
    pub border: Option<Role>,
    pub mark: Role,
    pub text: Role,
}

pub fn checkbox(on: bool, state: InteractionState) -> CheckboxLook {
    let l = |fill, border, mark, text| CheckboxLook { fill, border, mark, text };
    match (on, state) {
        (true, Disabled) => l(Some(BgControlActive), None, TextDisabled, TextDisabled),
        (false, Disabled) => l(None, Some(Border), TextDisabled, TextDisabled),
        (true, Hover | Pressed) => l(Some(BgInverseHover), None, OnInverse, TextPrimary),
        (true, Normal) => l(Some(BgInverse), None, OnInverse, TextPrimary),
        (false, Normal) => l(Some(BgControl), Some(BorderStrong), OnInverse, TextPrimary),
        (false, Hover) => l(Some(BgControlHover), Some(BorderStrong), OnInverse, TextPrimary),
        (false, Pressed) => l(Some(BgControlActive), Some(BorderStrong), OnInverse, TextPrimary),
    }
}

/// A sidebar row: neutral when selected, because a sidebar is navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarLook {
    pub fill: Option<Role>,
    pub symbol: Role,
    pub title: Role,
}

pub fn sidebar_item(selected: bool, state: InteractionState) -> SidebarLook {
    let l = |fill, symbol, title| SidebarLook { fill, symbol, title };
    if state == Disabled {
        return l(None, TextDisabled, TextDisabled);
    }
    if selected {
        return l(Some(BgControlActive), TextPrimary, TextPrimary);
    }
    match state {
        Normal => l(None, TextSecondary, TextPrimary),
        Hover => l(Some(BgControlHover), TextPrimary, TextPrimary),
        _ => l(Some(BgControlActive), TextPrimary, TextPrimary),
    }
}

/// A tile of [`crate::Segments`] in the `tiles` style. `labelled` tiles and `quiet` symbol tiles
/// rest in `textSecondary`.
pub fn segment_tile(selected: bool, state: InteractionState, labelled: bool, quiet: bool) -> Look {
    if selected {
        // A choice that cannot change keeps its tile, so what is picked still reads while off.
        return if state == Disabled {
            look(Some(BgControl), TextDisabled)
        } else {
            bordered(Some(AccentSubtle), AccentText, AccentBorder)
        };
    }
    match state {
        Normal => look(None, if labelled || quiet { TextSecondary } else { TextPrimary }),
        Hover => look(Some(BgControlHover), TextPrimary),
        Pressed => look(Some(BgControlActive), TextPrimary),
        Disabled => look(None, TextDisabled),
    }
}

/// A choice on a [`crate::Segments`] track draws only its label; the thumb is drawn once.
pub fn segment_track(selected: bool, state: InteractionState) -> Look {
    match state {
        Disabled => look(None, TextDisabled),
        Hover | Pressed => look(None, TextPrimary),
        Normal => look(None, if selected { TextPrimary } else { TextSecondary }),
    }
}

/// [`crate::Select`]'s trigger (open = pressed).
pub fn select(state: InteractionState) -> Look {
    match state {
        Normal => look(Some(BgControl), TextPrimary),
        Hover => look(Some(BgControlHover), TextPrimary),
        Pressed => look(Some(BgControlActive), TextPrimary),
        Disabled => look(Some(BgControl), TextDisabled),
    }
}

/// [`crate::Badge`]'s tones. A badge always carries a symbol, so state never rides on colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Danger,
    Warning,
    Success,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Neutral, Tone::Accent, Tone::Danger, Tone::Warning, Tone::Success];

    /// Fill, border and text.
    pub fn look(self) -> (Role, Role, Role) {
        match self {
            Tone::Neutral => (BgControl, Border, TextSecondary),
            Tone::Accent => (AccentSubtle, AccentBorder, AccentText),
            Tone::Danger => (DangerSubtle, DangerBorder, DangerText),
            Tone::Warning => (WarningSubtle, WarningBorder, WarningText),
            Tone::Success => (SuccessSubtle, SuccessBorder, SuccessText),
        }
    }
}

/// [`crate::Surface`]'s styles: the backgrounds of bars, cards and panels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SurfaceStyle {
    /// The always-dark bar floating over the screen.
    Hud,
    /// Menu, small card.
    Raised,
    /// Quick Access card, pin.
    Floating,
    /// A panel inside a window; floating windows get their shadow from the system.
    #[default]
    Panel,
}

/// What a [`SurfaceStyle`] draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceLook {
    pub elevation: Option<crate::Elevation>,
    pub fill: Role,
    pub radius: f32,
    pub border: Role,
}

impl SurfaceStyle {
    pub const ALL: [SurfaceStyle; 4] = [SurfaceStyle::Hud, SurfaceStyle::Raised, SurfaceStyle::Floating, SurfaceStyle::Panel];

    pub fn look(self) -> SurfaceLook {
        use crate::{Elevation, radius};
        match self {
            SurfaceStyle::Hud => SurfaceLook { elevation: Some(Elevation::HUD), fill: BgHud, radius: radius::LG, border: Border },
            SurfaceStyle::Raised => {
                SurfaceLook { elevation: Some(Elevation::RAISED), fill: BgRaised, radius: radius::MD, border: BorderSubtle }
            }
            SurfaceStyle::Floating => {
                SurfaceLook { elevation: Some(Elevation::FLOATING), fill: BgRaised, radius: radius::XL, border: BorderSubtle }
            }
            SurfaceStyle::Panel => SurfaceLook { elevation: None, fill: BgSurface, radius: radius::XL, border: BorderSubtle },
        }
    }
}
