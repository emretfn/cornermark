//! Versions, releases, release notes and the release history against the Swift app's answers
//! (fixtures/golden/updates, from `Update.swift` and `WhatsNewWindow.swift`). Two of the inputs are
//! real GitHub answers, recorded; nothing here asks GitHub.

use std::cmp::Ordering;

use cornermark_core::update::{AppRelease, AppVersion, ReleaseEntry, ReleaseNotes, WhatsNewContent};
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/updates");

fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/{name}")).expect("fixture")).expect("json")
}

fn text(v: &Value) -> &str {
    v.as_str().expect("a string")
}

fn version_text(v: Option<AppVersion>) -> Value {
    v.map_or(Value::Null, |v| Value::String(v.to_string()))
}

/// Sections without the translated title: the English display titles are the shell's (tested there).
fn sections(notes: &ReleaseNotes) -> Vec<(String, Vec<String>)> {
    notes.sections.iter().map(|s| (s.title.clone(), s.items.clone())).collect()
}

fn swift_sections(v: &Value) -> Vec<(String, Vec<String>)> {
    v.as_array()
        .expect("sections")
        .iter()
        .map(|s| (text(&s["title"]).to_owned(), s["items"].as_array().unwrap().iter().map(|i| text(i).to_owned()).collect()))
        .collect()
}

#[test]
fn versions_parse_and_order_as_in_swift() {
    let f = fixture("versions.json");
    for row in f["parse"].as_array().unwrap() {
        let input = text(&row["input"]);
        assert_eq!(version_text(AppVersion::parse(input)), row["version"], "AppVersion({input:?})");
    }
    for row in f["order"].as_array().unwrap() {
        let (a, b) = (AppVersion::parse(text(&row[0])).unwrap(), AppVersion::parse(text(&row[1])).unwrap());
        let want = match text(&row[2]) {
            "<" => Ordering::Less,
            "=" => Ordering::Equal,
            _ => Ordering::Greater,
        };
        assert_eq!(a.cmp(&b), want, "{a} vs {b}");
    }
}

#[test]
fn the_latest_release_reads_as_in_swift() {
    for row in fixture("releases.json").as_array().unwrap() {
        let input = text(&row["input"]);
        let ours = AppRelease::parse(input.as_bytes(), false);
        match row.get("release") {
            None => assert!(ours.is_err(), "{input} should be a bad response, read {ours:?}"),
            Some(r) => {
                let ours = ours.unwrap_or_else(|e| panic!("{input}: {e:?}"));
                assert_eq!(ours.version.to_string(), text(&r["version"]), "{input}");
                assert_eq!(ours.notes, text(&r["notes"]), "{input}");
                assert_eq!(ours.page_url, text(&r["page"]), "{input}");
                assert_eq!(ours.dmg_url.as_deref(), r["dmg"].as_str(), "{input}");
            }
        }
    }
}

#[test]
fn release_notes_read_as_in_swift() {
    for row in fixture("notes.json").as_array().unwrap() {
        let markdown = text(&row["markdown"]);
        assert_eq!(sections(&ReleaseNotes::parse(markdown)), swift_sections(&row["sections"]), "{markdown:?}");
    }
}

#[test]
fn the_release_history_and_what_s_new_read_as_in_swift() {
    for row in fixture("history.json").as_array().unwrap() {
        let input = text(&row["input"]);
        let ours = ReleaseEntry::parse_list(input.as_bytes());
        let Some(entries) = row.get("entries") else {
            assert!(ours.is_err(), "{input} should be a bad response");
            continue;
        };
        let ours = ours.unwrap_or_else(|e| panic!("{input}: {e:?}"));
        let swift = entries.as_array().unwrap();
        assert_eq!(ours.len(), swift.len(), "{input}");
        for (o, s) in ours.iter().zip(swift) {
            assert_eq!(o.version.to_string(), text(&s["version"]));
            assert_eq!(o.published_at, s["publishedAt"].as_f64(), "{} published", o.version);
            assert_eq!(sections(&o.notes), swift_sections(&s["sections"]));
        }
        for shown in row["whatsNew"].as_array().unwrap() {
            let running = shown["running"].as_str().map(|v| AppVersion::parse(v).unwrap());
            let content = WhatsNewContent::new(ours.clone(), running);
            match (&content, text(&shown["content"])) {
                (WhatsNewContent::Loaded(e), "loaded") => {
                    let versions: Vec<String> = e.iter().map(|e| e.version.to_string()).collect();
                    let want: Vec<String> = shown["versions"].as_array().unwrap().iter().map(|v| text(v).to_owned()).collect();
                    assert_eq!(versions, want, "running {running:?}");
                }
                (WhatsNewContent::Failed, "failed") => {}
                _ => panic!("running {running:?}: {content:?} vs {shown}"),
            }
        }
    }
}

#[test]
fn the_recorded_github_answers_are_the_inputs_the_golden_rows_start_from() {
    let latest = std::fs::read_to_string(format!("{ROOT}/github/releases-latest.json")).unwrap();
    let release = AppRelease::parse(latest.as_bytes(), false).unwrap();
    assert_eq!(release.version, AppVersion::new(0, 6, 0));
    assert_eq!(release.dmg_url.as_deref(), Some("https://github.com/emretfn/cornermark/releases/download/v0.6.0/Cornermark.dmg"));
    let history = std::fs::read_to_string(format!("{ROOT}/github/releases.json")).unwrap();
    let versions: Vec<String> = ReleaseEntry::parse_list(history.as_bytes()).unwrap().iter().map(|e| e.version.to_string()).collect();
    assert_eq!(versions, ["0.6.0", "0.5.0", "0.4.0", "0.3.0", "0.2.1", "0.2.0"]);
}

#[test]
fn a_local_server_is_trusted_only_when_asked_for() {
    assert!(AppRelease::is_trusted("https://github.com/x", false));
    assert!(!AppRelease::is_trusted("http://127.0.0.1:8080/feed", false));
    assert!(AppRelease::is_trusted("http://127.0.0.1:8080/feed", true));
    assert!(!AppRelease::is_trusted("http://localhost:8080/feed", true));
    assert!(!AppRelease::is_trusted("http://example.com/feed", true));
}
