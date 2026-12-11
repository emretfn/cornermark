//! The Cornermark design system (`DESIGN.md`) as Rune components.

mod color;
pub mod look;
mod palette;
mod tokens;

pub use color::{Appearance, Role, Srgb};
pub use tokens::{ComponentSize, Elevation, ShadowLayer, motion, radius, size, space, text};
