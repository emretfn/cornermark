//! The editor's tools (Swift `EditorTool`, `ToolRegistry`, `ToolStyle`, `Palette`).
//!
//! **Seam for E3–E4.** Every Swift tool is listed here in Swift's order, with its title, icon,
//! key, input model, property-bar controls, base style and the function that builds its
//! annotation from a gesture.
//! [`Tool::available`] says which ones this port offers yet: the toolbar shows only those, and
//! their keys are the only ones that answer. A new tool is one `spec` entry (its `build`), one
//! `available` line, and, for an input model other than `Drag`, a branch in
//! `model::EditorModel::press`.

use cornermark_core::document::{AnnotationKind, ArrowStyle, BlurMode, Rgba, Stroke, TextStylePreset};
use cornermark_core::geometry::{Point, Rect};
use cornermark_l10n::{LocalizedText, tr_key};

/// Swift `EditorTool`, in its order (the toolbar's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Arrow,
    Line,
    Rect,
    FilledRect,
    Ellipse,
    FilledEllipse,
    Text,
    Counter,
    Pencil,
    Highlighter,
    Blur,
    Pixelate,
    Spotlight,
    Crop,
    Background,
}

/// How a pointer gesture turns into an annotation (Swift `InputModel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputModel {
    /// Hit-test, move, resize.
    Select,
    /// Edits the crop draft.
    Crop,
    /// Background: the panel only.
    Inert,
    /// Press, drag, release: two corner points.
    Drag,
    /// Every sampled point.
    Freehand,
    /// Placed at the press point, may be dragged before release.
    Click,
    /// A click opens the inline editor.
    Text,
}

/// What the gesture carried, in source pixels (Swift `DragInput`).
#[derive(Clone, Debug, PartialEq)]
pub struct DragInput {
    pub start: Point,
    pub end: Point,
    pub points: Vec<Point>,
    /// Shift: 45° lines, squares.
    pub constrain: bool,
}

/// Everything a tool remembers between uses (Swift `ToolStyle`); a tool ignores what it does not
/// use.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolStyle {
    pub color: Rgba,
    pub width: f64,
    pub arrow_style: ArrowStyle,
    pub text_style: TextStylePreset,
    pub font_size: f64,
    pub blur_mode: BlurMode,
    pub pixel_block: i64,
}

impl ToolStyle {
    fn base(color: Rgba, width: f64, font_size: f64) -> ToolStyle {
        ToolStyle {
            color,
            width,
            arrow_style: ArrowStyle::Classic,
            text_style: TextStylePreset::Bold,
            font_size,
            blur_mode: BlurMode::Smooth,
            pixel_block: 12,
        }
    }

    pub fn stroke(&self) -> Stroke {
        Stroke { color: self.color, width: self.width }
    }
}

/// Swift `Palette.swatches`.
pub const SWATCHES: [u32; 8] = [0xE5303A, 0xF28C28, 0xF7D117, 0x2FBF5B, 0x1E88F0, 0x8E4EC6, 0x111111, 0xFFFFFF];

fn red() -> Rgba {
    Rgba::from_hex(SWATCHES[0], 1.0)
}

fn yellow() -> Rgba {
    Rgba::from_hex(SWATCHES[2], 1.0)
}

pub type Build = fn(&DragInput, &ToolStyle, i64) -> Option<AnnotationKind>;

/// One tool's entry (Swift `ToolSpec`).
pub struct ToolSpec {
    pub title: LocalizedText,
    /// The icon's name in the design system's set.
    pub symbol: &'static str,
    pub key: char,
    pub input: InputModel,
    /// The property bar's controls for the tool, in order (Swift `ToolSpec.properties`).
    pub properties: &'static [PropertyKind],
    pub base_style: ToolStyle,
    /// What the property bar says when the tool has no controls.
    pub hint: Option<LocalizedText>,
    pub build: Build,
}

/// One property-bar control (Swift `PropertyKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropertyKind {
    Color,
    Width,
    ArrowStyle,
    TextStyle,
    FontSize,
    BlurMode,
    PixelBlock,
}

fn snapped45(a: Point, b: Point) -> Point {
    let d = b - a;
    let len = d.length();
    if len <= 0.0 {
        return b;
    }
    let step = std::f64::consts::PI / 4.0;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    Point::new(a.x + angle.cos() * len, a.y + angle.sin() * len)
}

