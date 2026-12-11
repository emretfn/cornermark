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
    Badge, Button, Checkbox, IconButton, ImageWell, KeyCaps, PositionGrid, SegmentStyle, Segments, Select, SelectItem, Separator,
    SidebarItem, Slider, SliderStyle, Surface, TextInput, Tracking, label,
};
pub use theme::Theme;
pub use tokens::{ComponentSize, Elevation, ShadowLayer, motion, radius, size, space, text};
