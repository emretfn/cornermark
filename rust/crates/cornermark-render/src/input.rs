//! Draws click rings and the keystroke badge into a picture (Swift `InputOverlayPainter`): the
//! recorder (R5) draws them into a video's frames, the export (V4) into a project's. The colours
//! come in as an [`InputInk`] (the app resolves them from its design tokens), so a video does not
//! change with the appearance.
//!
//! The badge's text is Inter SemiBold (Swift: the system font at weight 0.3), per the #64 typeface
//! decision; scripts Inter lacks fall back to the system's fonts.

use cornermark_core::document::{Rgba, TextStylePreset};
use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_core::input::{
    ClickColor, ClickHighlight, ClickRing, ClickStyle, InputOverlayState, KeyBadge, KeystrokeDisplay, KeystrokeTheme,
};
use tiny_skia::{BlendMode, Color, FillRule, LineCap, Mask, Pixmap, PixmapPaint, Transform};

use crate::paint::{Target, ellipse_path, rounded_rect_path, shadowed};
use crate::pointer::Mapping;
use crate::text::TextLayout;

/// The colours of the marks (Swift `InputOverlayInk`), straight alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputInk {
    /// By [`ClickColor`], in its order: lemon, white, orange, red, green.
    pub clicks: [Rgba; 5],
    /// The dark edge under a ring, so it reads on any picture.
    pub halo: Rgba,
    /// By [`KeystrokeTheme`]: dark, light.
    pub badge_fill: [Rgba; 2],
    pub badge_text: [Rgba; 2],
    pub badge_border: [Rgba; 2],
}

const fn rgba(r: f64, g: f64, b: f64, a: f64) -> Rgba {
    Rgba { r, g, b, a }
}

const fn hex(v: u32) -> Rgba {
    rgba((v >> 16) as f64 / 255.0, ((v >> 8) & 0xFF) as f64 / 255.0, (v & 0xFF) as f64 / 255.0, 1.0)
}

impl InputInk {
    /// Swift `InputOverlayInk.design`: the design tokens the app resolves (dark accentSolid,
    /// selectionStroke, the editor's orange, red and green, selectionHalo; dark bgHud / light
    /// bgRaised, textPrimary, dark borderSubtle / light border), fixed here so a video draws the
    /// same in every appearance and the export needs no design system. The app checks they still
    /// equal its tokens (`cornermark/tests/recording_input.rs`).
    pub const DESIGN: InputInk = InputInk {
        clicks: [
            rgba(0.943049260741312, 0.8920323286658937, 0.19138566784869218, 1.0),
            rgba(1.0, 1.0, 1.0, 1.0),
            hex(0xF28C28),
            hex(0xE5303A),
            hex(0x2FBF5B),
        ],
        halo: rgba(0.0, 0.0, 0.0, 0.45),
        badge_fill: [
            rgba(0.0903135542807964, 0.0857485711538537, 0.07643077451440444, 0.88),
            rgba(0.9852924380979887, 0.9799021357731502, 0.9688777948594346, 1.0),
        ],
        badge_text: [
            rgba(0.9407173436488446, 0.9340365522045692, 0.9203752857195233, 1.0),
            rgba(0.10741054611044162, 0.10368166906060003, 0.09606751920459325, 1.0),
        ],
        badge_border: [
            rgba(0.21365258056051933, 0.20850111588419062, 0.19797943136811896, 1.0),
            rgba(0.7730374026655624, 0.7678867071192441, 0.7573536828492944, 1.0),
        ],
    };

    pub fn click(&self, c: ClickColor) -> Rgba {
        self.clicks[ClickColor::ALL.iter().position(|x| *x == c).unwrap_or(0)]
    }

    fn theme(theme: KeystrokeTheme) -> usize {
        usize::from(theme == KeystrokeTheme::Light)
    }
}

/// Pixels to draw into: premultiplied 4-byte pixels, rows `stride` bytes apart, top row first;
/// `bgra` says the channel order (a video frame is BGRA).
pub struct InputFrame<'a> {
    pub data: &'a mut [u8],
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub bgra: bool,
}

pub fn ring_line_width(h: &ClickHighlight) -> f64 {
    (h.size.radius() * 0.15).max(2.0)
}

