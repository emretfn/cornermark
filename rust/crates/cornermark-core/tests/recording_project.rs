//! `project.json` read and written as the Swift app reads and writes it
//! (`fixtures/golden/recording-project/decoding.json`, `fixtures/golden/video/projects/*.project.json`),
//! the clip timeline, the pointer track, and the project folder's names.

use std::path::{Path, PathBuf};

use cornermark_core::clip_timeline::{Clip, ClipTimeline, Edge};
use cornermark_core::document_json::{swift_double, to_swift_json};
use cornermark_core::project::*;
use cornermark_core::project_json::{from_json_bytes, to_app_json, to_value};
use serde_json::Value;

fn golden(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden").join(path)
}

#[test]
fn every_project_text_reads_and_writes_back_as_the_swift_app_does() {
    let cases: Value = serde_json::from_slice(&std::fs::read(golden("recording-project/decoding.json")).unwrap()).unwrap();
    let cases = cases.as_array().unwrap();
    assert!(cases.len() > 40);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let input = c["input"].as_str().unwrap();
        let read = from_json_bytes(input.as_bytes());
        match c["output"].as_str() {
            None => assert!(read.is_err(), "{name}: Swift refuses it, Rust read {read:?}"),
            Some(expected) => {
                let project = read.unwrap_or_else(|e| panic!("{name}: Swift reads it, Rust refused: {e}"));
                assert_eq!(to_app_json(&project), expected, "{name}");
            }
        }
    }
}

#[test]
fn the_video_editor_fixture_projects_round_trip_byte_for_byte() {
    let mut seen = 0;
    for entry in std::fs::read_dir(golden("video/projects")).unwrap() {
        let path = entry.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        let project = from_json_bytes(&bytes).unwrap();
        // The F1 fixtures are written without escaped slashes and end with a newline.
        let text = to_swift_json(&to_value(&project), false) + "\n";
        assert_eq!(text, String::from_utf8(bytes).unwrap(), "{}", path.display());
        seen += 1;
    }
    assert!(seen >= 8);
}

