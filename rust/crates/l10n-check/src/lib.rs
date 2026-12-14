//! Checks the interface translations against the code: the port of the Swift `L10nCheck`.
//!
//! The 40 catalogs in `Localization/` are shared with the Swift app, and `en.json` is still
//! generated from the Swift code (`swift run L10nCheck --write`). This check makes sure that:
//!
//! - every `tr`, `tr_args`, `tr_ctx`, `tr_ctx_args`, `tr_key`, `tr_key_ctx`, `tr_plural` and
//!   `tr_plural_args` call in the Rust code has string literals for its English, and that English
//!   is in `en.json` with the same kind (text, or plural with the same `one` form);
//! - every language has a catalog with exactly `en.json`'s keys, the same placeholders, and the
//!   plural forms its CLDR rules need.

mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cornermark_l10n::{Language, PluralCategory, english_text};
use serde_json::{Map, Value};

pub use scan::{Use, scan};

/// One Rust source file.
#[derive(Clone, Debug)]
pub struct Source {
    /// Shown in problems; relative to the `rust/` folder.
    pub path: String,
    pub text: String,
}

/// What the check found.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Distinct strings the Rust code uses.
    pub strings: usize,
    /// Of those, plurals.
    pub plurals: usize,
    /// Catalogs checked (every language but English).
    pub translations: usize,
    pub problems: Vec<String>,
}

impl Report {
    /// The summary the tool prints, ending in `RESULT ok` or `RESULT <n> problems`.
    pub fn render(&self) -> String {
        let mut out = format!(
            "{} strings ({} plural) in the Rust code, {} of {} translations present\n",
            self.strings,
            self.plurals,
            self.translations,
            Language::ALL.len() - 1
        );
        for p in &self.problems {
            out.push_str(&format!("FAIL {p}\n"));
        }
        if self.problems.is_empty() {
            out.push_str("RESULT ok\n");
        } else {
            out.push_str(&format!("RESULT {} problems\n", self.problems.len()));
        }
        out
    }
}

/// Crates whose sources are not scanned: the runtime itself and this check.
const SKIPPED_CRATES: [&str; 2] = ["cornermark-l10n", "l10n-check"];

/// Checks the repository at `root` (the folder holding `rust/` and `Localization/`).
pub fn check_repo(root: &Path) -> Report {
    let mut sources = Vec::new();
    let crates = root.join("rust").join("crates");
    if let Ok(entries) = std::fs::read_dir(&crates) {
        let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        dirs.sort();
        for dir in dirs {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if SKIPPED_CRATES.contains(&name.as_str()) {
                continue;
            }
            collect_rs(&dir.join("src"), &root.join("rust"), &mut sources);
        }
    }
    let mut catalogs = BTreeMap::new();
    if let Ok(entries) = std::fs::read_dir(root.join("Localization")) {
        for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
            if path.extension().is_some_and(|e| e == "json")
                && let (Some(stem), Ok(text)) = (path.file_stem(), std::fs::read_to_string(&path))
            {
                catalogs.insert(stem.to_string_lossy().into_owned(), text);
            }
        }
    }
    check(&sources, &catalogs)
}

fn collect_rs(dir: &Path, base: &Path, out: &mut Vec<Source>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs(&path, base, out);
        } else if path.extension().is_some_and(|e| e == "rs")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            let shown = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            out.push(Source { path: shown, text: text.replace("\r\n", "\n") });
        }
    }
}

