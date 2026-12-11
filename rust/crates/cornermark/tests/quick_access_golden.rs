//! The Quick Access card's geometry against the Swift app's (`fixtures/golden/quick-access`,
//! written by `swift run GoldenFixtures quick-access`): stack frames in every corner and size, the
//! actions a card offers, each button's frame at every card width in both directions, and the
//! thumbnail's size. All exact.

use cornermark::quick_access::model::{ButtonMetrics, CardAction, CardLayout, RecordingFormat, layout, thumbnail_size};
use cornermark::settings::{ScreenCorner, Size3};
use cornermark_core::geometry::{Rect, Size};
use serde_json::Value;

fn golden(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/quick-access").join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn rect(v: &Value) -> Rect {
    Rect::new(v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap(), v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn size(v: &Value) -> Size {
    Size::new(v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

#[test]
fn cards_stack_in_each_corner_where_swift_puts_them() {
    let g = golden("layout.json");
    assert_eq!(g["margin"].as_f64(), Some(layout::MARGIN));
    assert_eq!(g["spacing"].as_f64(), Some(layout::SPACING));
    let cases = g["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2 * 4 * 3);
    for case in cases {
        let bounds = rect(&case["bounds"]);
        let corner = ScreenCorner::from_raw(case["corner"].as_str().unwrap()).unwrap();
        let size3 = Size3::from_raw(case["size"].as_str().unwrap()).unwrap();
        let width = layout::card_width(size3);
        assert_eq!(Some(width), case["cardWidth"].as_f64());
        let card = layout::card_size(width);
        assert_eq!(card, size(&case["cardSize"]));
        let want: Vec<Rect> = case["frames"].as_array().unwrap().iter().map(rect).collect();
        let got = layout::frames(want.len(), card, corner, &bounds);
        assert_eq!(got, want, "{case}");
        let fits: Vec<bool> = case["fits"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
        assert_eq!(got.iter().map(|f| layout::contains(&bounds, f)).collect::<Vec<_>>(), fits, "{case}");
    }
}

#[test]
fn cards_offer_swift_s_actions_in_swift_s_order() {
    let g = golden("actions.json");
    let names = |a: &[CardAction]| a.iter().map(|a| a.name()).collect::<Vec<_>>();
    let want = |k: &str| g[k].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(names(CardAction::offered(None, false)), want("picture"));
    assert_eq!(names(CardAction::offered(Some(RecordingFormat::Video), false)), want("video"));
    assert_eq!(names(CardAction::offered(Some(RecordingFormat::Project), false)), want("project"));
    assert_eq!(names(CardAction::offered(Some(RecordingFormat::Gif), false)), want("gif"));
    assert_eq!(names(CardAction::offered(Some(RecordingFormat::Video), true)), want("export"));
    let corners: Vec<_> = CardAction::ALL.iter().copied().filter(|a| a.is_corner()).collect();
    assert_eq!(names(&corners), want("corners"));
    for a in CardAction::ALL {
        assert_eq!(g["symbols"][a.name()].as_str(), Some(a.symbol()), "{}", a.name());
        assert!(cornermark_design::glyph::named(a.symbol()).is_some(), "the icon set draws {}", a.symbol());
    }
}

#[test]
fn a_card_lays_out_its_buttons_as_swift_does_in_both_directions() {
    let cases = golden("cards.json");
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 9 * 2);
    for case in cases {
        let width = case["width"].as_f64().unwrap();
        let card = layout::card_size(width);
        assert_eq!(card, size(&case["cardSize"]));
        let m = ButtonMetrics::for_card(width);
        let wm = &case["metrics"];
        assert_eq!(
            (m.corner, m.corner_glyph, m.action, m.action_glyph),
            (
                wm["corner"].as_f64().unwrap(),
                wm["cornerGlyph"].as_f64().unwrap(),
                wm["action"].as_f64().unwrap(),
                wm["actionGlyph"].as_f64().unwrap()
            ),
            "metrics at {width}"
        );
        let rtl = case["rightToLeft"].as_bool().unwrap();
        let got = CardLayout::new(card, CardAction::offered(None, false), rtl);
        let buttons = case["buttons"].as_object().unwrap();
        assert_eq!(buttons.len(), got.buttons.len());
        for (action, frame, glyph) in &got.buttons {
            let want = &buttons[action.name()];
            let r = rect(&want["frame"]);
            assert_eq!(*frame, [r.min_x(), r.min_y(), r.width(), r.height()], "{} at {width} rtl {rtl}", action.name());
            assert_eq!(Some(*glyph), want["glyph"].as_f64(), "{} glyph at {width}", action.name());
        }
    }
}

#[test]
fn thumbnails_keep_swift_s_pixel_size() {
    for case in golden("thumbnails.json").as_array().unwrap() {
        let input = size(&case["input"]);
        let max = case["maxPixel"].as_u64().unwrap() as u32;
        let want = (case["output"]["width"].as_u64().unwrap() as u32, case["output"]["height"].as_u64().unwrap() as u32);
        assert_eq!(thumbnail_size(input.width as u32, input.height as u32, max), want, "{case}");
    }
}