#[test]
fn a_zoom_without_an_id_gets_a_fresh_one() {
    let p = from_json_bytes(br#"{"source":{"duration":5},"edits":{"zooms":[{"start":1,"end":2},{"start":3,"end":4}]}}"#).unwrap();
    assert_eq!(p.edits.zooms.len(), 2);
    assert_ne!(p.edits.zooms[0].id, p.edits.zooms[1].id);
    let again = from_json_bytes(to_app_json(&p).as_bytes()).unwrap();
    assert_eq!(again, p);
}

#[test]
fn doubles_print_as_swift_prints_them() {
    for (v, s) in [
        (0.00001, "1e-05"),
        (1e-7, "1e-07"),
        (0.0001, "0.0001"),
        (1e16, "1e+16"),
        (1e15, "1000000000000000"),
        (123456789012345680.0, "1.2345678901234568e+17"),
        (0.1 + 0.2, "0.30000000000000004"),
        (-0.0, "-0"),
        (5e-324, "5e-324"),
        (1e300, "1e+300"),
        (2.5, "2.5"),
        (64.0, "64"),
        (-50.0, "-50"),
    ] {
        assert_eq!(swift_double(v), s, "{v}");
    }
}

#[test]
fn a_new_recording_turns_voice_cleanup_on_only_with_a_microphone() {
    let source = ProjectSource { duration: 2.0, microphone: Some(ProjectFile::MICROPHONE.into()), ..ProjectSource::default() };
    let p = RecordingProject::new_recording(source.clone(), ProjectEvents::default());
    assert!(p.edits.audio.voice_cleanup.is_on);
    assert_eq!(p.edits.clips, vec![Clip::new(0.0, 2.0)]);
    let p = RecordingProject::new_recording(ProjectSource { microphone: None, ..source }, ProjectEvents::default());
    assert!(!p.edits.audio.voice_cleanup.is_on);
}

#[test]
fn clips_split_trim_delete_and_map_time_like_swift() {
    let t = ClipTimeline::new(&[Clip::new(1.0, 3.0), Clip::new(5.0, 6.0)], 10.0, 30);
    assert!((t.duration() - 3.0).abs() < 1e-12);
    assert_eq!(t.starts(), vec![0.0, 2.0]);
    assert_eq!(t.cuts(), vec![2.0]);
    assert_eq!(t.clip_index(2.0), 1);
    assert!((t.source_time(0.5) - 1.5).abs() < 1e-12);
    assert!((t.source_time(2.5) - 5.5).abs() < 1e-12);
    assert!((t.source_time(3.0) - (6.0 - 1.0 / 60.0)).abs() < 1e-12);
    assert_eq!(t.output_time(4.0), None);
    assert!((t.output_time(5.25).unwrap() - 2.25).abs() < 1e-12);
    let split = t.splitting(1.0).unwrap();
    assert_eq!(split.clips, vec![Clip::new(1.0, 2.0), Clip::new(2.0, 3.0), Clip::new(5.0, 6.0)]);
    assert!(t.splitting(0.01).is_none());
    assert_eq!(t.deleting(0).unwrap().clips, vec![Clip::new(5.0, 6.0)]);
    assert!(t.deleting(0).unwrap().deleting(0).is_none());
    let trimmed = t.trimming(1, Edge::Start, 2.0);
    assert_eq!(trimmed.clips[1].start, 3.0);
    let trimmed = t.trimming(0, Edge::End, 9.0);
    assert_eq!(trimmed.clips[0].end, 5.0);
    let trimmed = t.trimming(1, Edge::End, 20.0);
    assert_eq!(trimmed.clips[1].end, 10.0);
}

#[test]
fn pointer_position_lerps_between_samples() {
    let s = [
        PointerSample { t: 0.5, x: 10.0, y: 20.0 },
        PointerSample { t: 1.0, x: 30.0, y: 10.0 },
        PointerSample { t: 3.0, x: 0.0, y: 0.0 },
    ];
    assert_eq!(pointer_position(&s, 0.0), Some((10.0, 20.0)));
    assert_eq!(pointer_position(&s, 0.75), Some((20.0, 15.0)));
    assert_eq!(pointer_position(&s, 2.0), Some((15.0, 5.0)));
    assert_eq!(pointer_position(&s, 9.0), Some((0.0, 0.0)));
    assert_eq!(pointer_position(&[], 1.0), None);
}

#[test]
fn the_folder_names_match_swift() {
    assert_eq!(ProjectFile::display_name(Path::new("/a/Cornermark Recording.cornermarkvideo")), "Cornermark Recording");
    assert_eq!(ProjectFile::display_name(Path::new("/a/Old Folder")), "Old Folder");
    assert_eq!(ProjectFile::display_name(Path::new("/a/X.CornermarkVideo")), "X");
}

#[test]
fn a_project_writes_reads_and_copies_in_its_folder() {
    let root = std::env::temp_dir().join(format!("cornermark-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("A.cornermarkvideo");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(ProjectFile::VIDEO), b"video").unwrap();
    let project = RecordingProject::new_recording(ProjectSource { duration: 1.5, ..ProjectSource::default() }, ProjectEvents::default());
    ProjectFile::write(&project, &folder).unwrap();
    assert_eq!(ProjectFile::read(&folder).unwrap(), project);
    assert_eq!(ProjectFile::video_file(&folder), folder.join("screen.mp4"));
    let mut edited = project.clone();
    edited.edits.cursor.scale = 2.0;
    let copy = root.join("B.cornermarkvideo");
    ProjectFile::copy(&edited, &folder, &copy).unwrap();
    assert_eq!(ProjectFile::read(&copy).unwrap(), edited);
    assert_eq!(ProjectFile::read(&folder).unwrap(), project);
    assert_eq!(std::fs::read(copy.join(ProjectFile::VIDEO)).unwrap(), b"video");
    // No staging folder is left beside it.
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    std::fs::remove_dir_all(&root).unwrap();
}
