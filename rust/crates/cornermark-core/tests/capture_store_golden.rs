//! Capture history against the Swift golden fixtures (`fixtures/golden/history`, `swift run GoldenFixtures history`):
//! the index Swift's `CaptureStore` writes, what each record says about itself, pruning, folder names and which index
//! files Swift reads.

use std::path::{Path, PathBuf};

use cornermark_core::capture_store::{
    CaptureFilter, CaptureStore, Moment, RecordedVideo, VideoFormat, directory_name, file_url, index_json, parse_index,
};
use cornermark_core::document::{CaptureKind, Uuid};
use serde_json::Value;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/history");
/// "Now" in every fixture: 2026-12-12 14:30:15 UTC, in seconds since 2001.
const NOW: f64 = 818_778_615.0;

fn read(name: &str) -> String {
    std::fs::read_to_string(Path::new(DIR).join(name)).unwrap().replace("\r\n", "\n")
}

fn json(name: &str) -> Value {
    serde_json::from_str(&read(name)).unwrap()
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect()
}

/// A fresh history folder holding Swift's index.
fn swift_store(name: &str) -> (CaptureStore, PathBuf) {
    let root = std::env::temp_dir().join(format!("cornermark-history-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("index.json"), read("index.json")).unwrap();
    (CaptureStore::open(&root).unwrap(), root)
}

#[test]
fn the_index_reads_and_writes_byte_for_byte_as_swift() {
    let swift = read("index.json");
    let records = parse_index(swift.as_bytes()).unwrap();
    assert_eq!(records.len(), 13);
    assert_eq!(index_json(&records), swift);
}

#[test]
fn a_store_rewrites_swift_s_index_unchanged() {
    let (store, root) = swift_store("rewrite");
    // Deleting an unknown id changes nothing; deleting a known one rewrites the index without it.
    let first = store.list(&CaptureFilter::default())[0].clone();
    store.delete(first.id).unwrap();
    let mut records = parse_index(read("index.json").as_bytes()).unwrap();
    records.retain(|r| r.id != first.id);
    assert_eq!(std::fs::read_to_string(root.join("index.json")).unwrap(), index_json(&records));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn records_answer_as_swift_s_do() {
    let (store, root) = swift_store("records");
    let expected = json("records.json");
    let listed = store.list(&CaptureFilter::default());
    let expected = expected.as_array().unwrap();
    assert_eq!(listed.len(), expected.len());
    for (r, e) in listed.iter().zip(expected) {
        assert_eq!(r.id.to_string(), e["id"].as_str().unwrap());
        assert_eq!(r.created_at, e["createdAt"].as_f64().unwrap());
        assert_eq!(r.kind.raw(), e["kind"].as_str().unwrap());
        assert_eq!([r.pixel_size.width, r.pixel_size.height], [e["pixelSize"][0].as_f64().unwrap(), e["pixelSize"][1].as_f64().unwrap()]);
        assert_eq!(r.directory_name, e["directoryName"].as_str().unwrap());
        assert_eq!(r.point_scale, e["pointScale"].as_f64().unwrap());
        assert_eq!(r.is_recording(), e["isRecording"].as_bool().unwrap(), "{}", r.id);
        assert_eq!(r.owns_video(), e["ownsVideo"].as_bool().unwrap(), "{}", r.id);
        assert_eq!(r.opens_video_editor(), e["opensVideoEditor"].as_bool().unwrap(), "{}", r.id);
        assert_eq!(r.makes_gif(), e["makesGif"].as_bool().unwrap(), "{}", r.id);
        let p = store.paths(r);
        let rel = |path: &Path| path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        assert_eq!(rel(&p.directory), e["paths"]["directory"].as_str().unwrap());
        assert_eq!(rel(&p.image), e["paths"]["image"].as_str().unwrap());
        assert_eq!(rel(&p.project), e["paths"]["project"].as_str().unwrap());
        assert_eq!(rel(&p.assets), e["paths"]["assets"].as_str().unwrap());
        match (&r.video, e.get("video")) {
            (None, None) => {}
            (Some(v), Some(e)) => {
                assert_eq!(v.location, e["location"].as_str().unwrap());
                assert_eq!(v.format.raw(), e["format"].as_str().unwrap());
                assert_eq!(v.duration, e["duration"].as_f64().unwrap());
                for (got, key) in [(v.path(), "path"), (v.file(), "file"), (v.film(), "film")] {
                    assert_eq!(got.to_string_lossy().replace('\\', "/"), e[key].as_str().unwrap(), "{key}");
                }
                // A Rust-made location for the same path is the one Swift wrote.
                if cfg!(unix) {
                    let made = RecordedVideo::at(&v.path(), v.format, v.duration);
                    assert_eq!(made.location, v.location);
                }
            }
            other => panic!("video mismatch for {}: {other:?}", r.id),
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn pruning_removes_only_what_retention_expired() {
    for case in json("prune.json").as_array().unwrap() {
        let days = case["days"].as_f64().unwrap();
        let (store, root) = swift_store(&format!("prune-{days}"));
        // Every record gets a folder, so pruning can be seen to remove exactly the expired ones.
        for r in store.list(&CaptureFilter::default()) {
            std::fs::create_dir_all(store.paths(&r).directory).unwrap();
        }
        let removed = store.prune(days * 86_400.0, NOW).unwrap();
        assert_eq!(removed.iter().map(|r| r.id.to_string()).collect::<Vec<_>>(), ids(&case["removed"]), "{days} days");
        let kept = store.list(&CaptureFilter::default());
        assert_eq!(kept.iter().map(|r| r.id.to_string()).collect::<Vec<_>>(), ids(&case["kept"]), "{days} days");
        for r in &removed {
            assert!(!store.paths(r).directory.exists(), "{} kept its folder", r.id);
        }
        for r in &kept {
            assert!(store.paths(r).directory.exists(), "{} lost its folder", r.id);
        }
        // The index on disk says the same.
        let reopened = CaptureStore::open(&root).unwrap();
        assert_eq!(reopened.list(&CaptureFilter::default()), kept);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// `[year, month, day, hour, minute, second]` in UTC of `seconds` since 2001.
fn utc_fields(seconds: f64) -> [i32; 6] {
    let secs = (seconds + 978_307_200.0).floor() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    [year as i32, month as i32, day as i32, (rem / 3600) as i32, (rem % 3600 / 60) as i32, (rem % 60) as i32]
}

#[test]
fn folder_names_are_swift_s() {
    for case in json("directory-names.json").as_array().unwrap() {
        let id = Uuid::parse(case["id"].as_str().unwrap()).unwrap();
        assert_eq!(directory_name(utc_fields(case["createdAt"].as_f64().unwrap()), id), case["name"].as_str().unwrap());
    }
}

#[test]
fn the_index_files_swift_reads_are_the_ones_rust_reads() {
    for case in json("reads.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let parsed = parse_index(case["input"].as_str().unwrap().as_bytes());
        if case.get("refused").is_some() {
            assert!(parsed.is_err(), "{name}: Swift refuses it, Rust read {parsed:?}");
            continue;
        }
        let records = parsed.unwrap_or_else(|e| panic!("{name}: Swift reads it, Rust refused: {e}"));
        assert_eq!(records.iter().map(|r| r.id.to_string()).collect::<Vec<_>>(), ids(&case["ids"]), "{name}");
        let paths: Vec<String> =
            records.iter().map(|r| r.video.as_ref().map(|v| v.path().to_string_lossy().into_owned()).unwrap_or_default()).collect();
        assert_eq!(paths, ids(&case["paths"]), "{name}");
    }
}

#[test]
fn added_captures_land_in_their_folders_and_the_index() {
    let root = std::env::temp_dir().join(format!("cornermark-history-add-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = CaptureStore::open(&root).unwrap();
    let at = Moment { since_reference: NOW, local: [2026, 12, 12, 14, 30, 15] };
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03";
    let picture = store.add(png, (2, 3), CaptureKind::Window, 2.0, at).unwrap();
    assert!(picture.directory_name.starts_with("2026-12-12_143015_"));
    assert_eq!(std::fs::read(store.paths(&picture).image).unwrap(), png);
    let video = RecordedVideo::at(Path::new("/tmp/Rec ording.mp4"), VideoFormat::Video, 3.5);
    let later = Moment { since_reference: NOW + 1.0, ..at };
    let recording = store.add_recording(video.clone(), png, CaptureKind::Area, (2, 3), later).unwrap();
    assert_eq!(recording.video, Some(video));
    let reopened = CaptureStore::open(&root).unwrap();
    assert_eq!(reopened.list(&CaptureFilter::default()), vec![recording.clone(), picture.clone()]);
    assert_eq!(reopened.list(&CaptureFilter { recordings: Some(false), ..CaptureFilter::default() }), vec![picture.clone()]);
    assert_eq!(reopened.list(&CaptureFilter { limit: Some(1), ..CaptureFilter::default() }), vec![recording.clone()]);
    assert!(matches!(reopened.delete(Uuid(7)), Err(cornermark_core::capture_store::StoreError::UnknownRecord(_))));
    reopened.delete(picture.id).unwrap();
    assert!(!store.paths(&picture).directory.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_unreadable_index_is_kept_aside_and_history_rebuilt_from_the_folders() {
    let root = std::env::temp_dir().join(format!("cornermark-history-rebuild-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("2026-12-12_143015_ABCDEF01")).unwrap();
    std::fs::create_dir_all(root.join("not-a-capture")).unwrap();
    std::fs::write(root.join("2026-12-12_143015_ABCDEF01/image.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x40\0\0\0\xF0").unwrap();
    std::fs::write(root.join("index.json"), "{ not json").unwrap();
    let store = CaptureStore::open(&root).unwrap();
    let records = store.list(&CaptureFilter::default());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, CaptureKind::Imported);
    assert_eq!((records[0].pixel_size.width, records[0].pixel_size.height), (320.0, 240.0));
    assert_eq!(records[0].directory_name, "2026-12-12_143015_ABCDEF01");
    let aside: Vec<_> =
        std::fs::read_dir(&root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("index.corrupt-")).collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(parse_index(&std::fs::read(root.join("index.json")).unwrap()).unwrap(), records);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn locations_with_spaces_and_accents_are_foundation_s() {
    assert_eq!(file_url(Path::new("/Users/me/Movies/Loop ü.gif"), false), "file:///Users/me/Movies/Loop%20%C3%BC.gif");
}

/// Swift `addOwnedVideo(moving:)`: an exported video moves into its entry's folder, so deleting
/// the entry deletes the video too.
#[test]
fn an_owned_video_moves_into_its_entry_and_leaves_with_it() {
    let root = std::env::temp_dir().join(format!("cornermark-history-owned-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = CaptureStore::open(&root).unwrap();
    std::fs::create_dir_all(store.incoming_directory()).unwrap();
    let exported = store.incoming_directory().join("My Project.mp4");
    std::fs::write(&exported, b"movie").unwrap();
    let at = Moment { since_reference: NOW, local: [2026, 12, 12, 14, 30, 15] };
    let png = b"\x89PNG\r\n\x1a\n";
    let record = store.add_owned_video(&exported, 2.5, png, CaptureKind::Area, (640, 360), at).unwrap();
    let video = record.video.clone().unwrap();
    assert_eq!(video.format, VideoFormat::Video);
    assert_eq!(video.duration, 2.5);
    assert_eq!(video.path(), store.paths(&record).directory.join("My Project.mp4"));
    assert!(!exported.exists(), "moved, not copied");
    assert_eq!(std::fs::read(video.path()).unwrap(), b"movie");
    store.delete(record.id).unwrap();
    assert!(!video.path().exists());
    // A file that cannot move leaves no entry behind.
    let missing = store.incoming_directory().join("gone.mp4");
    assert!(store.add_owned_video(&missing, 1.0, png, CaptureKind::Area, (2, 2), at).is_err());
    assert!(store.list(&CaptureFilter::default()).is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