/// Checks `sources` against `catalogs` (JSON text by language code, `en` included).
pub fn check(sources: &[Source], catalogs: &BTreeMap<String, String>) -> Report {
    let mut report = Report::default();
    let mut problems = Vec::new();

    // The strings the Rust code uses.
    let mut used: BTreeMap<String, (Use, String)> = BTreeMap::new();
    for source in sources {
        for (line, found) in scan(&source.text) {
            let site = format!("{}:{line}", source.path);
            match found {
                Err(why) => problems.push(format!("{site}: {why}")),
                Ok(u) => {
                    let key = u.key().to_owned();
                    if let Some((prior, first)) = used.get(&key) {
                        if *prior != u {
                            problems.push(format!("{site}: \"{key}\" is used as both {prior:?} and {u:?} (first at {first})"));
                        }
                    } else {
                        used.insert(key, (u, site));
                    }
                }
            }
        }
    }
    report.strings = used.len();
    report.plurals = used.values().filter(|(u, _)| matches!(u, Use::Plural { .. })).count();

    // Language files.
    for code in catalogs.keys() {
        if Language::from_code(code).is_none() {
            problems.push(format!("Localization/{code}.json is not a supported language"));
        }
    }
    let Some(english) = catalogs.get("en").and_then(|t| parse_object(t)) else {
        problems.push("Localization/en.json missing or not a JSON object".into());
        report.problems = problems;
        return report;
    };

    // The Rust code against en.json (which the Swift code generates).
    for (key, (u, site)) in &used {
        match (u, english.get(key)) {
            (_, None) => problems.push(format!(
                "{site}: \"{key}\" is not in Localization/en.json; add the string to the Swift code too and run swift run L10nCheck --write"
            )),
            (Use::Text { .. }, Some(Value::String(_))) => {}
            (Use::Plural { one, .. }, Some(Value::Object(forms))) => {
                if forms.get("one").and_then(Value::as_str) != Some(one.as_str()) {
                    problems.push(format!("{site}: \"{key}\" has the English one form \"{one}\", en.json has {:?}", forms.get("one")));
                }
            }
            (Use::Text { .. }, Some(_)) => problems.push(format!("{site}: \"{key}\" is a plural in en.json; use tr_plural")),
            (Use::Plural { .. }, Some(_)) => problems.push(format!("{site}: \"{key}\" is not a plural in en.json; use tr")),
        }
    }

    // Every translation against en.json.
    for language in Language::ALL.into_iter().filter(|l| *l != Language::En) {
        let code = language.code();
        let Some(dict) = catalogs.get(code).and_then(|t| parse_object(t)) else {
            problems.push(format!("{code}: Localization/{code}.json missing or not a JSON object"));
            continue;
        };
        report.translations += 1;
        check_catalog(language, &english, &dict, &mut problems);
    }
    report.problems = problems;
    report
}

fn parse_object(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// The `{name}` placeholders of `s`, sorted, repeats kept.
fn placeholders(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j < b.len() && b[j] == b'}' && j > start && b[start].is_ascii_alphabetic() {
                out.push(s[start..j].to_owned());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out.sort();
    out
}

fn check_catalog(language: Language, english: &Map<String, Value>, dict: &Map<String, Value>, problems: &mut Vec<String>) {
    let code = language.code();
    let required: BTreeSet<&str> = language.required_plural_categories().iter().map(|c| c.as_str()).collect();
    let mut missing = 0;
    for (key, english_value) in english {
        let Some(value) = dict.get(key) else {
            missing += 1;
            problems.push(format!("{code}: missing \"{key}\""));
            continue;
        };
        let expected = placeholders(english_text(key));
        if english_value.is_string() {
            let Some(s) = value.as_str() else {
                problems.push(format!("{code}: \"{key}\" must be a string"));
                continue;
            };
            if s.trim().is_empty() {
                problems.push(format!("{code}: \"{key}\" is empty"));
            }
            if placeholders(s) != expected {
                problems.push(format!("{code}: \"{key}\" has placeholders {:?}, English has {expected:?}", placeholders(s)));
            }
        } else {
            let Some(forms) = value.as_object() else {
                problems.push(format!("{code}: \"{key}\" must be an object of plural forms"));
                continue;
            };
            let given: BTreeSet<&str> = forms.keys().filter_map(|k| PluralCategory::from_name(k)).map(|c| c.as_str()).collect();
            if given.len() != forms.len() {
                problems.push(format!("{code}: \"{key}\" has a key that is not a plural category"));
            }
            if given != required {
                problems.push(format!("{code}: \"{key}\" has forms {given:?}, needs {required:?}"));
            }
            // A form may leave the number out ("one day"), but must not invent or drop any other placeholder.
            let others: Vec<&String> = expected.iter().filter(|p| *p != "count").collect();
            for (category, form) in forms {
                let Some(s) = form.as_str() else {
                    problems.push(format!("{code}: \"{key}\" [{category}] must be a string"));
                    continue;
                };
                let got = placeholders(s);
                let got_others: Vec<&String> = got.iter().filter(|p| *p != "count").collect();
                if got_others != others || got.iter().filter(|p| *p == "count").count() > 1 {
                    problems.push(format!("{code}: \"{key}\" [{category}] has placeholders {got:?}, English has {expected:?}"));
                }
                if s.trim().is_empty() {
                    problems.push(format!("{code}: \"{key}\" [{category}] is empty"));
                }
            }
            if let Some(other) = forms.get("other").and_then(Value::as_str)
                && !placeholders(other).iter().any(|p| p == "count")
                && expected.iter().any(|p| p == "count")
            {
                problems.push(format!("{code}: \"{key}\" [other] must show {{count}}"));
            }
        }
    }
    for key in dict.keys() {
        if !english.contains_key(key) {
            problems.push(format!("{code}: stale key \"{key}\" no longer in the code"));
        }
    }
    if missing > 0 {
        problems.push(format!("{code}: {missing} missing"));
    }
}
