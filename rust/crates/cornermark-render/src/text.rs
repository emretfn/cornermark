//! Text annotations: measured and drawn the way Swift's `TextLayout` does it (one line per
//! `\n`, no wrapping, line height = ascent + descent + leading of the style's font, pill and
//! banner padding), with the port's typefaces: Inter Regular for `plain`, Inter SemiBold for the
//! emphasized styles (Swift: the bold system font), IBM Plex Mono for `mono` (Swift: Menlo).
//! Scripts these fonts lack fall back to the system's fonts (parley/fontique), as the #64
//! decision says.
//!
//! [`FontText`] is Core's [`TextMeasure`]: give it to `Annotation::bounds` and `hit_test`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use cornermark_core::annotation_geometry::TextMeasure;
use cornermark_core::document::TextStylePreset;
use cornermark_core::geometry::{Point, Rect, Size};
use parley::fontique::{Blob, FontInfoOverride};
use parley::{FontContext, FontData, FontFamily, FontFamilyName, FontWeight, LayoutContext, PositionedLayoutItem, StyleProperty};
use skrifa::instance::{LocationRef, NormalizedCoord, Size as FontSize};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{Path, PathBuilder};

const INTER_REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
const PLEX_MONO: &[u8] = include_bytes!("../../cornermark-design/fonts/IBMPlexMono-Regular.ttf");

/// The family names the fonts register under (private names, so a system Inter never wins).
const SANS: &str = "Cornermark Inter";
const MONO: &str = "Cornermark Plex Mono";

struct Fonts {
    font: FontContext,
    layout: LayoutContext<()>,
}

fn fonts() -> &'static Mutex<Fonts> {
    static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut font = FontContext::new();
        for (bytes, family) in [(INTER_REGULAR, SANS), (INTER_SEMIBOLD, SANS), (PLEX_MONO, MONO)] {
            let info = FontInfoOverride { family_name: Some(family), ..FontInfoOverride::default() };
            font.collection.register_fonts(Blob::new(Arc::new(bytes)), Some(info));
        }
        Mutex::new(Fonts { font, layout: LayoutContext::new() })
    })
}

fn primary(style: TextStylePreset) -> (&'static str, &'static [u8], f32) {
    match style {
        TextStylePreset::Mono => (MONO, PLEX_MONO, 400.0),
        TextStylePreset::Plain => (SANS, INTER_REGULAR, 400.0),
        _ => (SANS, INTER_SEMIBOLD, 600.0),
    }
}

/// One shaped glyph run: a font and glyphs placed from the line's start on its baseline.
#[derive(Clone)]
struct Run {
    font: FontData,
    size: f32,
    coords: Vec<NormalizedCoord>,
    glyphs: Vec<(u32, f32, f32)>,
}

/// A measured text block (Swift `TextLayout`). A text annotation's origin is the top-left of the
/// whole box, padding included, so bounds and hit testing match what is painted.
#[derive(Clone)]
pub struct TextLayout {
    lines: Vec<Vec<Run>>,
    pub font_size: f64,
    pub style: TextStylePreset,
    pub padding: Size,
    pub line_height: f64,
    pub ascent: f64,
    pub text_size: Size,
}

