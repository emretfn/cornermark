//! The History window's logic against the Swift golden fixtures (`fixtures/golden/history`): the
//! filters, the day groups, the texts in six languages, and the dates under tiles and in the menu
//! panel. One test, because it switches the interface language.

use std::path::Path;

use cornermark::history::model::{self, HistoryFilter, Utc};
use cornermark_core::capture_store::{CaptureFilter, CaptureRecord, CaptureStore, REFERENCE_DATE, VideoFormat};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Size;
use cornermark_l10n::{Language, tr, tr_args};
use serde_json::Value;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/history");

fn json(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(Path::new(DIR).join(name)).unwrap()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| s(x).to_owned()).collect()
}

fn record_ids(records: &[CaptureRecord]) -> Vec<String> {
    records.iter().map(|r| r.id.to_string()).collect()
}

fn english() {
    cornermark_l10n::set_language_in(Language::En, "en_US");
}

fn check_filters(store: &CaptureStore) {
    for case in json("filters.json").as_array().unwrap() {
        let filter = HistoryFilter::from_index(case["filter"].as_u64().unwrap() as usize);
        let listed = store.list(&filter.capture_filter());
        assert_eq!(record_ids(&listed), ids(&case["ids"]), "{filter:?}");
        assert_eq!(filter.title(), s(&case["title"]));
        assert_eq!(filter.count_text(listed.len()), s(&case["count"]));
    }
}

fn check_sections(store: &CaptureStore) {
    let records = store.list(&CaptureFilter::default());
    for case in json("sections.json").as_array().unwrap() {
        let now = case["now"].as_f64().unwrap() + REFERENCE_DATE;
        let got = model::sections(&records, now, &Utc);
        let expected = case["sections"].as_array().unwrap();
        assert_eq!(got.len(), expected.len(), "at {now}");
        for (g, e) in got.iter().zip(expected) {
            assert_eq!(g.title, s(&e["title"]));
            assert_eq!(record_ids(&g.records), ids(&e["ids"]), "{} at {now}", g.title);
        }
    }
}

fn picture(w: f64, h: f64) -> CaptureRecord {
    CaptureRecord {
        id: cornermark_core::document::Uuid(1),
        created_at: 0.0,
        kind: CaptureKind::Area,
        pixel_size: Size::new(w, h),
        directory_name: "d".into(),
        point_scale: 1.0,
        video: None,
    }
}

fn check_texts() {
    for row in json("texts.json").as_array().unwrap() {
        let language = Language::from_code(s(&row["language"])).unwrap();
        cornermark_l10n::set_language_in(language, "en_US");
        let code = s(&row["language"]);
        let filters: Vec<String> = HistoryFilter::ALL.iter().map(|f| f.title()).collect();
        assert_eq!(filters, ids(&row["filters"]), "{code}");
        for kind in CaptureKind::ALL {
            assert_eq!(model::kind_title(*kind), s(&row["kinds"][kind.raw()]), "{code} {kind:?}");
        }
        for format in [VideoFormat::Video, VideoFormat::Project, VideoFormat::Gif] {
            assert_eq!(model::video_noun(format), s(&row["nouns"][format.raw()]), "{code}");
        }
        let dims: Vec<String> = [picture(2880.0, 1800.0), picture(1.0, 12345.0)].iter().map(model::dimension_text).collect();
        assert_eq!(dims, ids(&row["dimensions"]), "{code}");
        for d in row["durations"].as_array().unwrap() {
            let seconds = match &d["seconds"] {
                Value::String(t) if t == "nan" => f64::NAN,
                Value::String(t) if t == "inf" => f64::INFINITY,
                v => v.as_f64().unwrap(),
            };
            assert_eq!(model::duration_text(seconds), s(&d["text"]), "{code} {seconds}");
        }
        for c in row["counts"].as_array().unwrap() {
            let n = c["count"].as_u64().unwrap() as usize;
            assert_eq!(HistoryFilter::All.count_text(n), s(&c["captures"]), "{code} {n}");
            assert_eq!(HistoryFilter::Recordings.count_text(n), s(&c["recordings"]), "{code} {n}");
        }
        let strings = &row["strings"];
        for (key, english) in [
            ("title", "Capture History"),
            ("empty", "No captures yet"),
            ("filter", "Filter"),
            ("copy", "Copy"),
            ("edit", "Edit"),
            ("restore", "Show Overlay"),
            ("reveal", "Reveal in Finder"),
            ("gif", "Convert to GIF"),
            ("delete", "Delete"),
            ("today", "Today"),
            ("yesterday", "Yesterday"),
            ("week", "Previous 7 Days"),
            ("earlier", "Earlier"),
        ] {
            assert_eq!(tr(english), s(&strings[key]), "{code} {key}");
        }
        assert_eq!(cornermark::history::window::title(), s(&strings["title"]));
        let mut window = picture(1.0, 1.0);
        window.kind = CaptureKind::Window;
        assert_eq!(model::tile_label(&window, "12:00"), s(&row["spoken"]["capture"]), "{code}");
        let mut gif = picture(1.0, 1.0);
        gif.video = Some(cornermark_core::capture_store::RecordedVideo::at(Path::new("/a.gif"), VideoFormat::Gif, 4.0));
        assert_eq!(model::tile_label(&gif, "12:00"), s(&row["spoken"]["recording"]).replace("0:04", &model::duration_text(4.0)), "{code}");
        let recent =
            tr_args("{kind} recording, {date}", &[("kind", model::kind_title(CaptureKind::Area).into()), ("date", "12:00".into())]);
        assert_eq!(recent, s(&row["spoken"]["recent"]), "{code}");
    }
    english();
}

fn check_dates() {
    let now = 818_778_615.0 + REFERENCE_DATE;
    for row in json("dates.json").as_array().unwrap() {
        let language = Language::from_code(s(&row["language"])).unwrap();
        cornermark_l10n::set_language_in(language, "en_US");
        for d in row["dates"].as_array().unwrap() {
            let at = d["at"].as_f64().unwrap() + REFERENCE_DATE;
            let tile = model::time_text(at, now, &Utc, true);
            let menu = model::menu_date_text_in(at, true);
            if cfg!(target_os = "macos") {
                assert_eq!(tile, s(&d["tile"]), "{} tile", s(&row["language"]));
                assert_eq!(menu, s(&d["menu"]), "{} menu", s(&row["language"]));
            } else {
                // Windows writes the same parts in its own pictures (docs/windows-deviations.md).
                assert!(!tile.is_empty() && !menu.is_empty());
            }
        }
    }
    english();
}

#[test]
fn history_answers_as_the_swift_app_does() {
    english();
    let root = std::env::temp_dir().join(format!("cornermark-history-model-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::copy(Path::new(DIR).join("index.json"), root.join("index.json")).unwrap();
    let store = CaptureStore::open(&root).unwrap();
    check_filters(&store);
    check_sections(&store);
    check_texts();
    check_dates();
    std::fs::remove_dir_all(root).unwrap();
}
