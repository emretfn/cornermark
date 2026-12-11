//! The Cornermark design system (`DESIGN.md`) as Rune components.
//!
//! Two layers, as in Swift: OKLCH primitives (private) and semantic [`Role`]s, which components
//! read through a [`Theme`] (light or dark, Increase Contrast, Reduce Transparency, Reduce
//! Motion). Components only use tokens: no raw colour, font size or radius. [`gallery`] shows
//! them all.

mod color;
mod components;
pub mod gallery;
pub mod glyph;
pub mod look;
mod palette;
mod theme;
mod tokens;

pub use color::{Appearance, Role, Srgb};
pub use components::{
    Badge, Button, Checkbox, IconButton, ImageWell, KeyCaps, OpenedBy, PositionGrid, SegmentStyle, Segments, Select, SelectItem, SelectKey,
    SelectOutcome, SelectState, Separator, SidebarItem, Slider, SliderStyle, Surface, TextInput, Tracking, label, place_menu,
};
pub use theme::Theme;
pub use tokens::{ComponentSize, Elevation, ShadowLayer, motion, radius, size, space, text};

/// The app's faces, `(sans, mono)` for `AppSpec::families`: the platform's UI font, loaded from
/// the system at run time and never bundled. macOS: SF Pro and SF Mono, as the Swift app draws.
/// Windows: Segoe UI Variable and the system monospace (a Windows convention, recorded in
/// `docs/windows-deviations.md`). Elsewhere (tests on Linux only): Rune's Inter.
pub const FAMILIES: (&str, &str) = if cfg!(target_os = "macos") {
    ("system-ui", "ui-monospace")
} else if cfg!(windows) {
    ("Segoe UI Variable", "ui-monospace")
} else {
    ("Inter", "ui-monospace")
};
