//! Text draws in the platform's UI face, loaded from the system: SF Pro and SF Mono on macOS, as
//! the Swift app draws, and Segoe UI Variable on Windows (a Windows convention,
//! `docs/windows-deviations.md`). Nothing is bundled.

use cornermark_design::gallery;
use rune::Env;

/// The families the gallery's text resolved to: (proportional, monospaced).
fn families() -> (String, String) {
    let mut rt = gallery::app().headless_runtime(gallery::SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let family = |text: &str| {
        all.iter()
            .find(|e| e.text.as_deref() == Some(text))
            .and_then(|e| e.text_style.as_ref())
            .and_then(|s| s.family.clone())
            .unwrap_or_else(|| panic!("no text {text}"))
    };
    // "Classic" is a label; "1,240 px" is the large readout, monospaced.
    (family("Classic"), family("1,240 px"))
}

#[test]
fn text_draws_in_the_system_ui_face() {
    let (sans, mono) = families();
    if cfg!(target_os = "macos") {
        assert!(sans.contains("SF") || sans.contains("System"), "proportional text in {sans}");
        assert!(mono.contains("SF") && mono.contains("Mono"), "monospaced text in {mono}");
    } else if cfg!(windows) {
        assert!(sans.starts_with("Segoe UI"), "proportional text in {sans}");
    }
    assert_ne!(sans, "Inter", "Rune's bundled face is not used");
}