impl TextLayout {
    /// Laid out once per string, size and style, then shared.
    pub fn shared(string: &str, font_size: f64, style: TextStylePreset) -> Arc<TextLayout> {
        type Key = (String, u64, TextStylePreset);
        static CACHE: OnceLock<Mutex<HashMap<Key, Arc<TextLayout>>>> = OnceLock::new();
        let key = (string.to_owned(), font_size.to_bits(), style);
        let cache = CACHE.get_or_init(Default::default);
        if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return hit.clone();
        }
        let layout = Arc::new(TextLayout::new(string, font_size, style));
        let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 256 {
            map.clear();
        }
        map.insert(key, layout.clone());
        layout
    }

    pub fn new(string: &str, font_size: f64, style: TextStylePreset) -> TextLayout {
        let size = font_size.max(1.0);
        let (family, bytes, weight) = primary(style);
        let font = FontRef::new(bytes).expect("bundled font");
        let metrics = font.metrics(FontSize::new(size as f32), LocationRef::default());
        let ascent = f64::from(metrics.ascent);
        let line_height = ascent + f64::from(-metrics.descent) + f64::from(metrics.leading);

        let mut guard = fonts().lock().unwrap_or_else(|e| e.into_inner());
        let Fonts { font: font_cx, layout: layout_cx } = &mut *guard;
        let mut lines = vec![];
        let mut max_width: f64 = 0.0;
        for part in string.split('\n') {
            let mut builder = layout_cx.ranged_builder(font_cx, part, 1.0, true);
            builder.push_default(StyleProperty::FontFamily(FontFamily::Single(FontFamilyName::Named(family.into()))));
            builder.push_default(StyleProperty::FontSize(size as f32));
            builder.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
            let mut layout: parley::Layout<()> = builder.build(part);
            layout.break_all_lines(None);
            let mut runs = vec![];
            let mut width: f64 = 0.0;
            for line in layout.lines() {
                width += f64::from(line.metrics().advance);
                let baseline = line.metrics().baseline;
                for item in line.items() {
                    if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                        let run = glyph_run.run();
                        runs.push(Run {
                            font: run.font().clone(),
                            size: run.font_size(),
                            coords: run.normalized_coords().iter().map(|c| NormalizedCoord::from_bits(c.to_bits())).collect(),
                            glyphs: glyph_run.positioned_glyphs().map(|g| (g.id, g.x, g.y - baseline)).collect(),
                        });
                    }
                }
            }
            max_width = max_width.max(width);
            lines.push(runs);
        }
        let text_size = Size::new(max_width.max(size * 0.5), line_height * lines.len() as f64);
        let padding = match style {
            TextStylePreset::Pill => Size::new(size * 0.55, size * 0.28),
            TextStylePreset::Banner => Size::new(size * 0.7, size * 0.4),
            _ => Size::ZERO,
        };
        TextLayout { lines, font_size: size, style, padding, line_height, ascent, text_size }
    }

    pub fn size(&self) -> Size {
        Size::new(self.text_size.width + self.padding.width * 2.0, self.text_size.height + self.padding.height * 2.0)
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Line `index`'s glyph outlines with its baseline starting at `origin` (y down).
    pub(crate) fn line_path(&self, index: usize, origin: Point) -> Option<Path> {
        let mut pen = Pen { builder: PathBuilder::new(), x: 0.0, y: 0.0 };
        for run in &self.lines[index] {
            let Ok(font) = FontRef::from_index(run.font.data.as_ref(), run.font.index) else { continue };
            let outlines = font.outline_glyphs();
            let location = LocationRef::new(&run.coords);
            for &(id, x, y) in &run.glyphs {
                let Some(glyph) = outlines.get(GlyphId::new(id)) else { continue };
                pen.x = origin.x as f32 + x;
                pen.y = origin.y as f32 + y;
                let settings = DrawSettings::unhinted(FontSize::new(run.size), location);
                let _ = glyph.draw(settings, &mut pen);
            }
        }
        pen.builder.finish()
    }

    /// Every line's outlines, the box's top-left at `origin`.
    pub(crate) fn path(&self, origin: Point) -> Option<Path> {
        let mut builder = PathBuilder::new();
        let text = Point::new(origin.x + self.padding.width, origin.y + self.padding.height);
        for i in 0..self.lines.len() {
            let baseline = Point::new(text.x, text.y + i as f64 * self.line_height + self.ascent);
            if let Some(p) = self.line_path(i, baseline) {
                builder.push_path(&p);
            }
        }
        builder.finish()
    }

    /// The glyph ink of line `index` relative to its baseline origin, y down (Swift's
    /// `inkBounds` flipped).
    pub fn ink_bounds(&self, index: usize) -> Rect {
        match self.line_path(index, Point::ZERO) {
            Some(p) => {
                let b = p.bounds();
                Rect::new(f64::from(b.x()), f64::from(b.y()), f64::from(b.width()), f64::from(b.height()))
            }
            None => Rect::ZERO,
        }
    }
}

struct Pen {
    builder: PathBuilder,
    x: f32,
    y: f32,
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.builder.move_to(self.x + x, self.y - y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(self.x + x, self.y - y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.builder.quad_to(self.x + cx0, self.y - cy0, self.x + x, self.y - y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.builder.cubic_to(self.x + cx0, self.y - cy0, self.x + cx1, self.y - cy1, self.x + x, self.y - y);
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// Text measurement for Core's bounds and hit testing, with the renderer's own layout.
#[derive(Clone, Copy, Debug, Default)]
pub struct FontText;

impl TextMeasure for FontText {
    fn text_size(&self, string: &str, font_size: f64, style: TextStylePreset) -> Size {
        TextLayout::shared(string, font_size, style).size()
    }
}
