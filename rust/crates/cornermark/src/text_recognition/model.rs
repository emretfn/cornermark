//! What text recognition found, and what the app does with it (Swift `OCRResult`, `readingOrder`,
//! `AppCoordinator.finishOCR`). No system calls.

use cornermark_core::geometry::Rect;
use cornermark_l10n::{tr, tr_args, tr_plural};
use unicode_segmentation::UnicodeSegmentation;

use crate::capture::output::Hud;

/// One recognized line of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// The recognizer's normalized box: 0…1 of the picture, origin at the bottom left (Vision's).
    pub bounding_box: Rect,
}

/// Everything recognized in one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recognition {
    /// In reading order ([`reading_order`]).
    pub lines: Vec<Line>,
    /// QR code payloads, top to bottom.
    pub qr_payloads: Vec<String>,
}

impl Recognition {
    /// The lines joined by newlines.
    pub fn text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.qr_payloads.is_empty()
    }

    /// What lands on the clipboard: the text, then each QR payload, one per line.
    pub fn clipboard_text(&self) -> String {
        let text = self.text();
        let mut parts: Vec<&str> = Vec::new();
        if !text.is_empty() {
            parts.push(&text);
        }
        parts.extend(self.qr_payloads.iter().map(String::as_str));
        parts.join("\n")
    }
}

/// Top to bottom, then left to right; a line whose vertical center is within half a line (the
/// smaller of the two heights) of a row's first line joins that row.
pub fn reading_order(mut lines: Vec<Line>) -> Vec<Line> {
    // Stable, as Swift's `sorted` is.
    lines.sort_by(|a, b| b.bounding_box.mid_y().total_cmp(&a.bounding_box.mid_y()));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        let joins = rows.last().and_then(|r| r.first()).is_some_and(|first| {
            (first.bounding_box.mid_y() - line.bounding_box.mid_y()).abs()
                < first.bounding_box.height().min(line.bounding_box.height()) * 0.5
        });
        match rows.last_mut() {
            Some(row) if joins => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|a, b| a.bounding_box.min_x().total_cmp(&b.bounding_box.min_x()));
            row
        })
        .collect()
}

/// What to do with a recognition: the text to copy, if any, and the HUD (Swift `finishOCR`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub copy: Option<String>,
    pub hud: Hud,
}

/// Swift's `String.count`: user-perceived characters.
fn characters(s: &str) -> usize {
    s.graphemes(true).count()
}

pub fn finish(result: &Recognition) -> Finished {
    if result.is_empty() {
        return Finished { copy: None, hud: Hud { message: tr("No text found"), symbol: "text.viewfinder" } };
    }
    let text = result.clipboard_text();
    let hud = match result.qr_payloads.first() {
        Some(qr) if result.lines.is_empty() => {
            let code: String = qr.graphemes(true).take(40).collect();
            Hud { message: tr_args("Copied QR code: {code}", &[("code", code.into())]), symbol: "qrcode" }
        }
        _ => {
            let count = characters(&text) as i64;
            Hud { message: tr_plural("Copied {count} character", "Copied {count} characters", count), symbol: "text.viewfinder" }
        }
    };
    Finished { copy: Some(text), hud }
}

/// The HUD when the recognizer failed.
pub fn failed() -> Hud {
    Hud::warning(&tr("Text recognition failed"))
}
