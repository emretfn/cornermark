//! The interface language at launch and live language changes.
//!
//! Views read strings through `cornermark_l10n::tr` when they build. A language change
//! ([`cornermark_l10n::set_language`]) reaches every window through [`follow`]: it wakes the
//! window with the new direction, and its view rebuilds in place with the new strings, keeping
//! its state. Rune's own labels, native menus and the tray menu follow as well.

use cornermark_l10n::{self as l10n, Language, Localizer};
use rune::{AppHandle, Direction};

use crate::Shell;

/// The language at launch: the system's first preferred language Cornermark speaks, else English.
pub fn at_launch() -> Language {
    Language::resolve(rune_i18n::system_languages().iter().map(String::as_str))
}

/// Sets the interface language at launch: the one picked in Settings, else [`at_launch`].
/// Numbers keep the system's region settings when the system already runs in that language
/// (`de_CH` stays Swiss), as the Swift app does.
pub fn set_at_launch(picked: Option<Language>) {
    apply_setting(picked);
}

/// Shows the interface in the language picked in Settings, or the system's when `None` (Swift
/// `L10n.setLanguage(settings.interfaceLanguage(preferences:))`). Every open window follows.
pub fn apply_setting(picked: Option<Language>) {
    let language = picked.unwrap_or_else(at_launch);
    match cornermark_platform::system_locale() {
        Some(locale) => l10n::set_language_in(language, &locale),
        None => l10n::set_language(language),
    };
}

/// The direction views lay out in for the current language.
pub fn direction() -> Direction {
    if l10n::is_right_to_left() { Direction::Rtl } else { Direction::Ltr }
}

/// Tells Rune the language: its native menus' direction and its own labels' locale.
pub(crate) fn apply_to_rune(now: &Localizer) {
    rune::labels::set_locale(now.language().code());
    rune::labels::set_direction(if now.is_right_to_left() { Direction::Rtl } else { Direction::Ltr });
}

/// Keeps `handle`'s window on the current language: on every change its state takes the new
/// revision and direction, which re-runs its view.
pub(crate) fn follow(handle: AppHandle<Shell>) {
    l10n::on_change(move |now| {
        apply_to_rune(now);
        let (revision, rtl) = (l10n::revision(), now.is_right_to_left());
        handle.update(move |s, _| {
            s.language_revision = revision;
            s.right_to_left = rtl;
        });
    })
    .forever();
}
