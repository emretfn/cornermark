//! `Tests/CornermarkCoreTests/DocumentTests.swift`, ported, and the golden seam for the document format: every
//! `fixtures/golden/render/*.document.json` the Swift app encoded decodes, and encodes back to the same bytes.

use std::path::Path;

use cornermark_core::document::*;
use cornermark_core::document_json::{document_from_json, document_to_json, to_swift_json};
use cornermark_core::geometry::{Point, Size};
use serde_json::json;

#[test]
fn document_round_trips_through_json() {
    let mut doc = Document::new("base", Size::new(10.0, 10.0), 2.0);
    doc.annotations = vec![Annotation {
        id: Uuid(0x1234),
        kind: AnnotationKind::Counter { center: Point::ZERO, number: 1, radius: 8.0 },
        stroke: Stroke { color: Rgba::opaque(1.0, 0.0, 0.0), width: 2.0 },
    }];
    let text = to_swift_json(&document_to_json(&doc), true);
    let copy = document_from_json(&serde_json::from_str(&text).unwrap()).unwrap();
    assert_eq!(copy, doc);
}

#[test]
fn every_swift_document_fixture_decodes_and_encodes_to_the_same_bytes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/render");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().ends_with(".document.json") {
            continue;
        }
        let swift = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let doc = document_from_json(&serde_json::from_str(&swift).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        // The fixtures are written with `.withoutEscapingSlashes` and a final newline.
        let rust = to_swift_json(&document_to_json(&doc), false) + "\n";
        assert_eq!(rust, swift, "{}", path.display());
        checked += 1;
    }
    assert_eq!(checked, 71, "the F1 render fixtures hold 71 documents");
}

#[test]
fn optionals_are_left_out_and_required_keys_are_required() {
    let doc = Document::new("b", Size::new(4.0, 3.0), 1.0);
    let v = document_to_json(&doc);
    assert!(v.get("crop").is_none() && v.get("background").is_none(), "nil optionals are not written");
    let mut missing = v.clone();
    missing.as_object_mut().unwrap().remove("outputScale");
    assert!(document_from_json(&missing).is_err(), "a property with a default is still required, as Swift's synthesized Codable has it");
}

#[test]
fn the_writer_matches_foundations_pretty_printing() {
    let v = json!({ "b": [], "a": {}, "s": "a/b \"q\"\n", "n": 2.5, "i": 3.0, "u": 18446744073709551615u64 });
    let want = "{\n  \"a\" : {\n\n  },\n  \"b\" : [\n\n  ],\n  \"i\" : 3,\n  \"n\" : 2.5,\n  \"s\" : \"a\\/b \\\"q\\\"\\n\",\n  \"u\" : 18446744073709551615\n}";
    assert_eq!(to_swift_json(&v, true), want);
    assert!(to_swift_json(&json!("a/b"), false) == "\"a/b\"");
}

#[test]
fn ids_are_uppercase_uuids_and_read_in_either_case() {
    let id = Uuid::parse("0000000a-00b0-0c00-d000-00000000000e").unwrap();
    assert_eq!(id.to_string(), "0000000A-00B0-0C00-D000-00000000000E");
    assert_eq!(Uuid::parse(&id.to_string()), Some(id));
    assert_eq!(Uuid::parse("not-a-uuid"), None);
    assert_eq!(Uuid::parse("0000000a-00b0-0c00-d000-00000000000"), None);
}
