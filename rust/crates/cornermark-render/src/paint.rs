//! Painting one annotation (Swift `AnnotationPainter`, `TextLayout.draw`) and the background
//! (`BackgroundPainter`, `BuiltinBackgrounds`) into a premultiplied pixmap.

use cornermark_core::annotation_geometry::{PathElement, smoothed_path};
use cornermark_core::arrow_shape::ArrowShape;
use cornermark_core::document::{Annotation, AnnotationKind, ArrowStyle, BackgroundFill, Rgba, TextStylePreset};
use cornermark_core::geometry::{Point, Rect};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, SpreadMode, Stroke, Transform,
};

use crate::effects;
use crate::image::Assets;
use crate::text::TextLayout;

/// Where painting goes: a pixmap, the transform from the painter's space to its pixels, and an
/// optional clip.
pub(crate) struct Target<'a> {
    pub pix: &'a mut Pixmap,
    pub transform: Transform,
    pub clip: Option<&'a Mask>,
}

pub(crate) fn color(c: Rgba) -> Color {
    let f = |v: f64| v.clamp(0.0, 1.0) as f32;
    Color::from_rgba(f(c.r), f(c.g), f(c.b), f(c.a)).unwrap_or(Color::BLACK)
}

fn solid(c: Color, blend: BlendMode) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    paint.blend_mode = blend;
    paint
}

impl Target<'_> {
    pub fn fill(&mut self, path: &Path, c: Color, rule: FillRule) {
        self.fill_with(path, &solid(c, BlendMode::SourceOver), rule);
    }

    pub fn fill_with(&mut self, path: &Path, paint: &Paint<'_>, rule: FillRule) {
        self.pix.fill_path(path, paint, rule, self.transform, self.clip);
    }

    pub fn stroke(&mut self, path: &Path, c: Color, width: f64, cap: LineCap, blend: BlendMode) {
        let stroke = Stroke { width: width as f32, line_cap: cap, line_join: LineJoin::Round, ..Stroke::default() };
        self.pix.stroke_path(path, &solid(c, blend), &stroke, self.transform, self.clip);
    }

    /// `image` stretched over `rect`.
    pub fn image(&mut self, image: &Pixmap, rect: &Rect, quality: FilterQuality) {
        let (sx, sy) = (rect.width() / f64::from(image.width()), rect.height() / f64::from(image.height()));
        let t = self.transform.pre_concat(Transform::from_row(sx as f32, 0.0, 0.0, sy as f32, rect.min_x() as f32, rect.min_y() as f32));
        let paint = PixmapPaint { quality, ..PixmapPaint::default() };
        self.pix.draw_pixmap(0, 0, image.as_ref(), &paint, t, self.clip);
    }
}

pub(crate) fn rect_path(r: &Rect) -> Option<Path> {
    tiny_skia::Rect::from_xywh(r.min_x() as f32, r.min_y() as f32, r.width() as f32, r.height() as f32).map(PathBuilder::from_rect)
}

/// CoreGraphics' rounded rect: four quarter arcs as cubic Béziers.
pub(crate) fn rounded_rect_path(r: &Rect, radius: f64) -> Option<Path> {
    let r = r.standardized();
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    if radius <= 0.0 {
        return rect_path(&r);
    }
    const K: f64 = 0.552_284_749_830_793_6;
    let (x0, y0, x1, y1) = (r.min_x(), r.min_y(), r.max_x(), r.max_y());
    let k = radius * K;
    let mut b = PathBuilder::new();
    let p = |v: f64| v as f32;
    b.move_to(p(x0 + radius), p(y0));
    b.line_to(p(x1 - radius), p(y0));
    b.cubic_to(p(x1 - radius + k), p(y0), p(x1), p(y0 + radius - k), p(x1), p(y0 + radius));
    b.line_to(p(x1), p(y1 - radius));
    b.cubic_to(p(x1), p(y1 - radius + k), p(x1 - radius + k), p(y1), p(x1 - radius), p(y1));
    b.line_to(p(x0 + radius), p(y1));
    b.cubic_to(p(x0 + radius - k), p(y1), p(x0), p(y1 - radius + k), p(x0), p(y1 - radius));
    b.line_to(p(x0), p(y0 + radius));
    b.cubic_to(p(x0), p(y0 + radius - k), p(x0 + radius - k), p(y0), p(x0 + radius), p(y0));
    b.close();
    b.finish()
}

pub(crate) fn ellipse_path(r: &Rect) -> Option<Path> {
    let r = r.standardized();
    tiny_skia::Rect::from_xywh(r.min_x() as f32, r.min_y() as f32, r.width() as f32, r.height() as f32).and_then(PathBuilder::from_oval)
}

