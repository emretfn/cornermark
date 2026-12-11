//! Lookups compared with the Swift runtime (`Sources/CornermarkL10n`), the oracle for the port.
//!
//! `tests/fixtures/swift-lookups.json` was written by `tests/fixtures/swift-lookups.swift` (see its
//! header for the command) from the Swift sources and the shared `Localization/` catalogs. Every
//! language and every catalog key is covered: plural categories, plural lookups for a range of
//! counts, translated strings with placeholders and contexts, number formatting, and the pseudo
//! language.

use cornermark_l10n::{Arg, Language, Localizer};
use serde_json::Value;

fn oracle() -> Value {
    let text = include_str!("fixtures/swift-lookups.json");
    serde_json::from_str(text).expect("fixture is JSON")
}

fn language(code: &str) -> Language {
    Language::from_code(code).unwrap_or_else(|| panic!("{code} is not a language"))
}

fn ints(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).collect()
}

#[test]
fn plural_categories_match_swift_for_every_language() {
    let o = oracle();
    let counts = ints(&o["counts"]);
    let all = o["plural_categories"].as_object().unwrap();
    assert_eq!(all.len(), Language::ALL.len());
    for (code, expected) in all {
        let lang = language(code);
        let got: Vec<&str> = counts.iter().map(|&n| lang.plural_category(n).as_str()).collect();
        let expected: Vec<&str> = expected.as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
        assert_eq!(got, expected, "{code}");
        let mut required: Vec<&str> = lang.required_plural_categories().iter().map(|c| c.as_str()).collect();
        required.sort();
        let want: Vec<&str> = o["required_categories"][code].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect();
        assert_eq!(required, want, "{code} required categories");
    }
}

/// The `{name}` placeholders of `s` other than `count`, each filled with `<name>` as the oracle did.
fn sample_args(key: &str) -> Vec<(String, Arg<'static>)> {
    let mut names: Vec<String> = Vec::new();
    let mut rest = key;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        let name = &after[..end];
        if !name.is_empty()
            && name != "count"
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_owned());
        }
        rest = &after[end..];
    }
    names.into_iter().map(|n| (n.clone(), Arg::from(format!("<{n}>")))).collect()
}

fn borrowed<'a>(args: &'a [(String, Arg<'static>)]) -> Vec<(&'a str, Arg<'static>)> {
    args.iter().map(|(n, a)| (n.as_str(), a.clone())).collect()
}

#[test]
fn translations_with_placeholders_and_contexts_match_swift_for_every_language() {
    let o = oracle();
    for (code, lookups) in o["text"].as_object().unwrap() {
        let l10n = Localizer::new(language(code));
        for (key, expected) in lookups.as_object().unwrap() {
            let args = sample_args(key);
            assert_eq!(l10n.tr(key, &borrowed(&args)), expected.as_str().unwrap(), "{code}: {key}");
        }
    }
}

/// The English `one` form of a plural key, from `Localization/en.json`.
fn english_one(key: &str) -> String {
    english_one_opt(key).unwrap_or_else(|| panic!("{key} is not a plural in en.json"))
}

#[test]
fn plural_lookups_match_swift_for_every_language_and_count() {
    let o = oracle();
    let counts = ints(&o["counts"]);
    for (code, keys) in o["plural"].as_object().unwrap() {
        let l10n = Localizer::new(language(code));
        for (key, expected) in keys.as_object().unwrap() {
            let one = english_one(key);
            let args = sample_args(key);
            for (n, want) in counts.iter().zip(expected.as_array().unwrap()) {
                assert_eq!(l10n.tr_plural(&one, key, *n, &borrowed(&args)), want.as_str().unwrap(), "{code}: {key} n={n}");
            }
        }
    }
}

#[test]
fn numbers_in_placeholders_are_written_as_swift_writes_them() {
    let o = oracle();
    let ints = ints(&o["ints"]);
    let doubles: Vec<f64> = o["doubles"].as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect();
    let mut wrong = Vec::new();
    for (code, expected) in o["numbers"].as_object().unwrap() {
        let l10n = Localizer::new(language(code));
        for (n, want) in ints.iter().zip(expected["ints"].as_array().unwrap()) {
            let got = l10n.tr("{value}", &[("value", Arg::Int(*n))]);
            if got != want.as_str().unwrap() {
                wrong.push(format!("{code} {n}: got {got:?}, Swift {want}"));
            }
        }
        for (n, want) in doubles.iter().zip(expected["doubles"].as_array().unwrap()) {
            let got = l10n.tr("{value}", &[("value", Arg::Float(*n))]);
            if got != want.as_str().unwrap() {
                wrong.push(format!("{code} {n}: got {got:?}, Swift {want}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} numbers differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_pseudo_language_wraps_every_string_as_swift_does() {
    let o = oracle();
    let l10n = Localizer::pseudo(Language::Ar, |s| format!("‹{s}›"));
    for (entry, expected) in o["pseudo_ar"].as_object().unwrap() {
        let want = expected.as_str().unwrap();
        let got = match entry.rsplit_once(" #") {
            Some((key, n)) if english_one_opt(key).is_some() => {
                let args = sample_args(key);
                l10n.tr_plural(&english_one(key), key, n.parse().unwrap(), &borrowed(&args))
            }
            _ => l10n.tr(entry, &borrowed(&sample_args(entry))),
        };
        assert_eq!(got, want, "{entry}");
    }
}

fn english_one_opt(key: &str) -> Option<String> {
    let en: Value = serde_json::from_str(include_str!("../../../../Localization/en.json")).unwrap();
    en[key]["one"].as_str().map(str::to_owned)
}
