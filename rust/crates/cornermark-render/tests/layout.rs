//! `LayoutAndBackgroundTests.swift` and `TextRenderingTests.swift`, ported, plus EditTests'
//! `testFlipsMirrorTheCurrentOnScreenResultEvenAfterRotating` (deferred from F5: it renders).

mod support;

use cornermark_core::document::{
    AnnotationKind as K, BackgroundAlignment, BackgroundFill, BackgroundStyle, EditCommand, Rgba, TextStylePreset,
};
use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_render::{BUILTIN_BACKGROUNDS, FontText, plan};
use support::*;

const W: Rgba = Rgba::opaque(1.0, 1.0, 1.0);

fn marked(w: u32, h: u32) -> (cornermark_render::Image, Rect, Rect) {
    let red = Rect::new(30.0, 10.0, 6.0, 6.0);
    let green = Rect::new(f64::from(w) - 20.0, f64::from(h) - 14.0, 8.0, 4.0);
    let image = Picture::new(w, h, W)
        .fill(30, 10, 6, 6, Rgba::opaque(1.0, 0.0, 0.0))
        .fill(w - 20, h - 14, 8, 4, Rgba::opaque(0.0, 1.0, 0.0))
        .image();
    (image, red, green)
}

fn style(fill: BackgroundFill, padding: f64) -> BackgroundStyle {
    BackgroundStyle { fill, padding, shadow: false, corner_radius: 0.0, ..BackgroundStyle::default() }
}

#[test]
fn flips_mirror_the_current_on_screen_result_even_after_rotating() {
    let (plain, assets) = document(detail(90, 60), vec![]);
    for start_turns in 0..4 {
        let mut start = plain.clone();
        for _ in 0..start_turns {
            start = start.applying(&EditCommand::RotateClockwise);
        }
        let shown = draw(&start, &assets);
        let h = draw(&start.applying(&EditCommand::FlipHorizontal), &assets);
        let v = draw(&start.applying(&EditCommand::FlipVertical), &assets);
        for (x, y) in [(0, 0), (3, 7), (shown.width() - 1, 2), (shown.width() / 2, shown.height() - 1)] {
            assert_eq!(h.at(shown.width() - 1 - x, y), shown.at(x, y), "flipH after {start_turns} turns");
            assert_eq!(v.at(x, shown.height() - 1 - y), shown.at(x, y), "flipV after {start_turns} turns");
        }
    }
}

#[test]
fn crop_then_rotate_gives_expected_size_and_moves_known_pixel() {
    let image = Picture::new(200, 100, W).fill(150, 20, 6, 6, Rgba::opaque(1.0, 0.0, 0.0)).image();
    let (mut doc, assets) = document(image, vec![]);
    doc = doc.applying(&EditCommand::SetCrop(Some(Rect::new(100.0, 10.0, 100.0, 80.0))));
    doc = doc.applying(&EditCommand::RotateClockwise);
    let out = draw(&doc, &assets);
    assert_eq!((out.width(), out.height()), (80, 100));
    // Crop-local (50..<56, 10..<16); a clockwise turn sends (x, y) to (80 - y, x).
    assert_eq!(out.count(None, |p| p == Px::RED), 36);
    assert_eq!(out.count(Some(Rect::new(64.0, 50.0, 6.0, 6.0)), |p| p == Px::RED), 36);
    assert_eq!(out.at(67, 53), Px::RED);
    assert_eq!(out.at(10, 10), Px::WHITE);
}

