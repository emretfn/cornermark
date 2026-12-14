//! `ExporterAndAssetTests.swift` (PNG parts), ported, and the editor's canvas seam: a live
//! annotation drawn over a cached canvas looks like the document rendered with it, and restoring
//! the dirty rectangle takes it away again.

mod support;

use cornermark_core::document::{AnnotationKind as K, ArrowStyle, BackgroundStyle};
use cornermark_core::geometry::{Point, Rect};
use cornermark_render::{Canvas, FontText, Image, dpi, plan, render, source_composite};
use support::*;

fn png_dpi(bytes: &[u8]) -> f64 {
    let reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let dims = reader.info().pixel_dims.unwrap();
    assert_eq!(dims.unit, png::Unit::Meter);
    f64::from(dims.xppu) * 0.0254
}

#[test]
fn png_round_trips_pixels_and_carries_dpi_from_point_scale() {
    let (mut doc, assets) = document(detail(80, 50), vec![]);
    doc.point_scale = 2.0;
    assert_eq!(dpi(&doc), 144.0);
    let image = render(&doc, &assets);
    let bytes = image.encode_png(Some(dpi(&doc)));
    assert!((png_dpi(&bytes) - 144.0).abs() < 0.5);
    let back = Image::decode_png(&bytes).unwrap();
    assert_eq!(back, image);
    doc.output_scale = 0.5;
    assert_eq!(dpi(&doc), 72.0);
}

#[test]
fn a_live_arrow_over_the_cached_canvas_matches_the_full_render_and_restores() {
    let arrow = mark(K::Arrow { from: Point::new(20.0, 150.0), to: Point::new(200.0, 40.0), control: None, style: ArrowStyle::Classic });
    let (mut doc, assets) = document(detail(260, 170), vec![]);
    doc.background = Some(BackgroundStyle { padding: 20.0, ..BackgroundStyle::default() });
    let p = plan(&doc, Some(&assets));
    let composite = source_composite(&doc, &assets, None).unwrap();
    let mut base = Canvas::new(&p).unwrap();
    base.paint(&doc, &assets, &p, Some(&composite));
    assert_eq!(base.to_image(), render(&doc, &assets), "painting with a cached composite is the render");

    let mut shown = base.clone();
    let dirty = p.source_to_canvas.apply_rect(&arrow.bounds(&FontText).inflated(8.0));
    shown.overlay(&arrow, &doc, &assets, &p, &dirty);
    let mut with = doc.clone();
    with.annotations.push(arrow);
    let (live, full) = (Pixels(shown.to_image()), Pixels(render(&with, &assets)));
    let (inside, outside) = Pixels::changed(&live, &full, &Rect::ZERO, 2);
    assert_eq!(inside + outside, 0, "the preview is what the export will be");

    shown.restore(&base, &dirty);
    assert_eq!(shown.to_image(), base.to_image());
    let mut rgba = base.to_image().rgba().to_vec();
    rgba.fill(0);
    base.write_rgba(&Rect::new(0.0, 0.0, f64::from(base.width()), f64::from(base.height())), &mut rgba);
    assert_eq!(rgba, base.to_image().rgba());
    assert_eq!(base.whole_pixels(&Rect::new(-3.0, 1.5, 10.0, 2.0)), Some([0, 1, 7, 3]));
}
