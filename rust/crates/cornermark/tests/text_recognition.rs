//! What a recognition comes to (Swift `finishOCR`, `recognizeSync` after Vision): the text that is
//! copied and the HUD that says so. Expected values are Swift's (`HarnessShell/ChecksFlow.swift`,
//! `ChecksOCR.swift`) and the English catalog's.

use cornermark::text_recognition::{Line, Recognition, finish, from_system};
use cornermark_core::geometry::Rect;
use cornermark_platform::text::{Found, Recognized};

fn line(text: &str, y: f64) -> Line {
    Line { text: text.into(), bounding_box: Rect::new(0.1, y, 0.5, 0.1) }
}

#[test]
fn text_is_copied_with_a_character_count() {
    let result = Recognition {
        lines: vec![line("Hello Cornermark OCR", 0.8), line("Second line 12345", 0.5), line("Third line done", 0.2)],
        qr_payloads: vec![],
    };
    let done = finish(&result);
    assert_eq!(done.copy.as_deref(), Some("Hello Cornermark OCR\nSecond line 12345\nThird line done"));
    assert_eq!(done.hud.message, "Copied 54 characters");
    assert_eq!(done.hud.symbol, "text.viewfinder");
}

#[test]
fn one_character_is_singular_and_characters_are_what_a_reader_sees() {
    let one = finish(&Recognition { lines: vec![line("é", 0.5)], qr_payloads: vec![] });
    assert_eq!(one.hud.message, "Copied 1 character");
    // A family emoji and a decomposed e + accent are one character each to Swift.
    let joined = finish(&Recognition { lines: vec![line("👨‍👩‍👧e\u{301}", 0.5)], qr_payloads: vec![] });
    assert_eq!(joined.hud.message, "Copied 2 characters");
}

#[test]
fn a_qr_code_alone_names_its_payload() {
    let done = finish(&Recognition { lines: vec![], qr_payloads: vec!["https://example.com/cornermark?ref=qr-42".into()] });
    assert_eq!(done.copy.as_deref(), Some("https://example.com/cornermark?ref=qr-42"));
    assert_eq!(done.hud.message, "Copied QR code: https://example.com/cornermark?ref=qr-42");
    assert_eq!(done.hud.symbol, "qrcode");
}

#[test]
fn a_long_payload_is_cut_to_forty_characters_in_the_hud_only() {
    let payload = "x".repeat(39) + "ééé";
    let done = finish(&Recognition { lines: vec![], qr_payloads: vec![payload.clone()] });
    assert_eq!(done.copy, Some(payload));
    assert_eq!(done.hud.message, format!("Copied QR code: {}é", "x".repeat(39)));
}

#[test]
fn text_and_a_qr_code_count_both() {
    let done = finish(&Recognition { lines: vec![line("Order 4711", 0.8)], qr_payloads: vec!["cornermark-ticket-9".into()] });
    assert_eq!(done.copy.as_deref(), Some("Order 4711\ncornermark-ticket-9"));
    assert_eq!(done.hud.message, "Copied 30 characters");
}

#[test]
fn nothing_found_copies_nothing() {
    let done = finish(&Recognition::default());
    assert_eq!(done.copy, None);
    assert_eq!(done.hud.message, "No text found");
    assert_eq!(done.hud.symbol, "text.viewfinder");
}

#[test]
fn the_system_answer_drops_blank_lines_and_orders_lines_and_codes() {
    let found = Recognized {
        lines: vec![
            Found { text: "bottom".into(), bounding_box: [0.1, 0.1, 0.3, 0.1] },
            Found { text: " \t ".into(), bounding_box: [0.1, 0.5, 0.3, 0.1] },
            Found { text: "right".into(), bounding_box: [0.6, 0.81, 0.3, 0.1] },
            Found { text: "left".into(), bounding_box: [0.1, 0.8, 0.3, 0.1] },
        ],
        qr_codes: vec![
            Found { text: "low".into(), bounding_box: [0.1, 0.1, 0.2, 0.2] },
            Found { text: "high".into(), bounding_box: [0.5, 0.6, 0.2, 0.2] },
        ],
    };
    let result = from_system(found);
    assert_eq!(result.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["left", "right", "bottom"]);
    assert_eq!(result.qr_payloads, ["high", "low"]);
}

mod without_a_recognizer {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use cornermark::capture::{Capturer, Services as CaptureServices};
    use cornermark::dispatch::{Feature, Outcome};
    use cornermark::settings::{SettingsStore, shared};
    use cornermark::text_recognition::{Failure, Recognition, Recognizer, Services, TextRecognition};
    use cornermark_capture::{Bitmap, FakeScreenSource};

    /// Windows until W5: no recognizer.
    #[derive(Default)]
    struct Missing(AtomicUsize);

    impl Recognizer for Missing {
        fn available(&self) -> bool {
            false
        }
        fn recognize(&self, _: &Bitmap) -> Result<Recognition, Failure> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(Failure::Unsupported)
        }
    }

    #[test]
    fn copy_text_and_capture_text_report_not_available_and_capture_nothing() {
        let app = cornermark::app();
        let source = Arc::new(FakeScreenSource::new(Vec::new()));
        let outputs = CaptureServices::live(Arc::new(|| {})).outputs;
        let capturer = Capturer::new(
            app.handle(),
            shared(SettingsStore::memory()),
            CaptureServices {
                source: source.clone(),
                outputs,
                screen_permission: Arc::new(|| true),
                pointer: Arc::new(|| None),
                ask_permission: Arc::new(|| panic!("no permission is asked")),
                desktop: Arc::new(Arc::new(cornermark::capture::desktop::FakeDesktop::default())),
            },
        );
        let missing = Arc::new(Missing::default());
        let copied = Arc::new(AtomicUsize::new(0));
        let counter = copied.clone();
        let text = TextRecognition::new(
            Services {
                recognizer: missing.clone(),
                copy_text: Arc::new(move |_| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    true
                }),
            },
            capturer.huds(),
        );
        let later = Outcome::NotAvailableYet(Feature::TextRecognition);
        assert_eq!(text.run(&Bitmap::filled(4, 4, [255; 4])), later);
        assert_eq!(text.capture(&capturer), later);
        assert!(!capturer.is_open() && source.calls().is_empty(), "no overlay, no screen read");
        assert_eq!(missing.0.load(Ordering::SeqCst), 0);
        assert_eq!(copied.load(Ordering::SeqCst), 0);
        assert_eq!(capturer.last_hud(), None);
    }
}
