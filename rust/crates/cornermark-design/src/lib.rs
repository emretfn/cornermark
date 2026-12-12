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
    SelectOutcome, SelectState, Separator, SidebarItem, Slider, SliderStyle, Surface, TextInput, Tracking, key_label, label, place_menu,
};
pub use theme::Theme;
pub use tokens::{ComponentSize, Elevation, ShadowLayer, motion, radius, size, space, text};

/// The app's faces, `(sans, mono)` for `AppSpec::families`: the same on macOS and Windows
/// (DESIGN.md "Tipografi"). Inter (400, 500, 600) is the face Rune embeds; IBM Plex Mono, which
/// Rune embeds for the web, ships in this crate (`fonts/`, SIL OFL) and [`register_fonts`] adds
/// it. Neither comes from the system. Scripts Inter has no glyphs for (Arabic, Hebrew, Persian,
/// CJK, Thai, Devanagari, Tamil, Bengali, …) fall back to the system's fonts for that script.
pub const FAMILIES: (&str, &str) = ("Inter", "IBM Plex Mono");

/// IBM Plex Mono Regular, as Rune ships it (`crates/rune/assets`).
static PLEX_MONO: &[u8] = include_bytes!("../fonts/IBMPlexMono-Regular.ttf");

/// Adds the monospaced face to the process's fonts. Call it before building an app or window
/// that uses [`FAMILIES`]; calling it again does nothing.
pub fn register_fonts() {
    rune::text::add_static_font(PLEX_MONO);
}
