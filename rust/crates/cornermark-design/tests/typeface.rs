//! One typeface on every platform (DESIGN.md "Tipografi"): Inter for text, IBM Plex Mono for
//! readouts, never the system's UI fonts; scripts Inter lacks fall back to the system's fonts and
//! render.

use cornermark_design::{FAMILIES, Theme, register_fonts, text};
use rune::{AppSpec, Cx, El, Env, col};

/// Each string with the family its text resolved to and its drawn width.
fn resolve(strings: &[(&'static str, rune::TextStyle)]) -> Vec<(String, Option<String>, f32)> {
    fn view(s: &Vec<(&'static str, rune::TextStyle)>, cx: &mut Cx<Vec<(&'static str, rune::TextStyle)>>) -> El {
        let t = Theme::from_cx(cx);
        let mut c = col();
        for (text, style) in s {
            c = c.child(cornermark_design::label(t, *text, *style, cornermark_design::Role::TextPrimary));
        }
        c
    }
    register_fonts();
    let app = rune::App::new(AppSpec { families: FAMILIES, ..AppSpec::new("Typeface", (600.0, 400.0), Vec::new, view) });
    let mut rt = app.headless_runtime((600.0, 400.0), Env::new(false, 1.0));
    rt.update(move |s, _| s.extend_from_slice(strings));
    rt.frame(0.0);
    let all = rt.elements();
    strings
        .iter()
        .map(|(text, _)| {
            let e = all.iter().find(|e| e.text.as_deref() == Some(*text)).unwrap_or_else(|| panic!("no text {text}"));
            (text.to_string(), e.text_style.as_ref().and_then(|s| s.family.clone()), e.text_size.map_or(0.0, |s| s[0]))
        })
        .collect()
}

#[test]
fn latin_text_is_inter_and_readouts_are_ibm_plex_mono_on_every_platform() {
    let got = resolve(&[("Capture", text::BODY), ("Kaydırmalı yakalama", text::LABEL), ("1,240 px", text::READOUT_LARGE)]);
    assert_eq!(got[0].1.as_deref(), Some("Inter"), "{got:?}");
    assert_eq!(got[1].1.as_deref(), Some("Inter"), "{got:?}");
    assert_eq!(got[2].1.as_deref(), Some("IBM Plex Mono"), "{got:?}");
}

#[test]
fn scripts_inter_lacks_fall_back_to_a_system_font_and_render() {
    let got = resolve(&[
        ("لقطة الشاشة", text::BODY),
        ("スクリーンショット", text::BODY),
        ("ภาพหน้าจอ", text::BODY),
        ("צילום מסך", text::BODY),
        ("स्क्रीनशॉट", text::BODY),
    ]);
    for (text, family, width) in got {
        let family = family.unwrap_or_else(|| panic!("{text}: no font"));
        assert!(family != "Inter" && family != "IBM Plex Mono", "{text}: drawn in {family}, which has no glyphs for it");
        assert!(width > 20.0, "{text}: {width} points wide in {family}, so it did not render");
    }
}
