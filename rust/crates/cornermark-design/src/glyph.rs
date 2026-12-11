//! Glyphs, named after the SF Symbols the Swift app draws.
//!
//! SF Symbols may only be used on Apple platforms, so the port draws its own outlines on both
//! platforms: one catalog of SVG bodies on a 16-point grid, in the symbols' medium weight, tinted
//! with the element's colour. A component asks for a symbol by its SF Symbol name, so screens
//! port their names unchanged; an unknown name draws nothing and is caught by
//! `tests/glyphs.rs`, which lists every name the catalog must hold.

use rune::{El, Icon, icon};

macro_rules! glyphs {
    ($($name:literal => $body:literal,)*) => {
        static CATALOG: &[Icon] = &[$(Icon { name: concat!("cornermark-", $name), view: 16.0, body: $body },)*];
        const NAMES: &[&str] = &[$($name,)*];
    };
}

// Outlines stroke at 1.5 points with round caps and joins (the symbols' medium weight at 14 pt).
glyphs! {
    // Not an SF Symbol: the checkbox's own mark, drawn as a path in Swift (`Checkbox.drawMark`).
    "checkbox.mark" => r#"<path d="M3.84 7.68L6.88 10.88L12.16 4.8" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "checkmark" => r#"<path d="M3.5 8.6L6.6 11.6L12.5 4.6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "chevron.down" => r#"<path d="M3.8 6.1L8 10.2L12.2 6.1" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "chevron.up" => r#"<path d="M3.8 9.9L8 5.8L12.2 9.9" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "chevron.left" => r#"<path d="M10.1 3.8L6 8L10.1 12.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "chevron.right" => r#"<path d="M5.9 3.8L10 8L5.9 12.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "xmark" => r#"<path d="M4 4L12 12M12 4L4 12" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" fill="none"/>"#,
    "camera.viewfinder" => r#"<g stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M1.8 5V3.4C1.8 2.5 2.5 1.8 3.4 1.8H5M11 1.8H12.6C13.5 1.8 14.2 2.5 14.2 3.4V5M14.2 11V12.6C14.2 13.5 13.5 14.2 12.6 14.2H11M5 14.2H3.4C2.5 14.2 1.8 13.5 1.8 12.6V11"/><path d="M4.6 6.6C4.6 6.1 5 5.7 5.5 5.7H6.4L7 4.9H9L9.6 5.7H10.5C11 5.7 11.4 6.1 11.4 6.6V10.2C11.4 10.7 11 11.1 10.5 11.1H5.5C5 11.1 4.6 10.7 4.6 10.2Z"/><circle cx="8" cy="8.3" r="1.3"/></g>"#,
    "viewfinder" => r#"<path d="M1.8 5V3.4C1.8 2.5 2.5 1.8 3.4 1.8H5M11 1.8H12.6C13.5 1.8 14.2 2.5 14.2 3.4V5M14.2 11V12.6C14.2 13.5 13.5 14.2 12.6 14.2H11M5 14.2H3.4C2.5 14.2 1.8 13.5 1.8 12.6V11" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "rectangle.dashed" => r#"<path d="M2 5.5V4.4C2 3.6 2.6 3 3.4 3H4.6M7 3H9M11.4 3H12.6C13.4 3 14 3.6 14 4.4V5.5M14 7.4V8.6M14 10.5V11.6C14 12.4 13.4 13 12.6 13H11.4M9 13H7M4.6 13H3.4C2.6 13 2 12.4 2 11.6V10.5M2 8.6V7.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
    "rectangle" => r#"<rect x="2" y="3.2" width="12" height="9.6" rx="1.6" stroke="currentColor" stroke-width="1.5" fill="none"/>"#,
    "cursorarrow" => r#"<path d="M4 2.2L12.2 9.6L8.4 9.9L10.4 13.9L8.8 14.6L6.9 10.6L4 13.2Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/>"#,
    "arrow.up.right" => r#"<path d="M4 12L12 4M6 4H12V10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "arrow.up.left" => r#"<path d="M12 12L4 4M10 4H4V10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "line.diagonal" => r#"<path d="M3.5 12.5L12.5 3.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" fill="none"/>"#,
    "textformat" => r#"<path d="M1.6 12.4L4.6 4.2L7.6 12.4M2.6 9.8H6.6M12 7.2C13.4 7.2 14.4 8.2 14.4 9.8C14.4 11.4 13.4 12.4 12 12.4C10.6 12.4 9.6 11.4 9.6 9.8C9.6 8.2 10.6 7.2 12 7.2ZM14.4 7.2V12.4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "1.circle" => r#"<g stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"><circle cx="8" cy="8" r="6.2"/><path d="M6.6 6.2L8.3 5V11M6.6 11H10"/></g>"#,
    "pencil" => r#"<path d="M10.6 2.8L13.2 5.4L5.8 12.8L2.6 13.4L3.2 10.2ZM9.2 4.2L11.8 6.8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "crop" => r#"<path d="M4.2 1.6V11.8H14.4M1.6 4.2H11.8V14.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "photo.artframe" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" fill="none"><rect x="1.8" y="2.4" width="12.4" height="11.2" rx="1.4"/><rect x="4" y="4.6" width="8" height="6.8" rx=".6"/><path d="M4 10.4L6.4 8L8.2 9.8L9.4 8.6L12 11.2"/></g>"#,
    "rotate.right" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M9.2 2.2H11.8V4.8"/><path d="M11.8 2.2L10.4 3.6C9.7 3.3 8.9 3.1 8 3.1C5.3 3.1 3.1 5.3 3.1 8"/><rect x="5" y="7.2" width="8.4" height="6.6" rx="1.2"/></g>"#,
    "arrow.left.and.right.righttriangle.left.righttriangle.right" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" fill="none"><path d="M7 3.5L1.8 12.2H7Z"/><path d="M9 3.5L14.2 12.2H9Z"/><path d="M5.5 1.6H10.5" stroke-linecap="round"/></g>"#,
    "arrow.up.and.down.righttriangle.up.righttriangle.down" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" fill="none"><path d="M12.5 7L3.8 1.8V7Z"/><path d="M12.5 9L3.8 14.2V9Z"/><path d="M14.4 5.5V10.5" stroke-linecap="round"/></g>"#,
    "arrow.uturn.backward" => r#"<path d="M5.4 3.6L2.4 6.6L5.4 9.6M2.4 6.6H10C12 6.6 13.6 8.2 13.6 10.2C13.6 12.2 12 13.6 10 13.6H7.6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "arrow.uturn.forward" => r#"<path d="M10.6 3.6L13.6 6.6L10.6 9.6M13.6 6.6H6C4 6.6 2.4 8.2 2.4 10.2C2.4 12.2 4 13.6 6 13.6H8.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
    "gearshape" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><circle cx="8" cy="8" r="2.1"/><path d="M6.9 1.8H9.1L9.5 3.5L10.8 4.2L12.5 3.6L13.6 5.5L12.3 6.7V8.2L13.6 9.5L12.5 11.4L10.8 10.8L9.5 11.6L9.1 13.3H6.9L6.5 11.6L5.2 10.8L3.5 11.4L2.4 9.5L3.7 8.2V6.7L2.4 5.5L3.5 3.6L5.2 4.2L6.5 3.5Z"/></g>"#,
    "command" => r#"<path d="M6 6H10V10H6ZM6 6V4.6C6 3.5 5.1 2.6 4 2.6C2.9 2.6 2 3.5 2 4.6C2 5.7 2.9 6 4 6ZM10 6V4.6C10 3.5 10.9 2.6 12 2.6C13.1 2.6 14 3.5 14 4.6C14 5.7 13.1 6 12 6ZM6 10V11.4C6 12.5 5.1 13.4 4 13.4C2.9 13.4 2 12.5 2 11.4C2 10.3 2.9 10 4 10ZM10 10V11.4C10 12.5 10.9 13.4 12 13.4C13.1 13.4 14 12.5 14 11.4C14 10.3 13.1 10 12 10Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/>"#,
    "rectangle.stack" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><rect x="2" y="6" width="12" height="8" rx="1.4"/><path d="M3.6 3.9H12.4M5.2 1.9H10.8"/></g>"#,
    "doc.on.doc" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" fill="none"><rect x="5.2" y="4.6" width="8.4" height="10" rx="1.4"/><path d="M3.4 11.4H3.2C2.6 11.4 2.2 11 2.2 10.4V2.6C2.2 2 2.6 1.6 3.2 1.6H9C9.6 1.6 10 2 10 2.6V2.8"/></g>"#,
    "exclamationmark.octagon" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M5.4 1.8H10.6L14.2 5.4V10.6L10.6 14.2H5.4L1.8 10.6V5.4Z"/><path d="M8 4.8V8.6M8 11.1V11.2"/></g>"#,
    "exclamationmark.triangle" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M8 2.2L14.4 13.4H1.6Z"/><path d="M8 6.4V9.4M8 11.4V11.5"/></g>"#,
    "checkmark.circle" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><circle cx="8" cy="8" r="6.2"/><path d="M5.2 8.2L7.2 10.2L10.9 5.9"/></g>"#,
    "keyboard" => r#"<g stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"><rect x="1.4" y="3.6" width="13.2" height="8.8" rx="1.4"/><path d="M4 6.2H4.1M6.6 6.2H6.7M9.3 6.2H9.4M11.9 6.2H12M4 8.4H4.1M11.9 8.4H12M5.6 10.4H10.4"/></g>"#,
    "mic.fill" => r#"<rect x="5.6" y="1.4" width="4.8" height="8.4" rx="2.4" fill="currentColor"/><path d="M3.4 7.6C3.4 10.2 5.4 12 8 12C10.6 12 12.6 10.2 12.6 7.6M8 12V14.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" fill="none"/>"#,
    "speaker.wave.2" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M2 6.2H4.4L7.6 3.4V12.6L4.4 9.8H2Z"/><path d="M10 6C10.6 6.6 10.8 7.3 10.8 8C10.8 8.7 10.6 9.4 10 10M12 4.2C13 5.2 13.6 6.6 13.6 8C13.6 9.4 13 10.8 12 11.8"/></g>"#,
    "play.fill" => r#"<path d="M4.6 2.8C4.6 2.2 5.2 1.9 5.7 2.2L13.2 7.3C13.6 7.6 13.6 8.4 13.2 8.7L5.7 13.8C5.2 14.1 4.6 13.8 4.6 13.2Z" fill="currentColor"/>"#,
    "trash" => r#"<g stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M2.4 4H13.6M6.2 4V2.6H9.8V4M3.8 4L4.6 13.4C4.6 13.9 5 14.2 5.4 14.2H10.6C11 14.2 11.4 13.9 11.4 13.4L12.2 4"/></g>"#,
}