fn polygon(pts: &[Point]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            b.move_to(p.x as f32, p.y as f32);
        } else {
            b.line_to(p.x as f32, p.y as f32);
        }
    }
    b.close();
    b.finish()
}

fn line(a: Point, b: Point) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x as f32, a.y as f32);
    pb.line_to(b.x as f32, b.y as f32);
    pb.finish()
}

fn smoothed(points: &[Point]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for e in smoothed_path(points) {
        match e {
            PathElement::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            PathElement::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            PathElement::CurveTo { control1: c1, control2: c2, to } => {
                b.cubic_to(c1.x as f32, c1.y as f32, c2.x as f32, c2.y as f32, to.x as f32, to.y as f32)
            }
        }
    }
    b.finish()
}

/// Paints `a` in source pixels. Redactions (blur, pixelate) rewrite the target's own pixels and
/// so need a target in source pixels (`transform` identity), as the source composite is.
pub(crate) fn annotation(t: &mut Target<'_>, a: &Annotation, assets: &Assets, source_bounds: &Rect) {
    let c = color(a.stroke.color);
    let width = a.stroke.width.max(0.5);
    match &a.kind {
        AnnotationKind::Arrow { from, to, control, style } => {
            arrow(t, &ArrowShape::new(*from, *to, *control, *style, a.stroke.width), c, width);
        }
        AnnotationKind::Line { from, to } => {
            if let Some(p) = line(*from, *to) {
                t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
            }
        }
        AnnotationKind::Rect { rect, filled, corner_radius } => {
            if let Some(p) = rounded_rect_path(rect, corner_radius.max(0.0)) {
                if *filled {
                    t.fill(&p, c, FillRule::Winding);
                } else {
                    t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
                }
            }
        }
        AnnotationKind::Ellipse { rect, filled } => {
            if let Some(p) = ellipse_path(rect) {
                if *filled {
                    t.fill(&p, c, FillRule::Winding);
                } else {
                    t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
                }
            }
        }
        AnnotationKind::Text { origin, string, font_size, style } => {
            text(t, &TextLayout::shared(string, *font_size, *style), *origin, a.stroke.color);
        }
        AnnotationKind::Counter { center, number, radius } => counter(t, *center, *number, radius.max(1.0), a.stroke.color),
        AnnotationKind::Pencil { points } => {
            if let Some(p) = smoothed(points) {
                t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
            }
        }
        AnnotationKind::Highlighter { points } => {
            let k = a.stroke.color;
            if let Some(p) = smoothed(points) {
                t.stroke(&p, color(Rgba::new(k.r, k.g, k.b, k.a.min(0.5))), width, LineCap::Butt, BlendMode::Multiply);
            }
        }
        AnnotationKind::Blur { rect, mode } => effects::blur(rect, *mode, t.pix),
        AnnotationKind::Pixelate { rect, block_size, seed } => effects::pixelate(rect, *block_size, *seed, t.pix),
        AnnotationKind::Spotlight { rect } => {
            let mut b = PathBuilder::new();
            for r in [source_bounds, &rect.standardized()] {
                if let Some(rr) = tiny_skia::Rect::from_xywh(r.min_x() as f32, r.min_y() as f32, r.width() as f32, r.height() as f32) {
                    b.push_rect(rr);
                }
            }
            if let Some(p) = b.finish() {
                t.fill(&p, Color::from_rgba(0.0, 0.0, 0.0, 0.55).unwrap_or(Color::BLACK), FillRule::EvenOdd);
            }
        }
        AnnotationKind::Image { rect, asset } => {
            if let Some(image) = assets.pixmap(asset) {
                t.image(&image, &rect.standardized(), FilterQuality::Bicubic);
            }
        }
    }
}

fn arrow(t: &mut Target<'_>, shape: &ArrowShape, c: Color, width: f64) {
    match shape.style {
        ArrowStyle::Classic | ArrowStyle::Curved => {
            if let Some(q) = shape.quad {
                let mut b = PathBuilder::new();
                b.move_to(q.p0.x as f32, q.p0.y as f32);
                b.quad_to(q.control.x as f32, q.control.y as f32, q.p1.x as f32, q.p1.y as f32);
                if let Some(p) = b.finish() {
                    t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
                }
            } else if shape.style == ArrowStyle::Classic
                && let Some(p) = line(shape.from, shape.head_base)
            {
                t.stroke(&p, c, width, LineCap::Round, BlendMode::SourceOver);
            }
            if let Some(p) = polygon(&shape.head_triangle()) {
                // CoreGraphics fills the head with the round join the context carries; a fill has none.
                t.fill(&p, c, FillRule::Winding);
            }
        }
        ArrowStyle::Tapered => {
            if let Some(p) = polygon(&shape.polygon()) {
                t.fill(&p, c, FillRule::Winding);
            }
            let r = (shape.width * 0.12).max(0.5);
            if let Some(p) = ellipse_path(&Rect::new(shape.from.x - r, shape.from.y - r, r * 2.0, r * 2.0)) {
                t.fill(&p, c, FillRule::Winding);
            }
        }
        ArrowStyle::Outline => {
            if let Some(p) = polygon(&shape.polygon()) {
                t.stroke(&p, c, (shape.width * 0.45).max(1.5), LineCap::Round, BlendMode::SourceOver);
            }
        }
    }
}

