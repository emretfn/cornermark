//! What the updater and What's New say, against the Swift app's words (fixtures/golden/updates):
//! menu titles and the menu bar label per state in five languages, the release-notes text of the
//! install question, and the date under each version in all 40 languages (macOS: the same system
//! formatter Swift uses), and what the install alert says for each failure. One test: it switches the process-wide language.

use cornermark::menu::model::UpdateState;
use cornermark::tray;
use cornermark::updates::{UpdateError, display_title, notes_summary, plain_text};
use cornermark_core::update::{AppRelease, ReleaseNotes};
use cornermark_l10n::Language;
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/updates");

fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/{name}")).expect("fixture")).expect("json")
}

/// The macOS the fixtures were written on: the system formatter's words match from it on.
const FIXTURE_MACOS: u32 = 26;

/// The running macOS's major version, 0 where it cannot be read.
fn macos_major() -> u32 {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|v| v.trim().split('.').next()?.parse().ok())
        .unwrap_or(0)
}

/// The digits of `text` in order, whatever script writes them.
fn digits(text: &str) -> Vec<char> {
    text.chars().filter(|c| c.is_numeric()).collect()
}

fn s(v: &Value) -> &str {
    v.as_str().expect("a string")
}

fn state(name: &str) -> UpdateState {
    match name {
        "idle" => UpdateState::Idle,
        "checkingManual" => UpdateState::Checking { manual: true },
        "checkingAutomatic" => UpdateState::Checking { manual: false },
        "available" => UpdateState::Available { version: "0.3.0".into() },
        "installing" => UpdateState::Installing { version: "0.3.0".into() },
        other => panic!("unknown state {other}"),
    }
}

#[test]
fn the_updater_s_words_match_swift() {
    // States, in five languages.
    for row in fixture("states.json").as_array().unwrap() {
        let language = Language::from_code(s(&row["language"])).unwrap();
        cornermark_l10n::set_language_in(language, "en_US");
        let st = state(s(&row["state"]));
        let at = format!("{} {}", s(&row["language"]), s(&row["state"]));
        assert_eq!(st.menu_title(), s(&row["menuTitle"]), "{at}");
        assert_eq!(st.menu_enabled(), row["menuEnabled"].as_bool().unwrap(), "{at}");
        assert_eq!(st.status_label().as_deref(), row["statusLabel"].as_str(), "{at}");
        assert_eq!(tray::status_title(cornermark::identity::RELEASE, &st, None), row["statusLabel"].as_str().unwrap_or(""), "{at}");
        if st.status_label().is_some() {
            assert_eq!(tray::accessibility_label(cornermark::identity::RELEASE, &st, None), s(&row["updateAvailable"]), "{at}");
        }
    }
    cornermark_l10n::set_language_in(Language::En, "en_US");

    // What the install alert says, its title and the download notice (M3).
    for row in fixture("errors.json").as_array().unwrap() {
        let language = Language::from_code(s(&row["language"])).unwrap();
        cornermark_l10n::set_language_in(language, "en_US");
        let lang = s(&row["language"]);
        assert_eq!(cornermark_l10n::tr("Cornermark could not install the update"), s(&row["installTitle"]), "{lang}");
        assert_eq!(
            cornermark_l10n::tr_args("Downloading Cornermark {version}", &[("version", "0.7.0".into())]),
            s(&row["downloading"]),
            "{lang}"
        );
        let messages = row["messages"].as_object().unwrap();
        assert_eq!(messages.len(), 10);
        for (name, swift) in messages {
            let error = match name.as_str() {
                "selfNotReleaseSigned" => UpdateError::SelfNotReleaseSigned,
                "signatureMismatch" => UpdateError::SignatureMismatch,
                "versionMismatch" => UpdateError::VersionMismatch,
                "bundleMissing" => UpdateError::BundleMissing,
                "noDownload" => UpdateError::NoDownload,
                "cannotReplace" => UpdateError::CannotReplace("/Applications/Cornermark.app".into()),
                "relaunchFailed" => UpdateError::RelaunchFailed,
                "badResponse" => UpdateError::BadResponse,
                "network" => UpdateError::Network("offline".into()),
                "process" => UpdateError::Process("hdiutil failed.".into()),
                other => panic!("unknown error {other}"),
            };
            assert_eq!(error.message(), s(swift), "{lang} {name}");
        }
    }
    cornermark_l10n::set_language_in(Language::En, "en_US");

    // Section titles and the notes as plain text.
    for row in fixture("notes.json").as_array().unwrap() {
        let notes = ReleaseNotes::parse(s(&row["markdown"]));
        assert_eq!(plain_text(&notes), s(&row["plainText"]), "{}", s(&row["markdown"]));
        for (section, swift) in notes.sections.iter().zip(row["sections"].as_array().unwrap()) {
            assert_eq!(display_title(&section.title), s(&swift["displayTitle"]));
        }
    }

    // The notes in the install question, cut to fit.
    for row in fixture("releases.json").as_array().unwrap() {
        let Some(r) = row.get("release") else { continue };
        let release = AppRelease::parse(s(&row["input"]).as_bytes(), false).unwrap();
        assert_eq!(notes_summary(&release, 600), s(&r["summary"]), "{}", s(&row["input"]));
        assert_eq!(notes_summary(&release, 100), s(&r["summary100"]), "{}", s(&row["input"]));
    }

    // The date under each version heading.
    for row in fixture("dates.json").as_array().unwrap() {
        let language = Language::from_code(s(&row["language"])).unwrap();
        cornermark_l10n::set_language_in(language, "en_US");
        let locale = cornermark_l10n::current().locale_tag().to_owned();
        for d in row["dates"].as_array().unwrap() {
            let ours = cornermark_platform::long_date(d["at"].as_f64().unwrap(), &locale, true);
            if cfg!(target_os = "macos") && macos_major() >= FIXTURE_MACOS {
                assert_eq!(ours, s(&d["text"]), "{} ({locale}, Swift {})", s(&row["language"]), s(&row["locale"]));
            } else if cfg!(target_os = "macos") {
                // An older macOS (CI's macOS 15) has older locale data: a month may be spelled
                // otherwise, but the day and year are the same numbers in the same digits.
                assert_eq!(digits(&ours), digits(s(&d["text"])), "{} ({locale}): {ours} vs Swift {}", s(&row["language"]), s(&d["text"]));
            } else {
                // Windows writes its own long date (docs/windows-deviations.md); it must say something.
                assert!(!ours.is_empty());
            }
        }
    }
    cornermark_l10n::set_language_in(Language::En, "en_US");
}
