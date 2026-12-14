//! A pin's geometry and words against the Swift app's (`fixtures/golden/pins`, written by
//! `swift run GoldenFixtures pins`): where a pin opens, zoom, Actual Size, nudging, an edge drag,
//! opacity, the panel's row titles and the pin's menu. All exact.

use cornermark::pins::model::{self, Arrow, Geometry, MIN_WIDTH};
use cornermark_core::geometry::{Rect, Size};
use rune::{PopupEntry, PopupMenu};
use serde_json::Value;

fn golden(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/pins").join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn rect(v: &Value) -> Rect {
    Rect::new(v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap(), v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn size(v: &Value) -> Size {
    Size::new(v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn pixels(v: &Value) -> (u32, u32) {
    let s = size(v);
    (s.width as u32, s.height as u32)
}

#[test]
fn a_pin_opens_where_swift_opens_it() {
    let g = golden("open.json");
    assert_eq!(g["minWidth"].as_f64(), Some(MIN_WIDTH));
    let cases = g["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 18);
    for case in cases {
        let pin = Geometry::open(pixels(&case["picture"]), case["pointScale"].as_f64().unwrap(), &rect(&case["screen"]));
        assert_eq!(pin.frame, rect(&case["frame"]), "{case}");
    }
}

#[test]
fn zoom_nudge_resize_and_opacity_match_swift() {
    let g = golden("pin.json");
    let mut pin = Geometry::open(pixels(&g["picture"]), 1.0, &rect(&g["screen"]));
    assert_eq!(pin.frame, rect(&g["opening"]));
    for z in g["zooms"].as_array().unwrap() {
        let factor = z["factor"].as_f64().unwrap_or(f64::INFINITY);
        pin.zoom(factor);
        assert_eq!(pin.frame, rect(&z["frame"]), "zoom by {factor}");
    }
    pin.reset_size();
    assert_eq!(pin.frame, rect(&g["actualSize"]));
    for n in g["nudges"].as_array().unwrap() {
        let arrow = match n["keyCode"].as_u64().unwrap() {
            123 => Some(Arrow::Left),
            124 => Some(Arrow::Right),
            125 => Some(Arrow::Down),
            126 => Some(Arrow::Up),
            _ => None,
        };
        assert_eq!(arrow.is_some(), n["handled"].as_bool().unwrap());
        if let Some(arrow) = arrow {
            pin.nudge(arrow, n["shift"].as_bool().unwrap());
        }
        let o = &n["origin"];
        assert_eq!((pin.frame.min_x(), pin.frame.min_y()), (o["x"].as_f64().unwrap(), o["y"].as_f64().unwrap()), "{n}");
    }
    for r in g["resizes"].as_array().unwrap() {
        assert_eq!(pin.will_resize(size(&r["proposed"])), size(&r["size"]), "{r}");
    }
    for o in g["opacities"].as_array().unwrap() {
        assert_eq!(model::opacity(o["set"].as_f64().unwrap()), o["alpha"].as_f64().unwrap(), "{o}");
    }
}

fn entries(menu: &PopupMenu) -> Value {
    Value::Array(
        menu.entries()
            .iter()
            .map(|e| match e {
                PopupEntry::Item(item) => {
                    serde_json::json!({"title": item.title(), "separator": false, "checked": item.is_checked()})
                }
                PopupEntry::Separator => serde_json::json!({"title": "", "separator": true, "checked": false}),
                PopupEntry::Submenu { title, menu, .. } => {
                    serde_json::json!({"title": title, "separator": false, "checked": false, "submenu": entries(menu)})
                }
                other => panic!("an entry Swift's menu has no kind of: {other:?}"),
            })
            .collect(),
    )
}

#[test]
fn the_panel_rows_and_the_pin_menu_say_what_swift_says() {
    let g = golden("texts.json");
    assert_eq!(g["windowTitle"].as_str(), Some(model::window_title().as_str()));
    let titles: Vec<String> = [(400, 300), (1280, 800), (12345, 7)].iter().enumerate().map(|(i, &p)| model::title(i + 1, p)).collect();
    assert_eq!(serde_json::to_value(titles).unwrap(), g["panelTitles"]);
    assert_eq!(entries(&model::menu(0.5)), g["menuAtHalfOpacity"]);
}
