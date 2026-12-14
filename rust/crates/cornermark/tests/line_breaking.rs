//! Interface text in Thai, Japanese and Chinese wraps at word boundaries: Thai has no spaces, so
//! without a segmentation model a Thai sentence never wraps (Rune links ICU4X's dictionaries,
//! `rune/segmenter-dictionaries`).

use cornermark_design::text as type_;

/// How many lines `text` takes at `width` points, by its wrapped height over one line's.
fn lines(text: &str, width: f32) -> f32 {
    cornermark_design::register_fonts();
    let one = rune::text::measure("ก", &[], type_::BODY, None).1;
    let (_, height) = rune::text::measure(text, &[], type_::BODY, Some(width));
    (height / one).round()
}

#[test]
fn thai_japanese_and_chinese_wrap_at_word_boundaries() {
    // "Captures and recordings are saved to the save folder set in General" and similar.
    let thai = "ภาพหน้าจอและการบันทึกจะถูกบันทึกลงในโฟลเดอร์ที่ตั้งไว้ในการตั้งค่าทั่วไป";
    let japanese = "スクリーンショットと録画は一般で設定した保存先フォルダに保存されます";
    let chinese = "截图和录屏会保存到通用设置中指定的保存文件夹";
    for (name, text) in [("th", thai), ("ja", japanese), ("zh", chinese)] {
        assert!(lines(text, 120.0) >= 3.0, "{name}: the sentence wraps into several lines at 120 pt");
    }
}
