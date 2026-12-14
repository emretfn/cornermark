//! Spacing, sizes, radii, type, elevation and motion (`DESIGN.md`, Swift `DS`).

use rune::TextStyle;

/// The four-based spacing scale, with 2 and 6 for tight toolbars.
pub mod space {
    pub const S2: f32 = 2.0;
    pub const S4: f32 = 4.0;
    pub const S6: f32 = 6.0;
    pub const S8: f32 = 8.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S24: f32 = 24.0;
    pub const S32: f32 = 32.0;
    pub const ALL: [f32; 8] = [S2, S4, S6, S8, S12, S16, S24, S32];
}

/// Control heights and glyph point sizes.
pub mod size {
    /// Property bar controls.
    pub const CONTROL_SMALL: f32 = 22.0;
    /// Standard control, tool button.
    pub const CONTROL: f32 = 28.0;
    /// Capture toolbar button.
    pub const CONTROL_LARGE: f32 = 36.0;
    /// The large Quick Access card's buttons.
    pub const CONTROL_XLARGE: f32 = 44.0;
    pub const ICON_SMALL: f32 = 12.0;
    pub const ICON: f32 = 14.0;
    pub const ICON_LARGE: f32 = 16.0;
    pub const ICON_XLARGE: f32 = 20.0;
    /// A small round mark: an option that is off in a grid of choices.
    pub const DOT: f32 = 3.0;
}

/// Corner radii. Nested surfaces use [`concentric`]: outer = inner + padding.
pub mod radius {
    /// Small badge, key cap.
    pub const XS: f32 = 4.0;
    /// Small control.
    pub const SM: f32 = 6.0;
    /// Control, tool button.
    pub const MD: f32 = 8.0;
    /// HUD bar (8 + 4 padding), small card.
    pub const LG: f32 = 12.0;
    /// Panel, Quick Access card.
    pub const XL: f32 = 16.0;

    pub const fn concentric(inner: f32, padding: f32) -> f32 {
        inner + padding
    }
}

/// A control's size: small, regular or large, each with its height and glyph size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ComponentSize {
    Small,
    #[default]
    Regular,
    Large,
}

impl ComponentSize {
    pub const ALL: [ComponentSize; 3] = [ComponentSize::Small, ComponentSize::Regular, ComponentSize::Large];

    pub const fn height(self) -> f32 {
        match self {
            ComponentSize::Small => size::CONTROL_SMALL,
            ComponentSize::Regular => size::CONTROL,
            ComponentSize::Large => size::CONTROL_LARGE,
        }
    }

    pub const fn icon_size(self) -> f32 {
        match self {
            ComponentSize::Small => size::ICON_SMALL,
            ComponentSize::Regular => size::ICON,
            ComponentSize::Large => size::ICON_LARGE,
        }
    }

    /// The corner a control of this size takes: small controls are a step rounder than their size.
    pub const fn radius(self) -> f32 {
        match self {
            ComponentSize::Small => radius::SM,
            _ => radius::MD,
        }
    }
}

/// The type scale: Inter, readouts in IBM Plex Mono ([`crate::FAMILIES`]); no added tracking and
/// no all-caps style (that breaks Turkish i/İ). Weights: regular 400, medium 500, semibold 600.
pub mod text {
    use super::TextStyle;

    /// Window and empty-state title.
    pub const TITLE: TextStyle = TextStyle::new(20.0, 600.0).lh(26.0);
    /// Section heading.
    pub const HEADING: TextStyle = TextStyle::new(15.0, 600.0).lh(20.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
    /// Emphasised body, button.
    pub const BODY_STRONG: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
    /// Control label.
    pub const LABEL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);
    /// Helper text.
    pub const CAPTION: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0);
    /// Small group title.
    pub const CAPTION_STRONG: TextStyle = TextStyle::new(11.0, 600.0).lh(14.0);
    /// Sizes, coordinates, zoom: monospaced.
    pub const READOUT: TextStyle = TextStyle::new(11.0, 500.0).lh(14.0).mono();
    /// The height while scrolling capture: monospaced.
    pub const READOUT_LARGE: TextStyle = TextStyle::new(20.0, 600.0).lh(26.0).mono();
    /// The countdown, in Inter like all text (DESIGN.md "Tipografi").
    pub const NUMERAL: TextStyle = TextStyle::new(96.0, 600.0).lh(96.0);
}

/// One shadow of an elevation pair: offset down, blur (2σ, like `NSShadow.shadowBlurRadius`) and
/// black's alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLayer {
    pub offset_y: f32,
    pub blur: f32,
    pub alpha: f32,
}

/// Depth: a contact and an ambient shadow, and a light line along the top edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elevation {
    pub contact: ShadowLayer,
    pub ambient: ShadowLayer,
    /// White's alpha in the 1pt line along the top edge; 0 for none.
    pub highlight_alpha: f32,
}

impl Elevation {
    /// Menu, small card.
    pub const RAISED: Elevation = Elevation {
        contact: ShadowLayer { offset_y: 1.0, blur: 2.0, alpha: 0.12 },
        ambient: ShadowLayer { offset_y: 2.0, blur: 6.0, alpha: 0.10 },
        highlight_alpha: 0.0,
    };
    /// Capture bar, HUD.
    pub const HUD: Elevation = Elevation {
        contact: ShadowLayer { offset_y: 1.0, blur: 3.0, alpha: 0.30 },
        ambient: ShadowLayer { offset_y: 8.0, blur: 24.0, alpha: 0.35 },
        highlight_alpha: 0.10,
    };
    /// Quick Access card, pins.
    pub const FLOATING: Elevation = Elevation {
        contact: ShadowLayer { offset_y: 2.0, blur: 4.0, alpha: 0.25 },
        ambient: ShadowLayer { offset_y: 12.0, blur: 32.0, alpha: 0.40 },
        highlight_alpha: 0.12,
    };

    /// Puts both shadows (ambient under contact) and the top light on `el`.
    pub fn apply(self, el: rune::El) -> rune::El {
        let shadow = |l: ShadowLayer| rune::Shadow {
            x: 0.0,
            y: l.offset_y,
            blur: l.blur,
            spread: 0.0,
            color: rune::Color { r: 0.0, g: 0.0, b: 0.0, a: l.alpha },
            inset: false,
        };
        let mut el = el.box_shadow(shadow(self.ambient)).box_shadow(shadow(self.contact));
        if self.highlight_alpha > 0.0 {
            // A 1pt light line inside the top edge.
            let white = rune::Color { r: 1.0, g: 1.0, b: 1.0, a: self.highlight_alpha };
            el = el.box_shadow(rune::Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: white, inset: true });
        }
        el
    }
}

/// Durations, curves and scales. Frequent work gets no motion; motion belongs to rare moments and
/// press feedback. With Reduce Motion, position and scale give way to opacity alone.
pub mod motion {
    /// Press feedback.
    pub const PRESS: f32 = 0.10;
    /// Hover, colour, exit.
    pub const FAST: f32 = 0.15;
    /// Popover, tooltip.
    pub const BASE: f32 = 0.20;
    /// Quick Access entrance; the upper limit.
    pub const SLOW: f32 = 0.30;
    /// Entering and leaving: cubic Bézier control points.
    pub const EASE_OUT: [f32; 4] = [0.23, 1.0, 0.32, 1.0];
    /// Moving on screen.
    pub const EASE_IN_OUT: [f32; 4] = [0.77, 0.0, 0.175, 1.0];
    /// A pressed button.
    pub const PRESS_SCALE: f32 = 0.96;
    /// Where an entrance starts: never from zero.
    pub const ENTER_SCALE: f32 = 0.96;
}
