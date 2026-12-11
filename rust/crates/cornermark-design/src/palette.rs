//! The primitive layer (`DESIGN.md`, "Katmanlar"): OKLCH ramps converted to sRGB. Only the
//! semantic roles in [`crate::color`] read it; nothing outside the crate does.
//!
//! The conversion is the Swift `Palette.oklch`, step for step, so every role lands on the same
//! sRGB value as in the Swift app: chroma is reduced (24 bisection steps) until the colour fits
//! sRGB, keeping lightness and hue.

use crate::color::Srgb;

/// An OKLCH triple: lightness 0…1, chroma, hue in degrees.
pub(crate) type Lch = (f64, f64, f64);

pub(crate) fn oklch((l, c, h): Lch) -> Srgb {
    let mut rgb = linear_rgb(l, c, h);
    if !in_gamut(rgb) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if in_gamut(linear_rgb(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        rgb = linear_rgb(l, lo, h);
    }
    let encode = |v: f64| {
        let x = v.clamp(0.0, 1.0);
        if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    };
    Srgb { r: encode(rgb[0]), g: encode(rgb[1]), b: encode(rgb[2]), a: 1.0 }
}

fn linear_rgb(l: f64, c: f64, h: f64) -> [f64; 3] {
    let (a, b) = (c * (h * std::f64::consts::PI / 180.0).cos(), c * (h * std::f64::consts::PI / 180.0).sin());
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
}

fn in_gamut(rgb: [f64; 3]) -> bool {
    let e = 1e-4;
    rgb.iter().all(|v| *v >= -e && *v <= 1.0 + e)
}

/// Neutral lightness, steps 1 to 12 (index 0 to 11). Hue 85 keeps the greys warm.
const NEUTRAL_LIGHT_L: [f64; 12] = [0.985, 0.97, 0.945, 0.92, 0.895, 0.865, 0.82, 0.62, 0.60, 0.62, 0.46, 0.22];
const NEUTRAL_DARK_L: [f64; 12] = [0.17, 0.20, 0.235, 0.265, 0.295, 0.33, 0.39, 0.56, 0.58, 0.50, 0.79, 0.95];

/// Neutral step `step` (1…12) of the light or dark ramp.
pub(crate) fn neutral(dark: bool, step: usize) -> Srgb {
    if dark { oklch((NEUTRAL_DARK_L[step - 1], 0.005, 85.0)) } else { oklch((NEUTRAL_LIGHT_L[step - 1], 0.004, 85.0)) }
}

/// One accent or status family for one appearance. Only the accent has a hover step.
pub(crate) struct Ramp {
    pub subtle: Lch,
    pub border: Lch,
    pub solid: Lch,
    pub solid_hover: Option<Lch>,
    pub text: Lch,
    pub on_solid: Lch,
}

/// The families DESIGN.md names: the lemon accent ("Odak") and three statuses.
#[derive(Clone, Copy)]
pub(crate) enum Family {
    Accent,
    Danger,
    Warning,
    Success,
}

const WHITE: Lch = (1.0, 0.0, 0.0);

pub(crate) fn ramp(family: Family, dark: bool) -> Ramp {
    match (family, dark) {
        (Family::Accent, false) => Ramp {
            subtle: (0.955, 0.04, 105.0),
            border: (0.80, 0.09, 105.0),
            solid: (0.90, 0.18, 105.0),
            solid_hover: Some((0.86, 0.18, 105.0)),
            text: (0.50, 0.13, 105.0),
            on_solid: (0.20, 0.01, 105.0),
        },
        (Family::Accent, true) => Ramp {
            subtle: (0.27, 0.05, 105.0),
            border: (0.47, 0.09, 105.0),
            solid: (0.90, 0.18, 105.0),
            solid_hover: Some((0.86, 0.18, 105.0)),
            text: (0.90, 0.11, 105.0),
            on_solid: (0.20, 0.01, 105.0),
        },
        (Family::Danger, false) => Ramp {
            subtle: (0.955, 0.025, 25.0),
            border: (0.82, 0.09, 25.0),
            solid: (0.55, 0.20, 25.0),
            solid_hover: None,
            text: (0.50, 0.17, 25.0),
            on_solid: WHITE,
        },
        (Family::Danger, true) => Ramp {
            subtle: (0.27, 0.06, 25.0),
            border: (0.45, 0.12, 25.0),
            solid: (0.58, 0.19, 25.0),
            solid_hover: None,
            text: (0.76, 0.13, 25.0),
            on_solid: WHITE,
        },
        // DESIGN.md gives warning.solid dark text without a value; Swift reuses the accent's
        // onSolid lightness at the warning hue.
        (Family::Warning, false) => Ramp {
            subtle: (0.955, 0.04, 55.0),
            border: (0.82, 0.10, 55.0),
            solid: (0.72, 0.17, 55.0),
            solid_hover: None,
            text: (0.50, 0.13, 55.0),
            on_solid: (0.20, 0.01, 55.0),
        },
        (Family::Warning, true) => Ramp {
            subtle: (0.27, 0.05, 55.0),
            border: (0.47, 0.10, 55.0),
            solid: (0.76, 0.16, 55.0),
            solid_hover: None,
            text: (0.80, 0.13, 55.0),
            on_solid: (0.20, 0.01, 55.0),
        },
        (Family::Success, false) => Ramp {
            subtle: (0.955, 0.03, 150.0),
            border: (0.82, 0.09, 150.0),
            solid: (0.52, 0.13, 150.0),
            solid_hover: None,
            text: (0.46, 0.11, 150.0),
            on_solid: WHITE,
        },
        (Family::Success, true) => Ramp {
            subtle: (0.26, 0.05, 150.0),
            border: (0.45, 0.09, 150.0),
            solid: (0.55, 0.14, 150.0),
            solid_hover: None,
            text: (0.80, 0.14, 150.0),
            on_solid: WHITE,
        },
    }
}
