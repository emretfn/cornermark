//! Text recognition (C6; Swift `OCR.swift`, `AppCoordinator.runOCR/finishOCR`): the text and QR
//! codes in a picture, copied to the clipboard with a HUD saying what was copied.
//!
//! Two ways in: Capture Text (the OCR shortcut, menu tile or `cornermark://ocr`) runs an area
//! capture whose picture goes here instead of being copied, saved or shown on a card; a Quick
//! Access card's Copy Text button sends the card's picture here ([`TextSeams`]).
//!
//! The recognizer sits behind [`Recognizer`]. [`SystemRecognizer`] is Vision on macOS, through
//! `cornermark_platform::text`; on Windows that answers `Unsupported` until W5 adds Windows' OCR
//! there, and the actions report "not available yet" meanwhile. [`model`] holds Swift's reading
//! order and the HUD texts.

pub mod model;

use std::sync::Arc;

use cornermark_capture::Bitmap;
use cornermark_core::geometry::Rect;
use cornermark_platform::text::{self as system, RecognizeError};

use crate::capture::Capturer;
use crate::dispatch::{Feature, Outcome};
use crate::hud::Huds;
use crate::quick_access::Seams;
use crate::quick_access::model::Card;
pub use model::{Line, Recognition, finish, reading_order};

/// Why there is no recognition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No recognizer on this system yet (Windows until W5).
    Unsupported,
    /// The recognizer failed (Swift `OCRError.visionFailed`).
    Failed(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unsupported => f.write_str("unsupported"),
            Failure::Failed(why) => write!(f, "visionFailed({why})"),
        }
    }
}

/// Recognizes text and QR codes in a picture. Blocking: call it off the UI thread.
pub trait Recognizer: Send + Sync {
    /// Whether [`Recognizer::recognize`] can answer anything but [`Failure::Unsupported`].
    fn available(&self) -> bool {
        true
    }
    fn recognize(&self, picture: &Bitmap) -> Result<Recognition, Failure>;
}

/// The system's recognizer: Vision on macOS; Windows' arrives with W5.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRecognizer;

impl Recognizer for SystemRecognizer {
    fn available(&self) -> bool {
        system::available()
    }
    fn recognize(&self, picture: &Bitmap) -> Result<Recognition, Failure> {
        let found = system::recognize(picture.width(), picture.height(), picture.rgba()).map_err(|e| match e {
            RecognizeError::Unsupported => Failure::Unsupported,
            RecognizeError::Failed(why) => Failure::Failed(why),
        })?;
        Ok(from_system(found))
    }
}

fn rect(b: [f64; 4]) -> Rect {
    Rect::new(b[0], b[1], b[2], b[3])
}

/// Swift `recognizeSync` after Vision answered: blank lines dropped, lines in reading order, QR
/// codes top to bottom.
pub fn from_system(found: system::Recognized) -> Recognition {
    // Swift trims `.whitespaces`: spaces and tabs, not line breaks.
    let blank = |s: &str| s.trim_matches(|c: char| c.is_whitespace() && c != '\n' && c != '\r').is_empty();
    let lines =
        found.lines.into_iter().filter(|l| !blank(&l.text)).map(|l| Line { text: l.text, bounding_box: rect(l.bounding_box) }).collect();
    let mut codes = found.qr_codes;
    codes.sort_by(|a, b| (b.bounding_box[1] + b.bounding_box[3]).total_cmp(&(a.bounding_box[1] + a.bounding_box[3])));
    Recognition { lines: reading_order(lines), qr_payloads: codes.into_iter().map(|c| c.text).collect() }
}

