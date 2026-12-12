//! Draws the pointer over a recording (Swift `PointerShape`): the editor's preview and the export
//! draw these same looks, so the pointer cannot differ between them. Also [`Mapping`], how the
//! video overlays (pointer, rings, badge, camera) put recording points on pixels.

use cornermark_core::cursor_track::CursorFrame;
use cornermark_core::geometry::Rect;
use cornermark_core::project::CursorStyle;
use tiny_skia::{BlendMode, Color, FillRule, LineCap, Path, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::input::InputFrame;
use crate::paint::{Target, ellipse_path};

/// Recording points (y down) to pixels of a picture: `pixel = point × scale + offset`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mapping {
    pub sx: f64,
    pub sy: f64,
    pub ox: f64,
    pub oy: f64,
}

impl Mapping {
    /// A picture whose `width` × `height` pixels cover the whole area of `area_w` × `area_h` points.
    pub fn filling(width: u32, height: u32, area_w: f64, area_h: f64) -> Mapping {
        Mapping { sx: f64::from(width) / area_w, sy: f64::from(height) / area_h, ox: 0.0, oy: 0.0 }
    }

    /// The same mapping into a picture that starts `dx`, `dy` pixels further on.
    pub fn shifted(self, dx: f64, dy: f64) -> Mapping {
        Mapping { ox: self.ox - dx, oy: self.oy - dy, ..self }
    }

    pub fn rect(&self, r: &Rect) -> Rect {
        Rect::new(r.min_x() * self.sx + self.ox, r.min_y() * self.sy + self.oy, r.width() * self.sx, r.height() * self.sy)
    }

    pub(crate) fn transform(&self) -> Transform {
        Transform::from_row(self.sx as f32, 0.0, 0.0, self.sy as f32, self.ox as f32, self.oy as f32)
    }
}

/// The arrow's outline in points at scale 1, hot spot at the origin, y down.
pub const OUTLINE: [(f64, f64); 7] = [(0.0, 0.0), (0.0, 16.0), (4.0, 12.5), (7.0, 19.0), (9.5, 18.0), (6.6, 11.6), (11.5, 11.6)];
/// The dot is centred on the hot spot.
pub const DOT_RADIUS: f64 = 9.0;

/// One look: path, fill and stroke (grey, straight alpha) and line width, in points at scale 1.
struct Look {
    fill: (f32, f32),
    stroke: (f32, f32),
    line_width: f64,
}

fn look(style: CursorStyle) -> Look {
    match style {
        CursorStyle::White => Look { fill: (1.0, 1.0), stroke: (0.0, 1.0), line_width: 1.2 },
        CursorStyle::Black => Look { fill: (0.08, 1.0), stroke: (1.0, 1.0), line_width: 1.4 },
        CursorStyle::Dot => Look { fill: (0.1, 0.4), stroke: (1.0, 0.85), line_width: 1.5 },
    }
}

fn path(style: CursorStyle) -> Option<Path> {
    if style == CursorStyle::Dot {
        return ellipse_path(&Rect::new(-DOT_RADIUS, -DOT_RADIUS, 2.0 * DOT_RADIUS, 2.0 * DOT_RADIUS));
    }
    let mut b = PathBuilder::new();
    b.move_to(OUTLINE[0].0 as f32, OUTLINE[0].1 as f32);
    for &(x, y) in &OUTLINE[1..] {
        b.line_to(x as f32, y as f32);
    }
    b.close();
    b.finish()
}

/// Recording points the pointer at `cursor` can touch (Swift `cursorBounds`' reach): its largest
/// look plus a margin.
pub fn reach(cursor: &CursorFrame) -> Rect {
    let r = 21.0 * cursor.scale + 3.0;
    Rect::new(cursor.x - r, cursor.y - r, 2.0 * r, 2.0 * r)
}

/// Draws the pointer into `frame` (Swift `PointerShape.draw`). A faded pointer fades as one shape,
/// so its outline does not show through its fill. Only the pixels around it are touched.
pub fn paint_pointer(frame: &mut InputFrame<'_>, cursor: &CursorFrame, map: Mapping) {
    if cursor.opacity <= 0.0 || frame.width == 0 || frame.height == 0 {
        return;
    }
    let Some(shape) = path(cursor.style) else { return };
    let device = map.rect(&reach(cursor)).inflated(2.0);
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
    let l = look(cursor.style);
    let s = cursor.scale as f32;
    let transform =
        map.shifted(rx as f64, ry as f64).transform().pre_concat(Transform::from_row(s, 0.0, 0.0, s, cursor.x as f32, cursor.y as f32));
    let grey = |(v, a): (f32, f32)| Color::from_rgba(v, v, v, a).unwrap_or(Color::BLACK);
    {
        let mut t = Target { pix: &mut layer, transform, clip: None };
        t.fill(&shape, grey(l.fill), FillRule::Winding);
        t.stroke(&shape, grey(l.stroke), l.line_width, LineCap::Butt, BlendMode::SourceOver);
    }
    let paint = PixmapPaint { opacity: cursor.opacity.min(1.0) as f32, ..PixmapPaint::default() };
    pix.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
    for r in 0..rh {
        let start = (ry + r) * frame.stride + rx * 4;
        if let Some(dst) = frame.data.get_mut(start..start + row) {
            dst.copy_from_slice(&pix.data()[r * row..(r + 1) * row]);
        }
    }
}