fn counter(t: &mut Target<'_>, center: Point, number: i64, radius: f64, c: Rgba) {
    if let Some(p) = ellipse_path(&Rect::new(center.x - radius, center.y - radius, radius * 2.0, radius * 2.0)) {
        t.fill(&p, color(c), FillRule::Winding);
    }
    let digits = number.to_string();
    let n = digits.chars().count().max(1);
    let font_size = radius
        * if n > 2 {
            0.95
        } else if n == 2 {
            1.1
        } else {
            1.25
        };
    let layout = TextLayout::shared(&digits, font_size, TextStylePreset::Bold);
    let ink = layout.ink_bounds(0);
    let baseline = Point::new(center.x - ink.mid_x(), center.y - ink.mid_y());
    if let Some(p) = layout.line_path(0, baseline) {
        t.fill(&p, color(c.contrasting()), FillRule::Winding);
    }
}

fn text(t: &mut Target<'_>, layout: &TextLayout, origin: Point, c: Rgba) {
    let size = layout.size();
    let bx = Rect::from_origin_size(origin, size);
    let ink = match layout.style {
        TextStylePreset::Pill => {
            if let Some(p) = rounded_rect_path(&bx, bx.height() / 2.0) {
                t.fill(&p, color(c), FillRule::Winding);
            }
            c.contrasting()
        }
        TextStylePreset::Banner => {
            if let Some(p) = rect_path(&bx) {
                t.fill(&p, color(c), FillRule::Winding);
            }
            c.contrasting()
        }
        _ => c,
    };
    let Some(glyphs) = layout.path(origin) else { return };
    if layout.style == TextStylePreset::Outlined {
        let stroke = Stroke { width: (layout.font_size * 0.16) as f32, line_join: LineJoin::Round, ..Stroke::default() };
        t.pix.stroke_path(&glyphs, &solid(color(c.contrasting()), BlendMode::SourceOver), &stroke, t.transform, t.clip);
    }
    if layout.style == TextStylePreset::Shadowed {
        let s = layout.font_size;
        shadowed(t, s * 0.05, s * 0.07, s * 0.18, 0.55, |layer| {
            layer.fill(&glyphs, color(ink), FillRule::Winding);
        });
    } else {
        t.fill(&glyphs, color(ink), FillRule::Winding);
    }
}

/// Draws what `draw` paints with a CoreGraphics-style shadow under it: offset `dx`, `dy` (pixels,
/// y down), a Gaussian of σ = `blur` / 2, black at `alpha`. The shadow comes from the drawing's
/// own coverage, as a transparency layer's does.
pub(crate) fn shadowed(t: &mut Target<'_>, dx: f64, dy: f64, blur: f64, alpha: f64, draw: impl FnOnce(&mut Target<'_>)) {
    let (w, h) = (t.pix.width(), t.pix.height());
    let Some(mut layer) = Pixmap::new(w, h) else { return };
    {
        let mut lt = Target { pix: &mut layer, transform: t.transform, clip: t.clip };
        draw(&mut lt);
    }
    // Device-space offset and blur, as CoreGraphics' shadow ignores the CTM's scale.
    let sigma = blur / 2.0;
    let (w, h) = (w as usize, h as usize);
    let mut a: Vec<u8> = layer.data().as_chunks::<4>().0.iter().flat_map(|p| [p[3], 0, 0, 0]).collect();
    if sigma > 0.0 {
        effects::gaussian(&mut a, w, h, sigma);
    }
    let (ox, oy) = (dx.round() as i64, dy.round() as i64);
    let k = alpha.clamp(0.0, 1.0);
    let mut shadow = Pixmap::new(w as u32, h as u32).expect("sized");
    let data = shadow.data_mut();
    for y in 0..h as i64 {
        let sy = y - oy;
        if sy < 0 || sy >= h as i64 {
            continue;
        }
        for x in 0..w as i64 {
            let sx = x - ox;
            if sx < 0 || sx >= w as i64 {
                continue;
            }
            let v = f64::from(a[(sy as usize * w + sx as usize) * 4]) * k;
            data[(y as usize * w + x as usize) * 4 + 3] = v.round() as u8;
        }
    }
    let paint = PixmapPaint::default();
    t.pix.draw_pixmap(0, 0, shadow.as_ref(), &paint, Transform::identity(), None);
    t.pix.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
}