/// What text recognition reaches outside the app.
#[derive(Clone)]
pub struct Services {
    pub recognizer: Arc<dyn Recognizer>,
    /// Puts text on the clipboard; false when it could not.
    pub copy_text: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

impl Services {
    /// The system's recognizer and clipboard. In a debug build run with
    /// `CORNERMARK_ISOLATED_ROOT`, a private clipboard that never reaches the system's (as the
    /// capture's isolated outputs).
    pub fn live() -> Services {
        let isolated = cfg!(debug_assertions) && std::env::var_os(crate::settings::ISOLATED_ROOT).is_some();
        let copy_text: Arc<dyn Fn(&str) -> bool + Send + Sync> = if isolated {
            Arc::new(|_| true)
        } else {
            Arc::new(|text| rune::clipboard::clipboard_write_formats(rune::ClipboardOffer::new().text(text)).is_ok())
        };
        Services { recognizer: Arc::new(SystemRecognizer), copy_text }
    }
}

/// Recognizes pictures and copies what they say. Cheap to clone.
#[derive(Clone)]
pub struct TextRecognition {
    services: Services,
    huds: Huds,
}

impl std::fmt::Debug for TextRecognition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextRecognition")
    }
}

impl TextRecognition {
    pub fn new(services: Services, huds: Huds) -> TextRecognition {
        TextRecognition { services, huds }
    }

    /// Recognizes `picture`, copies the text and QR payloads, and says so in the HUD (Swift
    /// `runOCR` + `finishOCR`). Blocking: call it off the UI thread. Without a recognizer on this
    /// system it does nothing and reports not available.
    pub fn run(&self, picture: &Bitmap) -> Outcome {
        if !self.services.recognizer.available() {
            return self.unsupported();
        }
        match self.services.recognizer.recognize(picture) {
            Ok(result) => {
                let done = finish(&result);
                if let Some(text) = &done.copy {
                    (self.services.copy_text)(text);
                }
                self.huds.show(done.hud);
                Outcome::Done
            }
            Err(Failure::Unsupported) => self.unsupported(),
            Err(failure) => {
                eprintln!("cornermark: text recognition failed: {failure}");
                self.huds.show(model::failed());
                Outcome::Done
            }
        }
    }

    fn unsupported(&self) -> Outcome {
        crate::links::log("text recognition: not available yet (no recognizer on this system)");
        Outcome::NotAvailableYet(Feature::TextRecognition)
    }

    /// Capture Text: an area capture whose picture is recognized instead of delivered (Swift
    /// `perform(.captureOCR)`). Nothing is copied as a picture, saved, or shown on a card.
    pub fn capture(&self, capturer: &Capturer) -> Outcome {
        if !self.services.recognizer.available() {
            return Outcome::NotAvailableYet(Feature::TextRecognition);
        }
        let me = self.clone();
        capturer.begin_with(crate::url_action::CaptureMode::Area, move |shot| {
            me.run(&shot.image);
        })
    }
}

/// The Quick Access card's Copy Text button: recognizes the card's picture, and the card stays.
/// The card's other seams stay as `inner` answers them.
pub struct TextSeams {
    pub text: TextRecognition,
    pub inner: Arc<dyn Seams>,
}

impl Seams for TextSeams {
    fn annotate(&self, card: &Card) -> Outcome {
        self.inner.annotate(card)
    }
    fn pin(&self, card: &Card) -> Outcome {
        self.inner.pin(card)
    }
    fn recognize_text(&self, card: &Card) -> Outcome {
        self.text.run(&card.image)
    }
}

/// Adds Capture Text to `app`: the OCR shortcut, menu tile and link run an area capture whose
/// text is copied. Run after `quick_access::install` (it keeps the capturer and the cards).
pub fn install(app: &mut rune::App<crate::Shell>, capturer: &Capturer, cards: &crate::quick_access::QuickAccess, text: TextRecognition) {
    let (capture, cards, shell) = (capturer.clone(), cards.clone(), app.handle());
    app.handle().update(move |s, _| {
        s.features = Box::new(crate::dispatch::ShellFeatures {
            capture: Some(capture),
            quick_access: Some(cards),
            text: Some(text),
            ..crate::dispatch::ShellFeatures::new(shell)
        })
    });
}
