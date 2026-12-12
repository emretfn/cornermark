//! Text and QR recognition against the Swift app's (`fixtures/golden/ocr`, written by
//! `swift run GoldenFixtures ocr`): `readingOrder` on fixed boxes everywhere, and on macOS the
//! system recognizer (Vision) on the fixture pictures, which must find what Swift found.

use cornermark::text_recognition::{Line, Recognition, Recognizer, SystemRecognizer, reading_order};
use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;
use serde_json::Value;

fn path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/golden/ocr").join(name)
}

fn golden(name: &str) -> Value {
    let p = path(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn rect(v: &Value) -> Rect {
    Rect::new(v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap(), v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap())
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect()
}

#[test]
fn reading_order_matches_swift() {
    let cases = golden("reading-order.json");
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let lines: Vec<Line> = case["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Line { text: l["text"].as_str().unwrap().to_owned(), bounding_box: rect(&l["box"]) })
            .collect();
        let got: Vec<String> = reading_order(lines).into_iter().map(|l| l.text).collect();
        assert_eq!(got, strings(&case["output"]), "{}", case["name"]);
    }
}

const PICTURES: [&str; 6] = ["text-lines", "qr", "text-and-qr", "blank", "turkish", "two-columns"];

/// The derived fields of each fixture follow from its lines and payloads as Swift's `OCRResult` says.
#[test]
fn clipboard_text_and_emptiness_match_swift() {
    for name in PICTURES {
        let g = golden(&format!("{name}.json"));
        let result = Recognition {
            lines: g["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| Line { text: l["text"].as_str().unwrap().to_owned(), bounding_box: rect(&l["box"]) })
                .collect(),
            qr_payloads: strings(&g["qrPayloads"]),
        };
        assert_eq!(result.text(), g["text"].as_str().unwrap(), "{name}");
        assert_eq!(result.clipboard_text(), g["clipboardText"].as_str().unwrap(), "{name}");
        assert_eq!(result.is_empty(), g["isEmpty"].as_bool().unwrap(), "{name}");
    }
}

/// Vision, through the platform crate, on the same pictures Swift recognized: the same lines in
/// the same order, the same payloads, boxes within a hundredth. Windows' recognizer is W5.
#[test]
fn the_system_recognizer_finds_what_swift_found() {
    if !cfg!(target_os = "macos") {
        eprintln!("SKIPPED: no system text recognizer on this OS yet (W5)");
        return;
    }
    for name in PICTURES {
        let g = golden(&format!("{name}.json"));
        let picture = Bitmap::decode_png(&std::fs::read(path(&format!("{name}.png"))).unwrap()).unwrap();
        let got = SystemRecognizer.recognize(&picture).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want_lines = g["lines"].as_array().unwrap();
        assert_eq!(
            got.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            want_lines.iter().map(|l| l["text"].as_str().unwrap()).collect::<Vec<_>>(),
            "{name}"
        );
        for (line, want) in got.lines.iter().zip(want_lines) {
            let want = rect(&want["box"]);
            let b = line.bounding_box;
            let close = [
                (b.origin.x, want.origin.x),
                (b.origin.y, want.origin.y),
                (b.size.width, want.size.width),
                (b.size.height, want.size.height),
            ]
            .iter()
            .all(|(a, w)| (a - w).abs() < 0.01);
            assert!(close, "{name}: {} box {b:?}, Swift {want:?}", line.text);
        }
        assert_eq!(got.qr_payloads, strings(&g["qrPayloads"]), "{name}");
        assert_eq!(got.clipboard_text(), g["clipboardText"].as_str().unwrap(), "{name}");
    }
}
