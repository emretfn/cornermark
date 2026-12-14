//! The system locale is readable without any permission on the platforms the app ships on.

#[test]
#[cfg(any(target_os = "macos", windows))]
fn the_system_locale_has_a_language() {
    let locale = cornermark_platform::system_locale().expect("the OS names a locale");
    let language = locale.split(['_', '-', '@']).next().unwrap();
    assert!((2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_alphabetic()), "{locale}");
}
