//! What a view draws under: the appearance the colours resolve in, and Reduce Motion.

use rune::{Color, Cx};

use crate::color::{Appearance, Role};

/// The environment a component builds in. Read it once per view run with [`Theme::from_cx`] and
/// hand it to every component's `build`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    pub appearance: Appearance,
    /// Reduce Motion: no press scale, no slide, no growth; opacity alone.
    pub reduced_motion: bool,
}

impl Theme {
    /// The window's appearance and the system's accessibility settings, as Rune reports them
    /// (`--theme dark` and `--prefer increase-contrast,reduce-motion,reduce-transparency` set
    /// them in headless runs).
    pub fn from_cx<S>(cx: &Cx<S>) -> Theme {
        Theme {
            appearance: Appearance {
                dark: cx.system_dark(),
                increased_contrast: cx.system_increased_contrast(),
                reduced_transparency: cx.system_reduced_transparency(),
            },
            reduced_motion: cx.system_reduced_motion(),
        }
    }

    /// `role` in this theme.
    pub fn c(self, role: Role) -> Color {
        self.appearance.color(role)
    }

    /// The same theme, always dark: the HUD, the capture overlay and buttons laid over a
    /// screenshot (Swift gives those views `.darkAqua`).
    pub fn dark(self) -> Theme {
        Theme { appearance: Appearance { dark: true, ..self.appearance }, ..self }
    }

    pub fn is_dark(self) -> bool {
        self.appearance.dark
    }
}
