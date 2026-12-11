//! Every colour role resolves to what the Swift app draws, in light and dark, with and without
//! Increase Contrast (`fixtures/golden/design/colors.json`, written by `swift run GoldenFixtures design`).

use cornermark_design::{Appearance, Role, Srgb};
use serde_json::Value;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/design/colors.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn srgb(v: &Value) -> Srgb {
    let c: Vec<f64> = v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    Srgb { r: c[0], g: c[1], b: c[2], a: c[3] }
}

fn assert_close(actual: Srgb, expected: Srgb, what: &str) {
    let d = [actual.r - expected.r, actual.g - expected.g, actual.b - expected.b, actual.a - expected.a];
    assert!(d.iter().all(|x| x.abs() < 1e-6), "{what}: {actual:?} != {expected:?}");
}

#[test]
fn every_role_matches_the_swift_colour_in_each_appearance() {
    let fixture = fixture();
    let roles = fixture.as_object().unwrap();
    let mut checked = 0;
    for (name, by_appearance) in roles {
        if name == "hudBase" {
            continue;
        }
        let role = Role::from_name(name).unwrap_or_else(|| panic!("no role named {name}"));
        for (key, dark, increased) in
            [("light", false, false), ("dark", true, false), ("lightIncreased", false, true), ("darkIncreased", true, true)]
        {
            let look = Appearance { dark, increased_contrast: increased, ..Appearance::default() };
            assert_close(look.srgb(role), srgb(&by_appearance[key]), &format!("{name} in {key}"));
        }
        checked += 1;
    }
    assert_eq!(checked, Role::ALL.len() - 1, "every role but bgHud has a Swift value");
}

#[test]
fn the_hud_is_dark_at_88_percent_and_opaque_with_reduce_transparency() {
    let base = srgb(&fixture()["hudBase"]);
    for dark in [false, true] {
        let look = Appearance { dark, ..Appearance::default() };
        assert_close(look.srgb(Role::BgHud), Srgb { a: 0.88, ..base }, "bgHud");
        let opaque = Appearance { reduced_transparency: true, ..look };
        assert_close(opaque.srgb(Role::BgHud), base, "bgHud with Reduce Transparency");
    }
}
