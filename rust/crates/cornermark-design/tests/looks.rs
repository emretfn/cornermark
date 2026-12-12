//! Each component takes the same colour role in each state as the Swift component
//! (`fixtures/golden/design/looks.json`), and the tokens are the Swift `DS` values (`tokens.json`).

use cornermark_design::look::{self, ButtonVariant, IconTone, InteractionState, Look, Selection, SurfaceStyle, Tone};
use cornermark_design::{Elevation, Role, motion, radius, size, space, text};
use serde_json::{Value, json};

fn fixture(name: &str) -> Value {
    let path = format!("{}/../../../fixtures/golden/design/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The fixture names a colour by finding it among the Swift roles by identity, and Swift's
/// `borderSubtle` is the `separator` object itself, so it is written `separator`.
fn name(role: Option<Role>) -> Value {
    role.map_or(Value::Null, |r| json!(if r == Role::BorderSubtle { "separator" } else { r.name() }))
}

fn look_json(l: Look) -> Value {
    json!({ "fill": name(l.fill), "text": name(Some(l.text)), "border": name(l.border) })
}

fn by_state(f: impl Fn(InteractionState) -> Value) -> Value {
    InteractionState::ALL.iter().map(|s| (s.name().to_owned(), f(*s))).collect::<serde_json::Map<_, _>>().into()
}

#[test]
fn buttons_match_swift() {
    let names = ["primary", "secondary", "ghost", "danger", "dangerGhost"];
    for (variant, n) in ButtonVariant::ALL.into_iter().zip(names) {
        assert_eq!(by_state(|s| look_json(variant.look(s))), fixture("looks.json")["button"][n], "button {n}");
    }
}

#[test]
fn icon_buttons_match_swift() {
    let all = fixture("looks.json");
    for (tone, t) in [(IconTone::Plain, "plain"), (IconTone::Overlay, "overlay"), (IconTone::Round, "round")] {
        for (selection, s) in
            [(Selection::Accent, "accent"), (Selection::Neutral, "neutral"), (Selection::Inverse, "inverse"), (Selection::Tile, "tile")]
        {
            for (selected, sel) in [(false, "unselected"), (true, "selected")] {
                let key = format!("{t}/{s}/{sel}");
                assert_eq!(by_state(|st| look_json(look::icon_button(tone, selected, selection, st))), all["iconButton"][&key], "{key}");
            }
        }
    }
}

#[test]
fn checkboxes_sidebar_items_segments_selects_and_badges_match_swift() {
    let all = fixture("looks.json");
    for (on, k) in [(false, "off"), (true, "on")] {
        let actual = by_state(|s| {
            let l = look::checkbox(on, s);
            json!({ "fill": name(l.fill), "border": name(l.border), "mark": name(Some(l.mark)), "text": name(Some(l.text)) })
        });
        assert_eq!(actual, all["checkbox"][k], "checkbox {k}");
    }
    for (selected, k) in [(false, "unselected"), (true, "selected")] {
        let actual = by_state(|s| {
            let l = look::sidebar_item(selected, s);
            json!({ "fill": name(l.fill), "symbol": name(Some(l.symbol)), "title": name(Some(l.title)) })
        });
        assert_eq!(actual, all["sidebarItem"][k], "sidebar item {k}");
        for (kind, labelled, quiet) in [("symbol", false, false), ("label", true, false), ("quiet", false, true)] {
            let key = format!("tiles/{kind}/{k}");
            assert_eq!(by_state(|s| look_json(look::segment_tile(selected, s, labelled, quiet))), all["segments"][&key], "{key}");
        }
        assert_eq!(by_state(|s| look_json(look::segment_track(selected, s))), all["segments"][format!("track/{k}")], "track {k}");
    }
    assert_eq!(by_state(|s| look_json(look::select(s))), all["select"]);
    for (tone, k) in Tone::ALL.into_iter().zip(["neutral", "accent", "danger", "warning", "success"]) {
        let (fill, border, text) = tone.look();
        assert_eq!(json!({ "fill": fill.name(), "border": border.name(), "text": text.name() }), all["badge"][k], "badge {k}");
    }
}

#[test]
fn surfaces_and_tokens_match_swift() {
    let all = fixture("looks.json");
    let tokens = fixture("tokens.json");
    let elevation = |e: Elevation| {
        let layer = |l: cornermark_design::ShadowLayer| json!({ "offsetY": l.offset_y, "blur": l.blur, "alpha": l.alpha });
        json!({ "contact": layer(e.contact), "ambient": layer(e.ambient), "highlightAlpha": e.highlight_alpha })
    };
    for (style, k) in SurfaceStyle::ALL.into_iter().zip(["hud", "raised", "floating", "panel"]) {
        let l = style.look();
        let level = l.elevation.map(|e| {
            [("raised", Elevation::RAISED), ("hud", Elevation::HUD), ("floating", Elevation::FLOATING)]
                .into_iter()
                .find(|(_, x)| *x == e)
                .unwrap()
                .0
        });
        let actual = json!({ "fill": name(Some(l.fill)), "border": name(Some(l.border)), "radius": l.radius, "elevation": level });
        assert_eq!(actual, all["surface"][k], "surface {k}");
    }
    let close = |a: f64, b: &Value| assert!((a - b.as_f64().unwrap()).abs() < 1e-6, "{a} != {b}");
    for (k, e) in [("raised", Elevation::RAISED), ("hud", Elevation::HUD), ("floating", Elevation::FLOATING)] {
        let actual = elevation(e);
        for layer in ["contact", "ambient"] {
            for f in ["offsetY", "blur", "alpha"] {
                close(actual[layer][f].as_f64().unwrap(), &tokens["elevation"][k][layer][f]);
            }
        }
        close(e.highlight_alpha.into(), &tokens["elevation"][k]["highlightAlpha"]);
    }
    for (a, b) in space::ALL.iter().zip(tokens["space"].as_array().unwrap()) {
        close((*a).into(), b);
    }
    for (k, v) in [
        ("controlSmall", size::CONTROL_SMALL),
        ("control", size::CONTROL),
        ("controlLarge", size::CONTROL_LARGE),
        ("controlXLarge", size::CONTROL_XLARGE),
        ("iconSmall", size::ICON_SMALL),
        ("icon", size::ICON),
        ("iconLarge", size::ICON_LARGE),
        ("iconXLarge", size::ICON_XLARGE),
    ] {
        close(v.into(), &tokens["size"][k]);
    }
    for (k, v) in [("xs", radius::XS), ("sm", radius::SM), ("md", radius::MD), ("lg", radius::LG), ("xl", radius::XL)] {
        close(v.into(), &tokens["radius"][k]);
    }
    // NSFont.Weight raw values: regular 0, medium 0.23, semibold 0.3.
    let weight = |w: f64| match w {
        0.0 => 400.0,
        x if (x - 0.23).abs() < 1e-3 => 500.0,
        x if (x - 0.3).abs() < 1e-3 => 600.0,
        x => panic!("unexpected weight {x}"),
    };
    for (k, s) in [
        ("title", text::TITLE),
        ("heading", text::HEADING),
        ("body", text::BODY),
        ("bodyStrong", text::BODY_STRONG),
        ("label", text::LABEL),
        ("caption", text::CAPTION),
        ("captionStrong", text::CAPTION_STRONG),
        ("readout", text::READOUT),
        ("readoutLarge", text::READOUT_LARGE),
        ("numeral", text::NUMERAL),
    ] {
        let t = &tokens["text"][k];
        close(s.size.into(), &t["size"]);
        close(s.line_height.into(), &t["lineHeight"]);
        assert_eq!(f64::from(s.weight), weight(t["weight"].as_f64().unwrap()), "{k} weight");
        assert_eq!(s.family == rune::tok::Family::Mono, t["design"] == "monospaced", "{k} design");
    }
    let m = &tokens["motion"];
    for (k, v) in [("press", motion::PRESS), ("fast", motion::FAST), ("base", motion::BASE), ("slow", motion::SLOW)] {
        close(v.into(), &m[k]);
    }
    close(motion::PRESS_SCALE.into(), &m["pressScale"]);
    close(motion::ENTER_SCALE.into(), &m["enterScale"]);
    for (curve, k) in [(motion::EASE_OUT, "easeOut"), (motion::EASE_IN_OUT, "easeInOut")] {
        for (a, b) in curve.iter().zip(m[k].as_array().unwrap()) {
            close((*a).into(), b);
        }
    }
}
