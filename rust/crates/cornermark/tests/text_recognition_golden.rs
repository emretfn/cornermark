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
/// the same order, the same payloads, boxes within a hundredth. Windows has its own test below.
#[test]
fn the_system_recognizer_finds_what_swift_found() {
    if !cfg!(target_os = "macos") {
        eprintln!("SKIPPED: Vision is macOS only");
        return;
    }
    // The fixtures come from macOS 26's Vision. An older one (CI's macOS 15) reads Turkish
    // without its own letters (ı ş ğ as i s g), so there the letters are compared folded, and
    // pads its boxes otherwise, so there each box's centre must lie in Swift's box (±0.01).
    let older = macos_major() < FIXTURE_MACOS;
    let text = |t: &str| if older { without_turkish_marks(t) } else { t.to_owned() };
    for name in PICTURES {
        let g = golden(&format!("{name}.json"));
        let picture = Bitmap::decode_png(&std::fs::read(path(&format!("{name}.png"))).unwrap()).unwrap();
        let got = SystemRecognizer.recognize(&picture).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want_lines = g["lines"].as_array().unwrap();
        assert_eq!(
            got.lines.iter().map(|l| text(&l.text)).collect::<Vec<_>>(),
            want_lines.iter().map(|l| text(l["text"].as_str().unwrap())).collect::<Vec<_>>(),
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
            let (cx, cy) = (b.origin.x + b.size.width / 2.0, b.origin.y + b.size.height / 2.0);
            let centred = (want.origin.x - 0.01..=want.origin.x + want.size.width + 0.01).contains(&cx)
                && (want.origin.y - 0.01..=want.origin.y + want.size.height + 0.01).contains(&cy);
            assert!(close || (older && centred), "{name}: {} box {b:?}, Swift {want:?}", line.text);
        }
        assert_eq!(got.qr_payloads, strings(&g["qrPayloads"]), "{name}");
        assert_eq!(text(&got.clipboard_text()), text(g["clipboardText"].as_str().unwrap()), "{name}");
    }
}

/// The macOS the fixtures were recognized on.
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

/// Windows' QR decoder (W5, pure Rust, so it runs on every OS) on the fixture pictures: the same
/// payloads Vision found, and the code's box where the picture draws its modules.
#[test]
fn the_windows_qr_decoder_finds_the_payloads_swift_found() {
    for name in PICTURES {
        let g = golden(&format!("{name}.json"));
        let picture = Bitmap::decode_png(&std::fs::read(path(&format!("{name}.png"))).unwrap()).unwrap();
        let codes = cornermark_platform::windows_text::qr_codes(picture.width(), picture.height(), picture.rgba());
        let got: Vec<&str> = codes.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(got, strings(&g["qrPayloads"]), "{name}");
    }
    // The QR fixture's dark modules span pixels 40…271 of 312 on both axes (29 modules of 8 px);
    // the decoder's corners may land a module (8 px, 0.026) off. The box only orders QR codes.
    let picture = Bitmap::decode_png(&std::fs::read(path("qr.png")).unwrap()).unwrap();
    let codes = cornermark_platform::windows_text::qr_codes(picture.width(), picture.height(), picture.rgba());
    let [x, y, w, h] = codes[0].bounding_box;
    for (got, want) in [(x, 40.0 / 312.0), (y, 40.0 / 312.0), (w, 232.0 / 312.0), (h, 232.0 / 312.0)] {
        assert!((got - want).abs() < 0.03, "{:?}", codes[0].bounding_box);
    }
}

/// Windows.Media.Ocr and the QR decoder through the platform crate (W5) on the pictures Swift
/// recognized: the same lines in the same order and the same payloads. Where they differ from
/// Vision on purpose (docs/windows-deviations.md, "Text recognition"):
/// - a box is where Windows found the words' ink, not Vision's padded line, so only its centre
///   must lie in Vision's box;
/// - text read from a QR code's modules (Vision's `HaRLT` in `text-and-qr`) is noise either
///   recognizer may read differently, so lines centred on a QR code are left out on both sides;
/// - without Windows' Turkish OCR language, Turkish letters may come back without their marks.
#[test]
fn windows_ocr_finds_what_swift_found() {
    if !cfg!(windows) {
        eprintln!("SKIPPED: Windows.Media.Ocr is Windows only");
        return;
    }
    let centre = |r: Rect| (r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height / 2.0);
    let inside = |(x, y): (f64, f64), r: Rect, pad: f64| {
        x >= r.origin.x - pad && x <= r.origin.x + r.size.width + pad && y >= r.origin.y - pad && y <= r.origin.y + r.size.height + pad
    };
    for name in PICTURES {
        let g = golden(&format!("{name}.json"));
        let picture = Bitmap::decode_png(&std::fs::read(path(&format!("{name}.png"))).unwrap()).unwrap();
        let got = SystemRecognizer.recognize(&picture).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got.qr_payloads, strings(&g["qrPayloads"]), "{name}");

        let codes: Vec<Rect> = cornermark_platform::windows_text::qr_codes(picture.width(), picture.height(), picture.rgba())
            .iter()
            .map(|c| Rect::new(c.bounding_box[0], c.bounding_box[1], c.bounding_box[2], c.bounding_box[3]))
            .collect();
        let off_codes = |b: Rect| !codes.iter().any(|&c| inside(centre(b), c, 0.0));
        let want: Vec<(String, Rect)> = g["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| (l["text"].as_str().unwrap().to_owned(), rect(&l["box"])))
            .filter(|(_, b)| off_codes(*b))
            .collect();
        let lines: Vec<&Line> = got.lines.iter().filter(|l| off_codes(l.bounding_box)).collect();
        let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
        let want_texts: Vec<String> = want.iter().map(|(t, _)| t.clone()).collect();
        if name == "turkish" && texts != want_texts {
            let plain = |v: &[String]| v.iter().map(|t| without_turkish_marks(t)).collect::<Vec<_>>();
            if plain(&texts) != plain(&want_texts) {
                // Only English OCR installed (CI's runner): Turkish words come back wrong, as the
                // deviation says. Windows still finds the text where Vision did.
                eprintln!("NOTE: {name}: Windows read {texts:?} (no Turkish OCR language), Swift {want_texts:?}");
                assert!(!lines.is_empty(), "{name}: Windows found the text");
                for line in &lines {
                    assert!(
                        want.iter().any(|(_, b)| inside(centre(line.bounding_box), *b, 0.01)),
                        "{name}: {} box {:?} lies in a line Swift found",
                        line.text,
                        line.bounding_box
                    );
                }
                continue;
            }
            eprintln!("NOTE: {name}: Windows read {texts:?} (no Turkish OCR language?), Swift {want_texts:?}");
        } else {
            assert_eq!(texts, want_texts, "{name}");
        }
        for (line, (_, want)) in lines.iter().zip(&want) {
            assert!(inside(centre(line.bounding_box), *want, 0.01), "{name}: {} box {:?}, Swift {want:?}", line.text, line.bounding_box);
        }
    }
}

fn without_turkish_marks(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'ç' => 'c',
            'Ç' => 'C',
            'ğ' => 'g',
            'Ğ' => 'G',
            'ı' => 'i',
            'İ' => 'I',
            'ö' => 'o',
            'Ö' => 'O',
            'ş' => 's',
            'Ş' => 'S',
            'ü' => 'u',
            'Ü' => 'U',
            c => c,
        })
        .collect()
}