pub fn ring_halo_width(h: &ClickHighlight) -> f64 {
    ring_line_width(h) + 2.0
}

pub const RING_FILL_ALPHA: f64 = 0.4;

/// Draws `state` into `frame`, whose pixels cover a recorded area of `area` points (y down).
/// Only the pixels around each mark are touched.
pub fn paint_input(
    frame: &mut InputFrame<'_>,
    state: &InputOverlayState,
    area: Size,
    highlight: &ClickHighlight,
    keystrokes: &KeystrokeDisplay,
    ink: &InputInk,
) {
    if area.width <= 0.0 || area.height <= 0.0 {
        return;
    }
    let map = Mapping::filling(frame.width, frame.height, area.width, area.height);
    paint_input_mapped(frame, state, area, map, highlight, keystrokes, ink);
}

/// [`paint_input`] into pixels that show the recorded area through `map` (a zoomed export frame,
/// or a layer over part of one). The badge is still placed in `area`.
pub fn paint_input_mapped(
    frame: &mut InputFrame<'_>,
    state: &InputOverlayState,
    area: Size,
    map: Mapping,
    highlight: &ClickHighlight,
    keystrokes: &KeystrokeDisplay,
    ink: &InputInk,
) {
    if area.width <= 0.0 || area.height <= 0.0 || frame.width == 0 || frame.height == 0 {
        return;
    }
    for ring in &state.rings {
        paint_ring(frame, ring, map, highlight, ink);
    }
    if let Some(badge) = &state.badge {
        paint_badge(frame, badge, area, map, keystrokes, ink);
    }
}

fn colour(c: Rgba, bgra: bool, alpha: f64) -> Color {
    let f = |v: f64| v.clamp(0.0, 1.0) as f32;
    let (r, b) = if bgra { (c.b, c.r) } else { (c.r, c.b) };
    Color::from_rgba(f(r), f(c.g), f(b), f(c.a * alpha)).unwrap_or(Color::BLACK)
}

/// Runs `draw` on a transparent layer the size of the frame's pixels in `device` (pixels), with
/// the transform from the area's points to that layer, then lays the layer over the frame at
/// `opacity` (a CoreGraphics transparency layer under `setAlpha`).
fn layered(frame: &mut InputFrame<'_>, map: Mapping, device: Rect, opacity: f64, draw: impl FnOnce(&mut Pixmap, Transform)) {
    if opacity <= 0.0 {
        return;
    }
    let bounds = Rect::new(0.0, 0.0, f64::from(frame.width), f64::from(frame.height));
    let region = device.integral_clamped(&bounds);
    if region.is_null() || region.is_empty() {
        return;
    }
    let (rx, ry, rw, rh) = (region.min_x() as usize, region.min_y() as usize, region.width() as usize, region.height() as usize);
    let (Some(mut pix), Some(mut layer)) = (Pixmap::new(rw as u32, rh as u32), Pixmap::new(rw as u32, rh as u32)) else { return };
    let row = rw * 4;
    for r in 0..rh {
        let start = (ry + r) * frame.stride + rx * 4;
        let Some(src) = frame.data.get(start..start + row) else { return };
        pix.data_mut()[r * row..(r + 1) * row].copy_from_slice(src);
    }
    draw(&mut layer, map.shifted(rx as f64, ry as f64).transform());
    let paint = PixmapPaint { opacity: opacity.min(1.0) as f32, ..PixmapPaint::default() };
    pix.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
    for r in 0..rh {
        let start = (ry + r) * frame.stride + rx * 4;
        if let Some(dst) = frame.data.get_mut(start..start + row) {
            dst.copy_from_slice(&pix.data()[r * row..(r + 1) * row]);
        }
    }
}