/// One of the twenty built-in gradients (Swift `BuiltinBackgrounds.all`): name, angle, stops.
pub const BUILTIN_BACKGROUNDS: [(&str, f64, &[u32]); 20] = [
    ("Sunset", 45.0, &[0xFF9A8B, 0xFF6A88, 0xFF99AC]),
    ("Ocean", 60.0, &[0x2E3192, 0x1BFFFF]),
    ("Aurora", 120.0, &[0x0F2027, 0x2C5364, 0x43CEA2]),
    ("Peach", 90.0, &[0xFFE0C2, 0xFFB199]),
    ("Lavender", 45.0, &[0xC3B1E1, 0x8EC5FC]),
    ("Mint", 135.0, &[0xD4FC79, 0x96E6A1]),
    ("Midnight", 90.0, &[0x0F0C29, 0x302B63, 0x24243E]),
    ("Candy", 30.0, &[0xFBC2EB, 0xA6C1EE]),
    ("Citrus", 60.0, &[0xF9D423, 0xFF4E50]),
    ("Graphite", 90.0, &[0x434343, 0x1A1A1A]),
    ("Dusk", 100.0, &[0x355C7D, 0x6C5B7B, 0xC06C84]),
    ("Forest", 135.0, &[0x134E5E, 0x71B280]),
    ("Rose Gold", 45.0, &[0xF3D2C1, 0xE0A899, 0xB76E79]),
    ("Sky", 90.0, &[0x89F7FE, 0x66A6FF]),
    ("Ember", 45.0, &[0x42275A, 0x734B6D, 0xE96443]),
    ("Lagoon", 150.0, &[0x00C9FF, 0x92FE9D]),
    ("Cotton", 20.0, &[0xFFDEE9, 0xB5FFFC]),
    ("Slate", 90.0, &[0xE2E8F0, 0x94A3B8]),
    ("Mocha", 60.0, &[0xD7C0AE, 0x8A6E5A]),
    ("Mono", 90.0, &[0xFAFAFA, 0xD4D4D8]),
];

pub(crate) fn background(t: &mut Target<'_>, fill: &BackgroundFill, rect: &Rect, assets: &Assets) {
    match fill {
        BackgroundFill::None => {}
        BackgroundFill::Solid(c) => {
            if let Some(p) = rect_path(rect) {
                t.fill(&p, color(*c), FillRule::Winding);
            }
        }
        BackgroundFill::Gradient(a, b, angle) => gradient(t, &[*a, *b], *angle, rect),
        BackgroundFill::Builtin { index } => {
            let (_, angle, stops) = BUILTIN_BACKGROUNDS[(*index).clamp(0, 19) as usize];
            let stops: Vec<Rgba> = stops.iter().map(|&h| Rgba::from_hex(h, 1.0)).collect();
            gradient(t, &stops, angle, rect);
        }
        BackgroundFill::Image { asset } => {
            let Some(image) = assets.pixmap(asset) else { return };
            let (iw, ih) = (f64::from(image.width()), f64::from(image.height()));
            let scale = (rect.width() / iw).max(rect.height() / ih);
            let (w, h) = (iw * scale, ih * scale);
            let target = Rect::new(rect.mid_x() - w / 2.0, rect.mid_y() - h / 2.0, w, h);
            t.image(&image, &target, FilterQuality::Bicubic);
        }
    }
}

fn gradient(t: &mut Target<'_>, stops: &[Rgba], angle: f64, rect: &Rect) {
    if stops.len() < 2 {
        return;
    }
    let rad = angle.to_radians();
    let d = Point::new(rad.cos(), rad.sin());
    let half = ((rect.width() * d.x).abs() + (rect.height() * d.y).abs()) / 2.0;
    let c = rect.center();
    let (start, end) = (c - d * half, c + d * half);
    let n = stops.len() - 1;
    let stops: Vec<GradientStop> = stops.iter().enumerate().map(|(i, s)| GradientStop::new(i as f32 / n as f32, color(*s))).collect();
    let shader = LinearGradient::new(
        tiny_skia::Point::from_xy(start.x as f32, start.y as f32),
        tiny_skia::Point::from_xy(end.x as f32, end.y as f32),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    );
    let Some(shader) = shader else { return };
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    if let Some(p) = rect_path(rect) {
        t.fill_with(&p, &paint, FillRule::Winding);
    }
}