fn squared(a: Point, b: Point) -> Point {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let side = dx.abs().max(dy.abs());
    Point::new(a.x + if dx < 0.0 { -side } else { side }, a.y + if dy < 0.0 { -side } else { side })
}

fn rect(a: Point, b: Point) -> Rect {
    Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

fn endpoint(i: &DragInput, line: bool) -> Point {
    match (i.constrain, line) {
        (false, _) => i.end,
        (true, true) => snapped45(i.start, i.end),
        (true, false) => squared(i.start, i.end),
    }
}

fn none(_: &DragInput, _: &ToolStyle, _: i64) -> Option<AnnotationKind> {
    None
}

impl Tool {
    pub const ALL: [Tool; 16] = [
        Tool::Select,
        Tool::Arrow,
        Tool::Line,
        Tool::Rect,
        Tool::FilledRect,
        Tool::Ellipse,
        Tool::FilledEllipse,
        Tool::Text,
        Tool::Counter,
        Tool::Pencil,
        Tool::Highlighter,
        Tool::Blur,
        Tool::Pixelate,
        Tool::Spotlight,
        Tool::Crop,
        Tool::Background,
    ];

    /// Whether this port offers the tool yet (E1: Select and Arrow; E2: shapes, text, counter,
    /// pencil and highlighter).
    pub fn available(self) -> bool {
        matches!(
            self,
            Tool::Select
                | Tool::Arrow
                | Tool::Line
                | Tool::Rect
                | Tool::FilledRect
                | Tool::Ellipse
                | Tool::FilledEllipse
                | Tool::Text
                | Tool::Counter
                | Tool::Pencil
                | Tool::Highlighter
        )
    }

    /// Swift's name for the tool (`String(describing:)`), for logs and automation keys.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "select",
            Tool::Arrow => "arrow",
            Tool::Line => "line",
            Tool::Rect => "rect",
            Tool::FilledRect => "filledRect",
            Tool::Ellipse => "ellipse",
            Tool::FilledEllipse => "filledEllipse",
            Tool::Text => "text",
            Tool::Counter => "counter",
            Tool::Pencil => "pencil",
            Tool::Highlighter => "highlighter",
            Tool::Blur => "blur",
            Tool::Pixelate => "pixelate",
            Tool::Spotlight => "spotlight",
            Tool::Crop => "crop",
            Tool::Background => "background",
        }
    }

    pub fn spec(self) -> ToolSpec {
        let style = |c: Rgba, w: f64, f: f64| ToolStyle::base(c, w, f);
        let s = |title, symbol, key, input, base_style, build: Build| ToolSpec {
            title,
            symbol,
            key,
            input,
            properties: &[],
            base_style,
            hint: None,
            build,
        };
        use PropertyKind as P;
        let mut spec = match self {
            Tool::Select => s(tr_key("Select"), "cursorarrow", 'v', InputModel::Select, style(red(), 5.0, 32.0), none),
            Tool::Arrow => s(tr_key("Arrow"), "arrow.up.right", 'a', InputModel::Drag, style(red(), 6.0, 32.0), |i, st, _| {
                Some(AnnotationKind::Arrow { from: i.start, to: endpoint(i, true), control: None, style: st.arrow_style })
            }),
            Tool::Line => s(tr_key("Line"), "line.diagonal", 'l', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Line { from: i.start, to: endpoint(i, true) })
            }),
            Tool::Rect => s(tr_key("Rectangle"), "rectangle", 'r', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Rect { rect: rect(i.start, endpoint(i, false)), filled: false, corner_radius: 0.0 })
            }),
            Tool::FilledRect => {
                s(tr_key("Filled Rectangle"), "rectangle.fill", 'r', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                    Some(AnnotationKind::Rect { rect: rect(i.start, endpoint(i, false)), filled: true, corner_radius: 0.0 })
                })
            }
            Tool::Ellipse => s(tr_key("Ellipse"), "circle", 'o', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Ellipse { rect: rect(i.start, endpoint(i, false)), filled: false })
            }),
            Tool::FilledEllipse => s(tr_key("Filled Ellipse"), "circle.fill", 'o', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Ellipse { rect: rect(i.start, endpoint(i, false)), filled: true })
            }),
            Tool::Text => s(tr_key("Text"), "textformat", 't', InputModel::Text, style(red(), 5.0, 32.0), none),
            Tool::Counter => s(tr_key("Counter"), "1.circle", 'n', InputModel::Click, style(red(), 6.0, 32.0), |i, st, n| {
                Some(AnnotationKind::Counter { center: i.end, number: n, radius: (st.width * 2.5).max(8.0) })
            }),
            Tool::Pencil => s(tr_key("Pencil"), "pencil.tip", 'p', InputModel::Freehand, style(red(), 4.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Pencil { points: i.points.clone() })
            }),
            Tool::Highlighter => {
                s(tr_key("Highlighter"), "highlighter", 'h', InputModel::Freehand, style(yellow(), 24.0, 32.0), |i, _, _| {
                    Some(AnnotationKind::Highlighter { points: i.points.clone() })
                })
            }
            Tool::Blur => s(tr_key("Blur"), "drop.halffull", 'b', InputModel::Drag, style(red(), 5.0, 32.0), |i, st, _| {
                Some(AnnotationKind::Blur { rect: rect(i.start, endpoint(i, false)), mode: st.blur_mode })
            }),
            // The seed is drawn by the model (Swift `.random(in: 1...UInt64.max)`), kept across
            // one gesture so the preview does not shimmer.
            Tool::Pixelate => s(tr_key("Pixelate"), "squareshape.split.3x3", 'x', InputModel::Drag, style(red(), 5.0, 32.0), |i, st, _| {
                Some(AnnotationKind::Pixelate { rect: rect(i.start, endpoint(i, false)), block_size: st.pixel_block, seed: 1 })
            }),
            Tool::Spotlight => s(tr_key("Spotlight"), "flashlight.on.fill", 's', InputModel::Drag, style(red(), 5.0, 32.0), |i, _, _| {
                Some(AnnotationKind::Spotlight { rect: rect(i.start, endpoint(i, false)) })
            }),
            Tool::Crop => s(tr_key("Crop"), "crop", 'c', InputModel::Crop, style(red(), 5.0, 32.0), none),
            Tool::Background => s(tr_key("Background"), "photo.artframe", 'g', InputModel::Inert, style(red(), 5.0, 32.0), none),
        };
        spec.properties = match self {
            Tool::Arrow => &[P::Color, P::Width, P::ArrowStyle],
            Tool::Line | Tool::Rect | Tool::Ellipse | Tool::Counter | Tool::Pencil | Tool::Highlighter => &[P::Color, P::Width],
            Tool::FilledRect | Tool::FilledEllipse => &[P::Color],
            Tool::Text => &[P::Color, P::TextStyle, P::FontSize],
            Tool::Blur => &[P::BlurMode],
            Tool::Pixelate => &[P::PixelBlock],
            Tool::Select | Tool::Spotlight | Tool::Crop | Tool::Background => &[],
        };
        if self == Tool::Spotlight {
            spec.hint = Some(tr_key("Drag to light up an area and dim the rest"));
        }
        spec
    }

    /// The tool a key picks (Swift `ToolRegistry.tool(forKey:shift:)`): keys shared by two tools
    /// (R, O) pick the outline one, Shift the filled one. The editor ignores a tool that is not
    /// [`available`](Tool::available) yet.
    pub fn for_key(key: char, shift: bool) -> Option<Tool> {
        let hits: Vec<Tool> = Tool::ALL.into_iter().filter(|t| t.spec().key == key).collect();
        if shift && hits.len() > 1 { hits.last() } else { hits.first() }.copied()
    }

    /// The tool whose style controls apply to an existing annotation (Swift `tool(for:)`).
    pub fn for_kind(kind: &AnnotationKind) -> Option<Tool> {
        Some(match kind {
            AnnotationKind::Arrow { .. } => Tool::Arrow,
            AnnotationKind::Line { .. } => Tool::Line,
            AnnotationKind::Rect { filled: false, .. } => Tool::Rect,
            AnnotationKind::Rect { filled: true, .. } => Tool::FilledRect,
            AnnotationKind::Ellipse { filled: false, .. } => Tool::Ellipse,
            AnnotationKind::Ellipse { filled: true, .. } => Tool::FilledEllipse,
            AnnotationKind::Text { .. } => Tool::Text,
            AnnotationKind::Counter { .. } => Tool::Counter,
            AnnotationKind::Pencil { .. } => Tool::Pencil,
            AnnotationKind::Highlighter { .. } => Tool::Highlighter,
            AnnotationKind::Blur { .. } => Tool::Blur,
            AnnotationKind::Pixelate { .. } => Tool::Pixelate,
            AnnotationKind::Spotlight { .. } => Tool::Spotlight,
            AnnotationKind::Image { .. } => return None,
        })
    }
}
