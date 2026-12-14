//! The video backdrop (Swift `VideoBackdrop`): everything around the recording, drawn once per
//! size: the fill and the shadow the opaque, rounded recording casts on it. The video compositor
//! (`cornermark-video`) uploads it once and draws the recording over it on the GPU every frame.
//! It stays on the CPU, like Swift's, because it changes only when the background settings or
//! the size change, and tiny-skia makes it the same on every machine.

use cornermark_core::document::{BackgroundFill, Rgba};
use cornermark_core::geometry::{Point, Rect};
use cornermark_core::project::VideoFill;
use cornermark_core::video_export::VideoCanvas;
use tiny_skia::{FillRule, GradientStop, Mask, Paint, Pixmap, PixmapPaint, RadialGradient, SpreadMode, Transform};

use crate::effects;
use crate::image::{Assets, Image};
use crate::paint::{BUILTIN_BACKGROUNDS, Target, background, color, rect_path, rounded_rect_path};

/// The backdrop at `width` × `height` pixels (opaque RGBA), `None` without a fill. `picture` is
/// the added background picture of an `Image` fill.
pub fn backdrop(canvas: &VideoCanvas, width: u32, height: u32, picture: Option<&Image>) -> Option<Image> {
    if !canvas.has_backdrop() {
        return None;
    }
    let mut pix = Pixmap::new(width.max(1), height.max(1))?;
    let (sx, sy) = (f64::from(width) / canvas.width, f64::from(height) / canvas.height);
    let full = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    {
        let mut t = Target { pix: &mut pix, transform: Transform::identity(), clip: None };
        paint_fill(&mut t, canvas.fill, picture, &full);
    }
    if canvas.shadow > 0.0 {
        let (k, s) = (sx.min(sy), canvas.shadow);
        let f = canvas.frame;
        let frame = Rect::new(f.min_x() * sx, f.min_y() * sy, f.width() * sx, f.height() * sy);
        if let Some(shape) = rounded_rect_path(&frame, canvas.corner_radius * k) {
            cast_shadow(&mut pix, &shape, 20.0 * s * k, 64.0 * s * k, 0.5);
        }
    }
    let rgba = pix.data().to_vec();
    Some(Image::new(width.max(1), height.max(1), rgba))
}

/// The shadow `shape` casts, offset `dy` down and blurred by `blur` (CoreGraphics: σ = blur / 2),
/// only outside the shape: under the recording the fill stays, so its anti-aliased edge blends
/// with the fill as Swift's even-odd clip leaves it.
fn cast_shadow(pix: &mut Pixmap, shape: &tiny_skia::Path, dy: f64, blur: f64, alpha: f64) {
    let (w, h) = (pix.width(), pix.height());
    let Some(mut layer) = Pixmap::new(w, h) else { return };
    let mut paint = Paint::default();
    paint.set_color(tiny_skia::Color::BLACK);
    paint.anti_alias = true;
    layer.fill_path(shape, &paint, FillRule::Winding, Transform::identity(), None);
    let (wu, hu) = (w as usize, h as usize);
    let mut a: Vec<u8> = layer.data().as_chunks::<4>().0.iter().flat_map(|p| [p[3], 0, 0, 0]).collect();
    if blur > 0.0 {
        effects::gaussian(&mut a, wu, hu, blur / 2.0);
    }
    let oy = dy.round() as i64;
    let mut shadow = Pixmap::new(w, h).expect("sized");
    let data = shadow.data_mut();
    for y in 0..hu as i64 {
        let src = y - oy;
        if src < 0 || src >= hu as i64 {
            continue;
        }
        for x in 0..wu {
            data[(y as usize * wu + x) * 4 + 3] = (f64::from(a[(src as usize * wu + x) * 4]) * alpha).round() as u8;
        }
    }
    let Some(mut outside) = Mask::new(w, h) else { return };
    outside.fill_path(shape, FillRule::Winding, true, Transform::identity());
    for v in outside.data_mut() {
        *v = 255 - *v;
    }
    pix.draw_pixmap(0, 0, shadow.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&outside));
}

fn paint_fill(t: &mut Target<'_>, fill: VideoFill, picture: Option<&Image>, rect: &Rect) {
    let no_assets = Assets::new();
    match fill {
        VideoFill::None => {}
        VideoFill::Gradient(index) => background(t, &BackgroundFill::Builtin { index }, rect, &no_assets),
        VideoFill::Wallpaper(index) => wallpaper(t, index, rect),
        VideoFill::Solid(c) => {
            if let Some(p) = rect_path(rect) {
                t.fill(&p, color(c), FillRule::Winding);
            }
        }
        VideoFill::Image => {
            if let Some(p) = rect_path(rect) {
                t.fill(&p, color(Rgba::new(0.5, 0.5, 0.5, 1.0)), FillRule::Winding);
            }
            if let Some(picture) = picture {
                let assets = Assets::new();
                assets.insert("background", picture.clone());
                background(t, &BackgroundFill::Image { asset: "background".into() }, rect, &assets);
            }
        }
    }
}

/// The palette's gradient under pools of its own colours that fade into each other (Swift
/// `VideoBackdrop.wallpaper`). Positions are fractions of the rect; the seed turns the
/// arrangement so neighbours differ.
fn wallpaper(t: &mut Target<'_>, seed: i64, rect: &Rect) {
    let no_assets = Assets::new();
    background(t, &BackgroundFill::Builtin { index: seed }, rect, &no_assets);
    let (_, _, stops) = BUILTIN_BACKGROUNDS[seed.clamp(0, 19) as usize];
    let palette: Vec<Rgba> = stops.iter().map(|&h| Rgba::from_hex(h, 1.0)).collect();
    let colors: Vec<Rgba> = palette.iter().chain(palette.iter().rev()).copied().collect();
    let spots = [(0.12, 0.18), (0.88, 0.22), (0.72, 0.92), (0.18, 0.86), (0.5, 0.5)];
    let reach = rect.width().max(rect.height()) * 0.62;
    let seed_u = seed.max(0) as usize;
    let Some(area) = rect_path(rect) else { return };
    for i in 0..4 {
        let (x, y) = spots[(i + seed_u) % spots.len()];
        let c = colors[(i + seed_u) % colors.len()];
        let center = Point::new(rect.min_x() + x * rect.width(), rect.min_y() + y * rect.height());
        radial(t, &area, center, reach, Rgba::new(c.r, c.g, c.b, 0.85), Rgba::new(c.r, c.g, c.b, 0.0));
    }
    let glow = Point::new(rect.min_x() + rect.width() * if seed % 2 == 0 { 0.3 } else { 0.7 }, rect.min_y() + rect.height() * 0.08);
    radial(t, &area, glow, reach * 0.8, Rgba::new(1.0, 1.0, 1.0, 0.28), Rgba::new(1.0, 1.0, 1.0, 0.0));
}

fn radial(t: &mut Target<'_>, area: &tiny_skia::Path, center: Point, radius: f64, inner: Rgba, outer: Rgba) {
    let p = tiny_skia::Point::from_xy(center.x as f32, center.y as f32);
    let stops = vec![GradientStop::new(0.0, color(inner)), GradientStop::new(1.0, color(outer))];
    let Some(shader) = RadialGradient::new(p, 0.0, p, radius as f32, stops, SpreadMode::Pad, Transform::identity()) else { return };
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    t.fill_with(area, &paint, FillRule::Winding);
}
