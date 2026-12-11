//! The L10n check: the Rust code's strings against `Localization/`, as the Swift L10nCheck does.

use std::collections::BTreeMap;
use std::path::Path;

use l10n_check::{Report, Source, check, check_repo};

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap()
}

/// The real catalogs, by language code.
fn catalogs() -> BTreeMap<String, String> {
    let dir = repo().join("Localization");
    std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect()
}

fn run(code: &str, catalogs: &BTreeMap<String, String>) -> Report {
    check(&[Source { path: "crates/x/src/lib.rs".into(), text: code.into() }], catalogs)
}

fn edit(catalogs: &mut BTreeMap<String, String>, code: &str, f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
    let mut v: serde_json::Value = serde_json::from_str(&catalogs[code]).unwrap();
    f(v.as_object_mut().unwrap());
    catalogs.insert(code.into(), serde_json::to_string(&v).unwrap());
}

fn assert_problem(report: &Report, needle: &str) {
    assert!(report.problems.iter().any(|p| p.contains(needle)), "no problem mentioning {needle:?} in {:#?}", report.problems);
}

#[test]
fn the_repository_passes() {
    let report = check_repo(repo());
    assert!(report.problems.is_empty(), "{:#?}", report.problems);
    assert!(report.strings > 0, "the scan found no tr calls in the Rust code");
}

#[test]
fn every_kind_of_call_is_found_including_calls_split_over_lines() {
    let code = r##"
        fn view() {
            tr("Save");
            l10n::tr_args("Cornermark {version}", &[("version", v.into())]);
            tr_ctx("Capture", "button");
            tr_plural(
                "{count} day",
                "{count} days",
                n,
            );
            let k = tr_key(r#"General"#);
            // tr("Not code") in a comment is ignored, and so is "tr(\"in a string\")".
        }
        fn tr(english: &str) -> String { english.into() }
    "##;
    let report = run(code, &catalogs());
    assert!(report.problems.is_empty(), "{:#?}", report.problems);
    assert_eq!(report.strings, 5);
    assert_eq!(report.plurals, 1);
}

#[test]
fn a_string_the_catalogs_do_not_have_fails() {
    assert_problem(&run(r#"tr("A string nobody translated");"#, &catalogs()), "A string nobody translated");
}

#[test]
fn a_call_whose_english_is_not_a_literal_fails() {
    assert_problem(&run("tr(&label);", &catalogs()), "not a string literal");
    assert_problem(&run(r#"tr_plural("{count} day", other, n);"#, &catalogs()), "not a string literal");
}

#[test]
fn a_plural_used_as_text_or_with_another_one_form_fails() {
    assert_problem(&run(r#"tr("{count} days");"#, &catalogs()), "{count} days");
    assert_problem(&run(r#"tr_plural("{count} dayz", "{count} days", n);"#, &catalogs()), "{count} days");
}

#[test]
fn a_catalog_missing_a_key_or_keeping_a_stale_one_fails() {
    let mut c = catalogs();
    edit(&mut c, "de", |m| {
        m.remove("General");
        m.insert("Gone from the code".into(), "Weg".into());
    });
    let report = run("", &c);
    assert_problem(&report, "de: missing \"General\"");
    assert_problem(&report, "de: stale key \"Gone from the code\"");
}

#[test]
fn wrong_placeholders_or_plural_forms_fail() {
    let mut c = catalogs();
    edit(&mut c, "tr", |m| {
        m.insert("Cornermark {version}".into(), "Cornermark {versiyon}".into());
    });
    edit(&mut c, "pl", |m| {
        m.insert("{count} days".into(), serde_json::json!({"one": "{count} dzień", "other": "{count} dni"}));
    });
    edit(&mut c, "fr", |m| {
        m.insert("{count} days".into(), serde_json::json!({"one": "un jour", "many": "{count} jours", "other": "jours"}));
    });
    let report = run("", &c);
    assert_problem(&report, "tr: \"Cornermark {version}\" has placeholders");
    assert_problem(&report, "pl: \"{count} days\" has forms");
    assert_problem(&report, "fr: \"{count} days\" [other] must show {count}");
}

#[test]
fn a_missing_or_unknown_catalog_file_fails() {
    let mut c = catalogs();
    c.remove("sv");
    c.insert("xx".into(), "{}".into());
    let report = run("", &c);
    assert_problem(&report, "sv");
    assert_problem(&report, "xx.json is not a supported language");
}
