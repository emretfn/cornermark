//! The semantic colour roles (`DESIGN.md`, "Anlamsal roller"): what every component paints with.
//!
//! A role resolves under an [`Appearance`]: light or dark, and Increase Contrast and Reduce
//! Transparency, the way an AppKit dynamic colour resolves under the window's appearance.

use crate::palette::{self, Family, neutral, oklch};

/// A colour in sRGB with straight alpha, components 0…1: what the Swift app's `NSColor` holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Srgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Srgb {
    pub const WHITE: Srgb = Srgb { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const BLACK: Srgb = Srgb { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    pub const fn alpha(self, a: f64) -> Srgb {
        Srgb { a, ..self }
    }

    /// The colour as Rune paints it (Rune colours are linear).
    pub fn to_rune(self) -> rune::Color {
        let d = |v: f64| (if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }) as f32;
        rune::Color { r: d(self.r), g: d(self.g), b: d(self.b), a: self.a as f32 }
    }
}

/// What a colour resolves under: the system settings the Swift app's dynamic colours follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub dark: bool,
    /// Increase Contrast (macOS) or a contrast theme (Windows).
    pub increased_contrast: bool,
    /// Reduce Transparency: the HUD turns opaque.
    pub reduced_transparency: bool,
}

macro_rules! roles {
    ($($(#[$m:meta])* $variant:ident => $name:literal,)*) => {
        /// A semantic colour role, named as in DESIGN.md and the Swift `DS.Color`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Role { $($(#[$m])* $variant,)* }

        impl Role {
            pub const ALL: &'static [Role] = &[$(Role::$variant,)*];

            /// The token name, as DESIGN.md and the Swift code write it (`textSecondary`).
            pub fn name(self) -> &'static str {
                match self { $(Role::$variant => $name,)* }
            }

            pub fn from_name(name: &str) -> Option<Role> {
                match name { $($name => Some(Role::$variant),)* _ => None }
            }
        }
    };
}

roles! {
    /// Window background.
    BgWindow => "bgWindow",
    /// Panel, card, sidebar.
    BgSurface => "bgSurface",
    /// Menu, popover.
    BgRaised => "bgRaised",
    /// Input, well.
    BgSunken => "bgSunken",
    /// Behind the screenshot.
    BgCanvas => "bgCanvas",
    BgControl => "bgControl",
    BgControlHover => "bgControlHover",
    /// Pressed or selected.
    BgControlActive => "bgControlActive",
    /// The raised thumb of a segment track.
    BgControlThumb => "bgControlThumb",
    /// The toolbar floating over the screen: dark at 88%, opaque with Reduce Transparency.
    BgHud => "bgHud",
    /// A strong neutral mark, such as a checked box.
    BgInverse => "bgInverse",
    BgInverseHover => "bgInverseHover",
    OnInverse => "onInverse",
    /// The dimming outside the selection while capturing.
    BgScrim => "bgScrim",
    TextPrimary => "textPrimary",
    TextSecondary => "textSecondary",
    TextDisabled => "textDisabled",
    Separator => "separator",
    BorderSubtle => "borderSubtle",
    Border => "border",
    /// An input's edge, 3:1.
    BorderStrong => "borderStrong",
    /// The edge of a screenshot.
    ImageOutline => "imageOutline",
    SelectionStroke => "selectionStroke",
    SelectionHalo => "selectionHalo",
    AccentSubtle => "accentSubtle",
    AccentBorder => "accentBorder",
    AccentSolid => "accentSolid",
    AccentSolidHover => "accentSolidHover",
    AccentText => "accentText",
    /// Unlabelled accent marks (ring, check, slider fill), 3:1.
    AccentMark => "accentMark",
    AccentWash => "accentWash",
    OnAccent => "onAccent",
    DangerSubtle => "dangerSubtle",
    DangerBorder => "dangerBorder",
    DangerSolid => "dangerSolid",
    DangerText => "dangerText",
    OnDanger => "onDanger",
    WarningSubtle => "warningSubtle",
    WarningBorder => "warningBorder",
    WarningSolid => "warningSolid",
    WarningText => "warningText",
    OnWarning => "onWarning",
    SuccessSubtle => "successSubtle",
    SuccessBorder => "successBorder",
    SuccessSolid => "successSolid",
    SuccessText => "successText",
    OnSuccess => "onSuccess",
}

impl Appearance {
    /// `role` in this appearance, in sRGB.
    pub fn srgb(self, role: Role) -> Srgb {
        use Role::*;
        let d = self.dark;
        let hc = self.increased_contrast;
        // Light and dark take different steps of their own ramps.
        let n = |light: usize, dark: usize| neutral(d, if d { dark } else { light });
        let family = |f: Family, pick: fn(&palette::Ramp) -> palette::Lch| oklch(pick(&palette::ramp(f, d)));
        match role {
            BgWindow => n(1, 2),
            BgSurface => n(2, 3),
            BgRaised => n(1, 4),
            BgSunken => n(3, 1),
            BgCanvas => n(4, 1),
            BgControl => n(3, 5),
            BgControlHover => n(4, 6),
            BgControlActive => n(5, 7),
            BgControlThumb => n(1, 7),
            BgHud => {
                let base = neutral(true, 2);
                if self.reduced_transparency { base } else { base.alpha(0.88) }
            }
            BgInverse => n(12, 12),
            BgInverseHover => n(11, 11),
            OnInverse => n(1, 2),
            BgScrim => Srgb::BLACK.alpha(0.45),
            TextPrimary => n(12, 12),
            TextSecondary if hc => n(12, 12),
            TextSecondary => n(11, 11),
            TextDisabled => n(10, 10),
            Separator | BorderSubtle if hc => n(7, 7),
            Separator | BorderSubtle => n(6, 6),
            Border if hc => n(8, 8),
            Border => n(7, 7),
            BorderStrong => n(8, 8),
            ImageOutline => {
                if d {
                    Srgb::WHITE.alpha(0.10)
                } else {
                    Srgb::BLACK.alpha(0.10)
                }
            }
            SelectionStroke => Srgb::WHITE,
            SelectionHalo => Srgb::BLACK.alpha(0.45),
            AccentSubtle => family(Family::Accent, |r| r.subtle),
            AccentBorder => family(Family::Accent, |r| r.border),
            AccentSolid => family(Family::Accent, |r| r.solid),
            AccentSolidHover => family(Family::Accent, |r| r.solid_hover.unwrap_or(r.solid)),
            AccentText => family(Family::Accent, |r| r.text),
            // Text step in light, solid step in dark.
            AccentMark => family(Family::Accent, if d { |r: &palette::Ramp| r.solid } else { |r: &palette::Ramp| r.text }),
            AccentWash => family(Family::Accent, |r| r.solid).alpha(0.22),
            OnAccent => family(Family::Accent, |r| r.on_solid),
            DangerSubtle => family(Family::Danger, |r| r.subtle),
            DangerBorder => family(Family::Danger, |r| r.border),
            DangerSolid => family(Family::Danger, |r| r.solid),
            DangerText => family(Family::Danger, |r| r.text),
            OnDanger => family(Family::Danger, |r| r.on_solid),
            WarningSubtle => family(Family::Warning, |r| r.subtle),
            WarningBorder => family(Family::Warning, |r| r.border),
            WarningSolid => family(Family::Warning, |r| r.solid),
            WarningText => family(Family::Warning, |r| r.text),
            OnWarning => family(Family::Warning, |r| r.on_solid),
            SuccessSubtle => family(Family::Success, |r| r.subtle),
            SuccessBorder => family(Family::Success, |r| r.border),
            SuccessSolid => family(Family::Success, |r| r.solid),
            SuccessText => family(Family::Success, |r| r.text),
            OnSuccess => family(Family::Success, |r| r.on_solid),
        }
    }

    /// `role` in this appearance, as Rune paints it.
    pub fn color(self, role: Role) -> rune::Color {
        self.srgb(role).to_rune()
    }
}