/// Every SF Symbol name the catalog draws.
pub fn names() -> &'static [&'static str] {
    NAMES
}

/// The outline for the SF Symbol `name`, if the catalog has it.
pub fn named(name: &str) -> Option<&'static Icon> {
    NAMES.iter().position(|n| *n == name).map(|i| &CATALOG[i])
}

/// The symbol that points the same way in reading order: in a right-to-left language
/// `chevron.right` becomes `chevron.left` and `arrow.uturn.backward` becomes `arrow.uturn.forward`.
/// A name with both sides (`arrow.left.and.right…`) is symmetric and stays (Swift `Glyph.directional`).
pub fn directional(name: &str, rtl: bool) -> String {
    if !rtl {
        return name.to_owned();
    }
    let opposite = |p: &str| match p {
        "left" => Some("right"),
        "right" => Some("left"),
        "backward" => Some("forward"),
        "forward" => Some("backward"),
        _ => None,
    };
    let parts: Vec<&str> = name.split('.').collect();
    let mut sides: Vec<&str> = parts.iter().copied().filter(|p| opposite(p).is_some()).collect();
    sides.sort_unstable();
    sides.dedup();
    if sides.len() != 1 {
        return name.to_owned();
    }
    let flipped = parts.iter().map(|p| opposite(p).unwrap_or(p)).collect::<Vec<_>>().join(".");
    if named(&flipped).is_some() { flipped } else { name.to_owned() }
}

/// The glyph `name`, `point_size` points square, tinted `color`. Hidden from assistive technology:
/// the control that holds it carries the label.
pub fn glyph(name: &str, point_size: f32, color: rune::Color) -> El {
    match named(name) {
        Some(i) => icon(i, point_size).color(color).a11y_hidden(),
        None => rune::el().size(point_size, point_size).a11y_hidden(),
    }
}
