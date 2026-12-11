//! The Mac's (or Windows') region is kept when the system already runs in the chosen language,
//! as Swift's `L10n.setLanguage(_:current:)` does. Expected numbers are what Foundation writes
//! for these locales on macOS 26 (`Int.formatted(.number.locale(l).grouping(.automatic))`).

use cornermark_l10n::{Language, Localizer};

#[test]
fn the_system_region_is_kept_when_the_system_speaks_the_chosen_language() {
    let de_ch = Localizer::with_system_locale(Language::De, "de_CH");
    assert_eq!(de_ch.locale_tag(), "de-CH");
    assert_eq!(de_ch.format(1_234_567), "1'234'567");
    assert_eq!(de_ch.format(1_234.5), "1'234.5");

    let fr_ca = Localizer::with_system_locale(Language::Fr, "fr_CA");
    assert_eq!(fr_ca.format(1_234_567), "1\u{a0}234\u{a0}567");

    let hi_in = Localizer::with_system_locale(Language::Hi, "hi_IN");
    assert_eq!(hi_in.format(1_234_567), "12,34,567");

    // A region override in the system locale (`@rg=`) decides the region, as on macOS.
    let en_rg = Localizer::with_system_locale(Language::En, "en_US@rg=dezzzz");
    assert_eq!(en_rg.format(1_234_567), "1.234.567");
}

#[test]
fn another_language_than_the_systems_uses_its_default_locale() {
    let de = Localizer::with_system_locale(Language::De, "en_US");
    assert_eq!(de.locale_tag(), "de");
    assert_eq!(de.format(1_200), "1.200");

    // Arabic on a Swiss German Mac: the Arabic default, Arabic-Indic digits.
    let ar = Localizer::with_system_locale(Language::Ar, "de_CH");
    assert_eq!(ar.locale_tag(), "ar-u-nu-arab");
    assert_eq!(ar.format(1_200), "١٬٢٠٠");
    assert!(ar.is_right_to_left());

    // Arabic on a Moroccan Arabic Mac keeps Morocco's numbers.
    let ar_ma = Localizer::with_system_locale(Language::Ar, "ar_MA");
    assert_eq!(ar_ma.locale_tag(), "ar-MA");
    assert_eq!(ar_ma.format(1_200), "1.200");
}

#[test]
fn the_region_never_changes_which_strings_are_shown() {
    let de_ch = Localizer::with_system_locale(Language::De, "de_CH");
    assert_eq!(de_ch.tr("General", &[]), Localizer::new(Language::De).tr("General", &[]));
    assert_eq!(de_ch.tr_plural("{count} day", "{count} days", 1_200, &[]), "1'200 Tage");
}

#[test]
fn a_region_override_replaces_or_adds_the_region() {
    // Foundation: en_US@rg=chzzzz and fr_FR@rg=chzzzz both write 1'234'567.
    assert_eq!(Localizer::with_system_locale(Language::En, "en_US@rg=chzzzz").locale_tag(), "en-CH");
    assert_eq!(Localizer::with_system_locale(Language::Fr, "fr_FR@rg=chzzzz").format(1_234_567), "1'234'567");
    assert_eq!(Localizer::with_system_locale(Language::En, "en@rg=dezzzz").locale_tag(), "en-DE");
    assert_eq!(Localizer::with_system_locale(Language::ZhHant, "zh-Hant_TW").locale_tag(), "zh-Hant-TW");
}