#[test]
fn every_turn_and_flip_combination_keeps_markers_where_source_to_canvas_says() {
    let (image, red, green) = marked(120, 80);
    for turns in 0..4 {
        for flip_h in [false, true] {
            for flip_v in [false, true] {
                let (mut doc, assets) = document(image.clone(), vec![]);
                doc.geometry.quarter_turns = turns;
                doc.geometry.flip_h = flip_h;
                doc.geometry.flip_v = flip_v;
                doc.crop = Some(Rect::new(5.0, 3.0, 112.0, 70.0));
                doc.background =
                    Some(BackgroundStyle { aspect_ratio: Some(1.4), ..style(BackgroundFill::Solid(Rgba::opaque(0.0, 0.0, 1.0)), 17.0) });
                doc.output_scale = 2.0;
                let out = draw(&doc, &assets);
                let p = plan(&doc, None);
                assert_eq!((f64::from(out.width()), f64::from(out.height())), (p.canvas_size.width, p.canvas_size.height));
                for (rect, expected) in [(red, Px::RED), (green, Px::GREEN)] {
                    let at = p.source_to_canvas.apply(rect.center());
                    assert_eq!(out.at(at.x as i32, at.y as i32), expected, "turns {turns} H{flip_h} V{flip_v} at {at:?}");
                }
                let blank = p.source_to_canvas.apply(Point::new(60.0, 40.0));
                assert_eq!(out.at(blank.x as i32, blank.y as i32), Px::WHITE);
                let back = p.canvas_to_source.apply(blank);
                assert!((back.x - 60.0).abs() < 1e-6 && (back.y - 40.0).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn source_to_canvas_hand_worked_example_with_background_rotation_and_scale() {
    let (image, red, _) = marked(120, 80);
    let (mut doc, assets) = document(image, vec![]);
    doc.geometry.quarter_turns = 1;
    doc.background = Some(style(BackgroundFill::Solid(Rgba::opaque(0.0, 0.0, 1.0)), 30.0));
    doc.output_scale = 2.0;
    let p = plan(&doc, None);
    assert_eq!(p.canvas_size, Size::new(280.0, 360.0));
    // Source (33, 13): clockwise turn gives (80 - 13, 33) = (67, 33), plus 30 padding, doubled.
    let mapped = p.source_to_canvas.apply(red.center());
    assert!((mapped.x - 194.0).abs() < 1e-9 && (mapped.y - 126.0).abs() < 1e-9);
    let out = draw(&doc, &assets);
    assert_eq!(out.at(194, 126), Px::RED);
    assert_eq!(out.at(5, 5), Px::BLUE);
}

#[test]
fn unscaled_no_background_output_is_lossless_rotation_of_source() {
    let (mut doc, assets) = document(detail(90, 50), vec![]);
    let src = draw(&doc, &assets);
    doc.geometry.quarter_turns = 1;
    let rot = draw(&doc, &assets);
    assert_eq!((rot.width(), rot.height()), (50, 90));
    for (x, y) in [(0, 0), (89, 0), (0, 49), (89, 49), (45, 20), (10, 33)] {
        assert_eq!(rot.at(50 - 1 - y, x), src.at(x, y), "rotation moved pixel ({x},{y}) lossily");
    }
}

#[test]
fn aspect_ratio_and_alignment_place_content() {
    let (mut doc, assets) = document(solid(100, 50, Rgba::opaque(1.0, 0.0, 0.0)), vec![]);
    let mut bg = BackgroundStyle { aspect_ratio: Some(1.0), ..style(BackgroundFill::Solid(Rgba::opaque(0.0, 0.0, 1.0)), 10.0) };
    doc.background = Some(bg.clone());
    assert_eq!(plan(&doc, None).canvas_size, Size::new(120.0, 120.0));
    let centered = draw(&doc, &assets);
    assert_eq!(centered.at(60, 60), Px::RED);
    assert_eq!(centered.at(60, 20), Px::BLUE);

    bg.alignment = BackgroundAlignment::Top;
    doc.background = Some(bg.clone());
    let top = draw(&doc, &assets);
    assert_eq!(top.at(60, 15), Px::RED, "content sits one padding from the top");
    assert_eq!(top.at(60, 8), Px::BLUE);
    assert_eq!(top.at(60, 100), Px::BLUE);

    bg.alignment = BackgroundAlignment::Bottom;
    doc.background = Some(bg.clone());
    let bottom = draw(&doc, &assets);
    assert_eq!(bottom.at(60, 105), Px::RED);
    assert_eq!(bottom.at(60, 20), Px::BLUE);

    bg.aspect_ratio = None;
    bg.padding = 0.0;
    bg.alignment = BackgroundAlignment::Left;
    doc.background = Some(bg);
    assert_eq!(plan(&doc, None).canvas_size, Size::new(100.0, 50.0));
}

#[test]
fn shadow_falls_below_content_and_corner_radius_clips_it() {
    let (mut doc, assets) = document(solid(100, 100, Rgba::opaque(0.5, 0.5, 0.5)), vec![]);
    let mut bg = BackgroundStyle { shadow: true, corner_radius: 20.0, ..style(BackgroundFill::Solid(W), 64.0) };
    doc.background = Some(bg.clone());
    let out = draw(&doc, &assets);
    let (below, above) = (out.at(114, 64 + 100 + 8).0, out.at(114, 64 - 8).0);
    assert!(below < above - 15, "shadow is heavier under the content than above it ({below} vs {above})");
    assert!(out.at(2, 2).0 > 250, "far corner stays clean");
    assert!(out.at(65, 65).0 > 200, "rounded corner shows background, not content");
    assert!(out.at(114, 114).is_near(Px::rgb(128, 128, 128), 2));
    bg.shadow = false;
    doc.background = Some(bg);
    assert_eq!(draw(&doc, &assets).at(114, 64 + 100 + 8), Px::WHITE);
}

#[test]
fn none_fill_leaves_transparent_corners_and_image_fill_covers() {
    let (mut doc, assets) = document(solid(60, 60, Rgba::opaque(1.0, 0.0, 0.0)), vec![]);
    let mut bg = BackgroundStyle { corner_radius: 20.0, ..style(BackgroundFill::None, 0.0) };
    doc.background = Some(bg.clone());
    let out = draw(&doc, &assets);
    assert_eq!(out.at(0, 0).3, 0);
    assert_eq!(out.at(30, 30), Px::RED);

    assets.insert("wall", solid(10, 10, Rgba::opaque(0.0, 1.0, 0.0)));
    bg.fill = BackgroundFill::Image { asset: "wall".into() };
    bg.padding = 30.0;
    bg.corner_radius = 0.0;
    doc.background = Some(bg);
    let wall = draw(&doc, &assets);
    assert_eq!(wall.at(2, 2), Px::GREEN);
    assert_eq!(wall.at(117, 117), Px::GREEN);
    assert_eq!(wall.at(60, 60), Px::RED);
}

#[test]
fn twenty_distinct_builtin_backgrounds_all_render_as_gradients() {
    assert_eq!(BUILTIN_BACKGROUNDS.len(), 20);
    let names: std::collections::HashSet<_> = BUILTIN_BACKGROUNDS.iter().map(|b| b.0).collect();
    assert_eq!(names.len(), 20);
    let mut corners = std::collections::HashSet::new();
    for i in 0..20 {
        let (mut doc, assets) = document(solid(10, 10, W), vec![]);
        doc.background = Some(BackgroundStyle { shadow: false, ..style(BackgroundFill::Builtin { index: i }, 100.0) });
        doc.background.as_mut().unwrap().corner_radius = 12.0;
        let out = draw(&doc, &assets);
        let (w, h) = (out.width() - 2, out.height() - 2);
        let probes = [out.at(1, 1), out.at(w, 1), out.at(1, h), out.at(w, h)];
        let spread = probes.iter().flat_map(|a| probes.iter().map(move |b| a.max_diff(*b))).max().unwrap();
        assert!(spread > 12, "{} is a flat colour", BUILTIN_BACKGROUNDS[i as usize].0);
        corners.insert(format!("{probes:?}"));
    }
    assert_eq!(corners.len(), 20);
}

#[test]
fn auto_balance_trims_uneven_margins_to_the_smallest_one() {
    let image = Picture::new(200, 100, W).fill(40, 10, 140, 60, Rgba::opaque(0.1, 0.2, 0.6)).image();
    let (mut doc, assets) = document(image, vec![]);
    doc.background = Some(BackgroundStyle { auto_balance: true, ..style(BackgroundFill::Solid(W), 0.0) });
    let out = draw(&doc, &assets);
    assert_eq!(out.width(), 160, "left margin 40 -> 10, right 20 -> 10: 200 - 30 - 10");
    assert_eq!(out.height(), 80, "top 10 stays, bottom 30 -> 10: 100 - 20");
    let ink = |p: Px| p.2 < 200 && p.0 < 200;
    let (mid_y, mid_x) = (out.height() / 2, out.width() / 2);
    assert_eq!((0..out.width()).find(|&x| ink(out.at(x, mid_y))), Some(10));
    assert_eq!((0..out.width()).rev().find(|&x| ink(out.at(x, mid_y))), Some(out.width() - 1 - 10));
    assert_eq!((0..out.height()).find(|&y| ink(out.at(mid_x, y))), Some(10));
    assert_eq!((0..out.height()).rev().find(|&y| ink(out.at(mid_x, y))), Some(out.height() - 1 - 10));
    let p = plan(&doc, Some(&assets)).source_to_canvas.apply(Point::new(40.0, 10.0));
    assert!((p.x - 10.0).abs() < 1e-9 && (p.y - 10.0).abs() < 1e-9);
}

#[test]
fn auto_balance_tolerates_noise_and_skips_uniform_images() {
    let mut state = 5u64;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut p = Picture::new(100, 60, W);
    for y in 0..60 {
        for x in 0..100 {
            let n = (next() % 5) as f64 / 255.0;
            p = p.fill(x, y, 1, 1, Rgba::opaque(1.0 - n, 1.0 - n, 1.0 - n));
        }
    }
    let noisy = p.fill(30, 20, 40, 20, Rgba::opaque(0.0, 0.0, 0.0)).image();
    let bg = BackgroundStyle { padding: 0.0, auto_balance: true, ..BackgroundStyle::default() };
    let (mut doc, assets) = document(noisy, vec![]);
    doc.background = Some(bg.clone());
    assert_eq!(plan(&doc, Some(&assets)).canvas_size, Size::new(80.0, 60.0), "margins 30/20/30/20 trim to 20: only the sides lose 10");
    let (mut flat, flat_assets) = document(solid(50, 50, W), vec![]);
    flat.background = Some(bg);
    assert_eq!(plan(&flat, Some(&flat_assets)).canvas_size, Size::new(50.0, 50.0));
}

// TextRenderingTests.swift

fn text_render(string: &str, style: TextStylePreset, size: f64, color: Rgba, bg: Rgba) -> (Pixels, Rect) {
    let a = annotation(K::Text { origin: Point::new(20.0, 20.0), string: string.into(), font_size: size, style }, color, 4.0);
    let bounds = a.bounds(&FontText);
    let (doc, assets) = document(solid(300, 140, bg), vec![a]);
    (draw(&doc, &assets), bounds)
}

fn dark(p: Px) -> bool {
    p.0 < 100 && p.1 < 100 && p.2 < 100
}

fn part(b: &Rect, x: f64, y: f64, w: f64, h: f64) -> Option<Rect> {
    Some(Rect::new(b.min_x() + x * b.width(), b.min_y() + y * b.height(), w * b.width(), h * b.height()))
}

#[test]
fn text_is_upright_not_mirrored_or_flipped() {
    let black = Rgba::opaque(0.0, 0.0, 0.0);
    let (t, tb) = text_render("T", TextStylePreset::Bold, 60.0, black, W);
    let (top, bottom) = (t.count(part(&tb, 0.0, 0.0, 1.0, 0.3), dark), t.count(part(&tb, 0.0, 0.7, 1.0, 0.3), dark));
    assert!(top > bottom * 2, "a T has its bar on top (top {top}, bottom {bottom})");
    let (l, lb) = text_render("L", TextStylePreset::Bold, 60.0, black, W);
    let (l_top, l_bottom) = (l.count(part(&lb, 0.0, 0.0, 1.0, 0.3), dark), l.count(part(&lb, 0.0, 0.7, 1.0, 0.3), dark));
    assert!(l_bottom > l_top * 2, "an L has its foot at the bottom");
    assert!(l.count(part(&lb, 0.0, 0.0, 0.5, 1.0), dark) > l.count(part(&lb, 0.5, 0.0, 0.5, 1.0), dark), "the L stem is on the left");
}

#[test]
fn text_matches_bounds_at_origin() {
    let (t, b) = text_render("T", TextStylePreset::Bold, 60.0, Rgba::opaque(0.0, 0.0, 0.0), W);
    assert_eq!(t.count(None, dark), t.count(Some(b.inflated(2.0)), dark), "all ink lies inside the reported bounds");
    assert!((b.min_x() - 20.0).abs() < 0.001);
}

#[test]
fn every_preset_paints_inside_its_bounds() {
    for &style in TextStylePreset::ALL {
        let (before_doc, assets) = document(solid(300, 140, W), vec![]);
        let before = draw(&before_doc, &assets);
        let a = annotation(
            K::Text { origin: Point::new(30.0, 30.0), string: "Cornermark\nsecond".into(), font_size: 26.0, style },
            Rgba::opaque(0.1, 0.3, 0.8),
            4.0,
        );
        let bounds = a.bounds(&FontText);
        let mut doc = before_doc.clone();
        doc.annotations = vec![a];
        let after = draw(&doc, &assets);
        let margin = if style == TextStylePreset::Shadowed { 14.0 } else { 4.0 };
        let (inside, outside) = Pixels::changed(&before, &after, &bounds.inflated(margin), 0);
        assert!(inside > 200, "{style:?}");
        assert_eq!(outside, 0, "{style:?} painted outside its bounds");
        assert!(bounds.height() > 26.0 * 1.8, "{style:?} two lines are measured");
    }
}

#[test]
fn pill_and_banner_fill_their_box_and_invert_the_text() {
    for style in [TextStylePreset::Pill, TextStylePreset::Banner] {
        let (p, b) = text_render("Hi", style, 30.0, Rgba::opaque(0.1, 0.2, 0.7), W);
        assert!(p.at(b.mid_x() as i32, b.min_y() as i32 + 3).is_near(Px::rgb(26, 51, 179), 10), "{style:?} background");
        assert!(p.count(Some(b), |q| q.0 > 240 && q.1 > 240 && q.2 > 240) > 20, "{style:?} text is drawn in the contrasting colour");
    }
}

#[test]
fn outlined_text_has_contrasting_halo() {
    let (o, b) = text_render("W", TextStylePreset::Outlined, 70.0, Rgba::opaque(0.05, 0.05, 0.05), Rgba::opaque(0.5, 0.5, 0.5));
    assert!(o.count(Some(b.inflated(4.0)), |p| p.0 > 240) > 30, "halo of the opposite colour");
    assert!(o.count(Some(b), |p| p.0 < 40) > 30);
}

#[test]
fn mono_uses_even_advance_widths() {
    let width = |s: &str| {
        annotation(K::Text { origin: Point::ZERO, string: s.into(), font_size: 20.0, style: TextStylePreset::Mono }, W, 1.0)
            .bounds(&FontText)
            .width()
    };
    assert!((width("iiii") - width("WWWW")).abs() <= 0.5);
}
