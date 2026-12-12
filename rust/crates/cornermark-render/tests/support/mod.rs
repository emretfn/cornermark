//! Swift's `TestSupport.swift` (`Px`, `Pixels`, `Fixture`) for the ported render tests.
#![allow(dead_code)]

use std::path::Path;

use cornermark_core::document::{Annotation, AnnotationKind, Document, Rgba, Stroke, Uuid};
use cornermark_core::geometry::{Rect, Size};
use cornermark_render::{Assets, Image, render};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Px(pub i32, pub i32, pub i32, pub i32);

impl Px {
    pub const WHITE: Px = Px(255, 255, 255, 255);
    pub const BLACK: Px = Px(0, 0, 0, 255);
    pub const RED: Px = Px(255, 0, 0, 255);
    pub const GREEN: Px = Px(0, 255, 0, 255);
    pub const BLUE: Px = Px(0, 0, 255, 255);

    pub fn rgb(r: i32, g: i32, b: i32) -> Px {
        Px(r, g, b, 255)
    }

    pub fn max_diff(&self, o: Px) -> i32 {
        (self.0 - o.0).abs().max((self.1 - o.1).abs()).max((self.2 - o.2).abs()).max((self.3 - o.3).abs())
    }

    pub fn is_near(&self, o: Px, tol: i32) -> bool {
        self.max_diff(o) <= tol
    }
}

/// Top-left origin, straight alpha.
pub struct Pixels(pub Image);

impl Pixels {
    pub fn width(&self) -> i32 {
        self.0.width() as i32
    }

    pub fn height(&self) -> i32 {
        self.0.height() as i32
    }

    pub fn at(&self, x: i32, y: i32) -> Px {
        let p = self.0.pixel(x as u32, y as u32);
        Px(p[0].into(), p[1].into(), p[2].into(), p[3].into())
    }

    pub fn count(&self, rect: Option<Rect>, predicate: impl Fn(Px) -> bool) -> usize {
        let bounds = Rect::new(0.0, 0.0, f64::from(self.width()), f64::from(self.height()));
        let r = rect.unwrap_or(bounds).integral_clamped(&bounds);
        if r.is_null() {
            return 0;
        }
        let mut n = 0;
        for y in r.min_y() as i32..r.max_y() as i32 {
            for x in r.min_x() as i32..r.max_x() as i32 {
                if predicate(self.at(x, y)) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Pixels that differ between two same-size images, split by whether they fall inside `rect`.
    pub fn changed(a: &Pixels, b: &Pixels, inside: &Rect, threshold: i32) -> (usize, usize) {
        assert_eq!((a.width(), a.height()), (b.width(), b.height()));
        let (mut i, mut o) = (0, 0);
        for y in 0..a.height() {
            for x in 0..a.width() {
                if a.at(x, y).max_diff(b.at(x, y)) > threshold {
                    if inside.contains(cornermark_core::geometry::Point::new(f64::from(x), f64::from(y))) {
                        i += 1;
                    } else {
                        o += 1;
                    }
                }
            }
        }
        (i, o)
    }
}

fn byte(v: f64) -> u8 {
    (v * 255.0).round() as u8
}

/// A picture built from filled rectangles over a background.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn new(w: u32, h: u32, c: Rgba) -> Picture {
        Picture { w, h, rgba: [byte(c.r), byte(c.g), byte(c.b), byte(c.a)].repeat((w * h) as usize) }
    }

    pub fn fill(mut self, x: u32, y: u32, w: u32, h: u32, c: Rgba) -> Picture {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                let i = ((yy * self.w + xx) * 4) as usize;
                self.rgba[i..i + 4].copy_from_slice(&[byte(c.r), byte(c.g), byte(c.b), byte(c.a)]);
            }
        }
        self
    }

    pub fn image(self) -> Image {
        Image::new(self.w, self.h, self.rgba)
    }
}

pub fn solid(w: u32, h: u32, c: Rgba) -> Image {
    Picture::new(w, h, c).image()
}

/// F1's `inputs/detail.png` (Swift `Fixture.detail()`: gradient, 1 px stripes, checkerboard,
/// text, a disc and a block), cut to `w`×`h` from its top-left.
pub fn detail(w: u32, h: u32) -> Image {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/render/inputs/detail.png");
    let full = Image::decode_png(&std::fs::read(path).unwrap()).unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = ((y * full.width()) * 4) as usize;
        out.extend_from_slice(&full.rgba()[start..start + (w * 4) as usize]);
    }
    Image::new(w, h, out)
}

pub fn document(image: Image, annotations: Vec<Annotation>) -> (Document, Assets) {
    let assets = Assets::new();
    let mut doc = Document::new("base", Size::new(f64::from(image.width()), f64::from(image.height())), 1.0);
    assets.insert("base", image);
    doc.annotations = annotations;
    (doc, assets)
}

pub fn annotation(kind: AnnotationKind, color: Rgba, width: f64) -> Annotation {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    Annotation { id: Uuid(u128::from(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))), kind, stroke: Stroke { color, width } }
}

pub const RED: Rgba = Rgba::opaque(0.9, 0.1, 0.1);

pub fn mark(kind: AnnotationKind) -> Annotation {
    annotation(kind, RED, 4.0)
}

pub fn draw(doc: &Document, assets: &Assets) -> Pixels {
    Pixels(render(doc, assets))
}
