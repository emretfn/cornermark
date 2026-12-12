//! The pure half of Windows' text recognition (W5), on every OS: how Windows.Media.Ocr's lines
//! become Vision-like lines, and the picture it is handed. The recognizer itself runs on the
//! fixture pictures in `cornermark`'s `text_recognition_golden.rs` (Windows CI).

use cornermark_platform::windows_text::{PixelRect, Word, lines, ocr_picture};

fn word(text: &str, x: f64, y: f64, w: f64, h: f64) -> Word {
    Word { text: text.into(), bounds: PixelRect::from_xywh(x, y, w, h) }
}

fn close(got: [f64; 4], want: [f64; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9)
}

#[test]
fn a_line_of_close_words_stays_one_line_with_windows_text_and_the_words_box() {
    // 700 × 238, "Hello Cornermark OCR" with word gaps of ~12 px on a 36 px tall line.
    let words =
        [word("Hello", 24.0, 40.0, 100.0, 36.0), word("Cornermark", 136.0, 40.0, 220.0, 36.0), word("OCR", 368.0, 42.0, 72.0, 34.0)];
    let got = lines("Hello Cornermark OCR", &words, 700, 238);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].text, "Hello Cornermark OCR");
    assert!(close(got[0].bounding_box, [24.0 / 700.0, 1.0 - 76.0 / 238.0, 416.0 / 700.0, 36.0 / 238.0]), "{:?}", got[0].bounding_box);
}

#[test]
fn words_far_apart_on_one_row_become_two_lines_as_vision_reads_columns() {
    // The two-columns fixture: "Left side" at 24…192 px, "Right side" from 600 px, 1000 × 260.
    let words = [
        word("Left", 24.0, 60.0, 80.0, 37.0),
        word("side", 116.0, 60.0, 76.0, 37.0),
        word("Right", 600.0, 58.0, 100.0, 40.0),
        word("side", 712.0, 60.0, 82.0, 37.0),
    ];
    let got = lines("Left side Right side", &words, 1000, 260);
    let texts: Vec<&str> = got.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["Left side", "Right side"]);
    assert!(close(got[0].bounding_box, [0.024, 1.0 - 97.0 / 260.0, 0.168, 37.0 / 260.0]), "{:?}", got[0].bounding_box);
    assert!(close(got[1].bounding_box, [0.6, 1.0 - 98.0 / 260.0, 0.194, 40.0 / 260.0]), "{:?}", got[1].bounding_box);
}

#[test]
fn a_split_line_written_without_spaces_joins_its_words_without_spaces() {
    let words = [word("日本", 0.0, 0.0, 40.0, 20.0), word("語", 42.0, 0.0, 20.0, 20.0), word("文字", 300.0, 0.0, 40.0, 20.0)];
    let got = lines("日本語文字", &words, 400, 20);
    let texts: Vec<&str> = got.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["日本語", "文字"]);
}

#[test]
fn no_words_no_lines() {
    assert!(lines("", &[], 10, 10).is_empty());
}

#[test]
fn the_ocr_picture_is_opaque_bgra_over_white() {
    // Red opaque, then a transparent pixel (reads as white), then half-transparent black.
    let rgba = [255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 128];
    let (w, h, bgra) = ocr_picture(3, 1, &rgba, 100);
    assert_eq!((w, h), (3, 1));
    assert_eq!(bgra, [0, 0, 255, 255, 255, 255, 255, 255, 127, 127, 127, 255]);
}

#[test]
fn a_picture_over_the_largest_side_shrinks_by_a_whole_factor_averaging_blocks() {
    // 5 × 2 with a largest side of 2: factor 3 → 2 × 1; the right block is the leftover columns.
    let mut rgba = Vec::new();
    for _ in 0..2 {
        for v in [0u8, 0, 90, 30, 30] {
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let (w, h, bgra) = ocr_picture(5, 2, &rgba, 2);
    assert_eq!((w, h), (2, 1));
    assert_eq!(bgra, [30, 30, 30, 255, 30, 30, 30, 255]);
}
