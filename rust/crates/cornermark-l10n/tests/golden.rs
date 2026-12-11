//! Plural and translation lookups against F1's golden fixtures (`fixtures/golden/l10n/`), written
//! by the Swift app's own runtime (`swift run GoldenFixtures l10n`). Every language.

use cornermark_l10n::{Arg, Language, Localizer};
use serde_json::Value;

fn golden(name: &str) -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/l10n/");
    let text = std::fs::read_to_string(format!("{path}{name}")).unwrap_or_else(|e| panic!("{path}{name}: {e}"));
    serde_json::from_str(&text).expect("fixture is JSON")
}

fn language(code: &str) -> Language {
    Language::from_code(code).unwrap_or_else(|| panic!("{code} is not a language"))
}

#[test]
fn plural_categories_match_swift_for_every_language() {
    let all = golden("plural-categories.json");
    let all = all.as_object().unwrap();
    assert_eq!(all.len(), Language::ALL.len());
    for (code, counts) in all {
        let lang = language(code);
        for (n, want) in counts.as_object().unwrap() {
            assert_eq!(lang.plural_category(n.parse().unwrap()).as_str(), want.as_str().unwrap(), "{code} n={n}");
        }
    }
}

fn arg(v: &Value) -> Arg<'static> {
    match v {
        Value::String(s) => Arg::from(s.clone()),
        Value::Number(n) if n.is_i64() => Arg::Int(n.as_i64().unwrap()),
        Value::Number(n) => Arg::Float(n.as_f64().unwrap()),
        other => panic!("unexpected placeholder value {other}"),
    }
}

#[test]
fn lookups_match_swift_for_every_language() {
    let all = golden("lookups.json");
    let all = all.as_object().unwrap();
    assert_eq!(all.len(), Language::ALL.len());
    let mut checked = 0;
    for (code, rows) in all {
        // The fixtures ran on a Mac set to en_US, so English keeps en_US and the rest use their defaults.
        let l10n = Localizer::with_system_locale(language(code), "en_US");
        for row in rows.as_array().unwrap().iter().filter(|r| r.get("key").is_some()) {
            let key = row["key"].as_str().unwrap();
            let args: Vec<(String, Arg<'static>)> =
                row["args"].as_object().unwrap().iter().map(|(name, v)| (name.clone(), arg(v))).collect();
            let args: Vec<(&str, Arg<'static>)> = args.iter().map(|(n, a)| (n.as_str(), a.clone())).collect();
            let got = match row.get("count") {
                Some(count) => l10n.tr_plural(row["one"].as_str().unwrap(), key, count.as_i64().unwrap(), &args),
                None => l10n.tr(key, &args),
            };
            assert_eq!(got, row["output"].as_str().unwrap(), "{code}: {row}");
            checked += 1;
        }
    }
    assert!(checked > 40 * 100, "only {checked} lookups checked");
}