fn paint_ring(frame: &mut InputFrame<'_>, ring: &ClickRing, map: Mapping, h: &ClickHighlight, ink: &InputInk) {
    let circle = Rect::new(ring.x - ring.radius, ring.y - ring.radius, ring.radius * 2.0, ring.radius * 2.0);
    let Some(path) = ellipse_path(&circle) else { return };
    let halo = ring_halo_width(h);
    let device = map.rect(&circle.inflated(halo)).inflated(2.0);
    let bgra = frame.bgra;
    let c = ink.click(h.color);
    layered(frame, map, device, ring.opacity, |layer, transform| {
        let mut t = Target { pix: layer, transform, clip: None };
        if h.style == ClickStyle::Filled {
            t.fill(&path, colour(c, bgra, RING_FILL_ALPHA), FillRule::Winding);
        }
        t.stroke(&path, colour(ink.halo, bgra, 1.0), halo, LineCap::Butt, BlendMode::SourceOver);
        t.stroke(&path, colour(c, bgra, 1.0), ring_line_width(h), LineCap::Butt, BlendMode::SourceOver);
    });
}

fn layout(text: &str, k: &KeystrokeDisplay) -> TextLayout {
    TextLayout::new(text, k.size.font_size(), TextStylePreset::Bold)
}

/// The text's width and height, rounded up (Swift `textSize`).
fn text_size(l: &TextLayout) -> Size {
    Size::new(l.text_size.width.ceil(), l.line_height.ceil())
}

/// The badge's frame at full size, in points of the recorded area (Swift `badgeFrame`).
pub fn badge_frame(text: &str, area: Size, k: &KeystrokeDisplay) -> Rect {
    badge_frame_of(&layout(text, k), area, k)
}

fn badge_frame_of(l: &TextLayout, area: Size, k: &KeystrokeDisplay) -> Rect {
    let size = text_size(l);
    let font = k.size.font_size();
    let (pad_x, pad_y) = (font * 0.6, font * 0.36);
    let w = (size.width + pad_x * 2.0).min(area.width * 0.9);
    let h = size.height + pad_y * 2.0;
    let margin = (area.width.min(area.height) * 0.05).max(12.0);
    k.position.place(Size::new(w, h), area, margin)
}

fn paint_badge(frame: &mut InputFrame<'_>, badge: &KeyBadge, area: Size, map: Mapping, k: &KeystrokeDisplay, ink: &InputInk) {
    let l = layout(&badge.text, k);
    let rect = badge_frame_of(&l, area, k);
    let font = k.size.font_size();
    let radius = (rect.height() / 2.0).min(font * 0.5);
    let (cx, cy) = (rect.mid_x(), rect.mid_y());
    let s = badge.scale;
    // The badge grows about its middle; its shadow (12 px blur, 3 px up in CoreGraphics' device
    // space, which ignores the scale and the flip) needs room around it.
    let device = map.rect(&rect).inflated(12.0 * 1.5 + 3.0 + 2.0);
    let theme = InputInk::theme(k.theme);
    let bgra = frame.bgra;
    let Some(shape) = rounded_rect_path(&rect, radius) else { return };
    let ascent = l.ascent;
    let descent = l.line_height - l.ascent;
    let width = l.text_size.width;
    let pad = font * 0.6;
    let x = if width <= rect.width() - pad * 2.0 { rect.mid_x() - width / 2.0 } else { rect.max_x() - pad - width };
    let baseline = Point::new(x, rect.mid_y() + (ascent - descent) / 2.0);
    let glyphs = l.line_path(0, baseline);
    layered(frame, map, device, badge.opacity, |layer, transform| {
        let grow = Transform::from_row(s as f32, 0.0, 0.0, s as f32, (cx - s * cx) as f32, (cy - s * cy) as f32);
        let transform = transform.pre_concat(grow);
        let (w, h) = (layer.width(), layer.height());
        let mut t = Target { pix: layer, transform, clip: None };
        shadowed(&mut t, 0.0, -3.0, 12.0, 0.3, |l| l.fill(&shape, colour(ink.badge_fill[theme], bgra, 1.0), FillRule::Winding));
        t.stroke(&shape, colour(ink.badge_border[theme], bgra, 1.0), 1.0, LineCap::Butt, BlendMode::SourceOver);
        if let (Some(glyphs), Some(mut clip)) = (glyphs, Mask::new(w, h)) {
            clip.fill_path(&shape, FillRule::Winding, true, transform);
            let mut t = Target { pix: layer, transform, clip: Some(&clip) };
            t.fill(&glyphs, colour(ink.badge_text[theme], bgra, 1.0), FillRule::Winding);
        }
    });
}
