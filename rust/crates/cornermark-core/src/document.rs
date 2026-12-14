//! The whole editable state of one screenshot (Swift `Document.swift`). A value type: undo history is a stack of these,
//! the project file is its JSON (see `document_json`), and the renderer is a pure function of it plus the asset store.

use std::fmt;

use crate::geometry::{Point, Rect, Size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const fn new(r: f64, g: f64, b: f64, a: f64) -> Rgba {
        Rgba { r, g, b, a }
    }

    pub const fn opaque(r: f64, g: f64, b: f64) -> Rgba {
        Rgba { r, g, b, a: 1.0 }
    }

    pub fn from_hex(hex: u32, alpha: f64) -> Rgba {
        Rgba::new(f64::from((hex >> 16) & 0xFF) / 255.0, f64::from((hex >> 8) & 0xFF) / 255.0, f64::from(hex & 0xFF) / 255.0, alpha)
    }

    pub fn luminance(&self) -> f64 {
        0.299 * self.r + 0.587 * self.g + 0.114 * self.b
    }

    /// Black or white, whichever reads better on top of this color.
    pub fn contrasting(&self) -> Rgba {
        if self.luminance() > 0.6 { Rgba::opaque(0.0, 0.0, 0.0) } else { Rgba::opaque(1.0, 1.0, 1.0) }
    }
}

/// Generates a string-backed enum with Swift's raw values.
macro_rules! raw_enum {
    ($(#[$m:meta])* $name:ident { $($case:ident = $raw:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($case),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$case),+];

            pub fn raw(self) -> &'static str {
                match self { $($name::$case => $raw),+ }
            }

            pub fn from_raw(raw: &str) -> Option<$name> {
                match raw { $($raw => Some($name::$case),)+ _ => None }
            }
        }
    };
}

pub(crate) use raw_enum;

raw_enum!(ArrowStyle { Classic = "classic", Tapered = "tapered", Outline = "outline", Curved = "curved" });
raw_enum!(BlurMode { Smooth = "smooth", Secure = "secure" });
raw_enum!(TextStylePreset {
    Plain = "plain",
    Bold = "bold",
    Outlined = "outlined",
    Pill = "pill",
    Banner = "banner",
    Shadowed = "shadowed",
    Mono = "mono",
});
raw_enum!(BackgroundAlignment { Center = "center", Top = "top", Bottom = "bottom", Left = "left", Right = "right" });
raw_enum!(CaptureKind {
    Area = "area",
    Window = "window",
    Fullscreen = "fullscreen",
    Scrolling = "scrolling",
    Timed = "timed",
    Imported = "imported",
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub color: Rgba,
    pub width: f64,
}

/// An asset's name in the asset store.
pub type AssetId = String;

/// A Foundation UUID: 16 bytes, written uppercase with hyphens.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Uuid(pub u128);

impl Uuid {
    /// Reads `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` in either case, as Foundation's `UUID(uuidString:)` does.
    pub fn parse(s: &str) -> Option<Uuid> {
        let groups: Vec<&str> = s.split('-').collect();
        if groups.iter().map(|g| g.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] {
            return None;
        }
        let hex: String = groups.concat();
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u128::from_str_radix(&hex, 16).ok().map(Uuid)
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let h = format!("{:032X}", self.0);
        write!(f, "{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Every drawable mark. All geometry is in source image pixels, y-down, so crop, rotate and export never have to rewrite
/// annotations.
#[derive(Clone, Debug, PartialEq)]
pub enum AnnotationKind {
    Arrow { from: Point, to: Point, control: Option<Point>, style: ArrowStyle },
    Line { from: Point, to: Point },
    Rect { rect: Rect, filled: bool, corner_radius: f64 },
    Ellipse { rect: Rect, filled: bool },
    Text { origin: Point, string: String, font_size: f64, style: TextStylePreset },
    Counter { center: Point, number: i64, radius: f64 },
    Pencil { points: Vec<Point> },
    Highlighter { points: Vec<Point> },
    Blur { rect: Rect, mode: BlurMode },
    Pixelate { rect: Rect, block_size: i64, seed: u64 },
    Spotlight { rect: Rect },
    Image { rect: Rect, asset: AssetId },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub id: Uuid,
    pub kind: AnnotationKind,
    pub stroke: Stroke,
}

/// Flips first, then clockwise quarter turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Geometry {
    /// Clockwise, 0...3.
    pub quarter_turns: i64,
    pub flip_h: bool,
    pub flip_v: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundFill {
    None,
    Solid(Rgba),
    Gradient(Rgba, Rgba, f64),
    Image {
        asset: AssetId,
    },
    /// 0..<20.
    Builtin {
        index: i64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundStyle {
    pub fill: BackgroundFill,
    pub padding: f64,
    pub alignment: BackgroundAlignment,
    /// Width / height.
    pub aspect_ratio: Option<f64>,
    pub auto_balance: bool,
    pub corner_radius: f64,
    pub shadow: bool,
}

impl Default for BackgroundStyle {
    fn default() -> BackgroundStyle {
        BackgroundStyle {
            fill: BackgroundFill::Builtin { index: 0 },
            padding: 64.0,
            alignment: BackgroundAlignment::Center,
            aspect_ratio: None,
            auto_balance: false,
            corner_radius: 12.0,
            shadow: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub base: AssetId,
    /// Source image size in pixels.
    pub pixel_size: Size,
    /// Pixels per point of the capture, used for export DPI.
    pub point_scale: f64,
    /// In source pixels; None means the full image.
    pub crop: Option<Rect>,
    pub geometry: Geometry,
    pub annotations: Vec<Annotation>,
    pub background: Option<BackgroundStyle>,
    /// Resize at export.
    pub output_scale: f64,
}

impl Document {
    pub fn new(base: impl Into<AssetId>, pixel_size: Size, point_scale: f64) -> Document {
        Document {
            base: base.into(),
            pixel_size,
            point_scale,
            crop: None,
            geometry: Geometry::default(),
            annotations: vec![],
            background: None,
            output_scale: 1.0,
        }
    }

    pub fn source_bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.pixel_size)
    }

    /// Assets this document needs to render: base image, image annotations, image background. Sorted.
    pub fn referenced_assets(&self) -> std::collections::BTreeSet<AssetId> {
        let mut ids = std::collections::BTreeSet::from([self.base.clone()]);
        for a in &self.annotations {
            if let AnnotationKind::Image { asset, .. } = &a.kind {
                ids.insert(asset.clone());
            }
        }
        if let Some(BackgroundStyle { fill: BackgroundFill::Image { asset }, .. }) = &self.background {
            ids.insert(asset.clone());
        }
        ids
    }
}

/// All edits go through this. The editor UI never mutates a Document directly.
#[derive(Clone, Debug, PartialEq)]
pub enum EditCommand {
    Add(Annotation),
    Update(Annotation),
    Remove(Uuid),
    Reorder(Uuid, i64),
    SetCrop(Option<Rect>),
    RotateClockwise,
    FlipHorizontal,
    FlipVertical,
    SetOutputScale(f64),
    SetBackground(Option<BackgroundStyle>),
}
