//! Ported from `Tests/CornermarkL10nTests/L10nTests.swift`.

use cornermark_l10n::{Catalog, CatalogEntry, Language, Localizer, PluralCategory};

#[test]
fn the_system_preference_picks_the_first_supported_language() {
    let r = |p: &[&str]| Language::resolve(p.iter().copied());
    assert_eq!(r(&["xx-YY", "tr-TR", "de-DE"]), Language::Tr);
    assert_eq!(r(&["kl", "eu"]), Language::En);
    assert_eq!(r(&[]), Language::En);
    assert_eq!(r(&["zh-Hant-TW"]), Language::ZhHant);
    assert_eq!(r(&["zh-HK"]), Language::ZhHant);
    assert_eq!(r(&["zh-Hans-CN"]), Language::ZhHans);
    assert_eq!(r(&["pt"]), Language::PtBr);
    assert_eq!(r(&["pt-PT"]), Language::PtPt);
    assert_eq!(r(&["pt-AO"]), Language::PtPt);
    assert_eq!(r(&["no-NO"]), Language::Nb);
    assert_eq!(r(&["en-GB"]), Language::En);
    assert_eq!(r(&["sr-Latn-RS"]), Language::Sr);
    // Aliases and POSIX-style tags (what Windows and Linux report).
    assert_eq!(r(&["iw-IL"]), Language::He);
    assert_eq!(r(&["in"]), Language::Id);
    assert_eq!(r(&["tl-PH"]), Language::Fil);
    assert_eq!(r(&["nn_NO"]), Language::Nb);
    assert_eq!(r(&["zh_TW"]), Language::ZhHant);
    assert_eq!(r(&["DE-de"]), Language::De);
}

#[test]
fn plural_rules_need_the_forms_swift_needs_and_ignore_the_sign() {
    // From Tests/CornermarkL10nTests (F1's fixtures pin categories, not the required sets).
    assert_eq!(Language::Ar.required_plural_categories(), PluralCategory::ALL);
    assert_eq!(Language::Ja.required_plural_categories(), [PluralCategory::Other]);
    assert_eq!(
        Language::Pl.required_plural_categories(),
        [PluralCategory::One, PluralCategory::Few, PluralCategory::Many, PluralCategory::Other]
    );
    // Swift uses the magnitude; F1's fixtures have no negative counts.
    assert_eq!(Language::Ru.plural_category(-21), PluralCategory::One);
    assert_eq!(Language::En.plural_category(-1), PluralCategory::One);
}

#[test]
fn every_language_has_a_name_in_its_own_script_and_three_read_right_to_left() {
    assert_eq!(Language::ALL.len(), 40);
    assert_eq!(Language::Tr.native_name(), "Türkçe");
    let rtl: Vec<&str> = Language::ALL.iter().filter(|l| l.is_right_to_left()).map(|l| l.code()).collect();
    assert_eq!(rtl, ["ar", "fa", "he"]);
}

#[test]
fn english_needs_no_catalog() {
    let en = Localizer::new(Language::En);
    assert_eq!(en.tr("Version {version}.", &[("version", "1.2".into())]), "Version 1.2.");
    assert_eq!(en.tr_plural("{count} day", "{count} days", 1, &[]), "1 day");
    assert_eq!(en.tr_plural("{count} day", "{count} days", 1_200, &[]), "1,200 days");
}

#[test]
fn switching_language_translates() {
    assert_eq!(Localizer::new(Language::Tr).tr("General", &[]), "Genel");
    assert_eq!(Localizer::new(Language::Tr).tr_plural("{count} day", "{count} days", 3, &[]), "3 gün");
    let ar = Localizer::new(Language::Ar);
    assert!(ar.tr_plural("{count} second", "{count} seconds", 5, &[]).contains('٥'));
    assert_eq!(ar.tr_plural("{count} second", "{count} seconds", 2, &[]), "ثانيتان");
    assert!(Localizer::new(Language::De).tr_plural("{count} day", "{count} days", 1_200, &[]).starts_with("1.200"));
}

#[test]
fn a_catalog_parses_plural_forms_and_rejects_unknown_categories() {
    let c = Catalog::from_json(r#"{"Save": "Kaydet", "{count} days": {"one": "{count} gün", "other": "{count} gün"}}"#).unwrap();
    assert_eq!(c.entries["Save"], CatalogEntry::Text("Kaydet".into()));
    let CatalogEntry::Plural(forms) = &c.entries["{count} days"] else { panic!("not a plural") };
    assert_eq!(forms[&PluralCategory::One], "{count} gün");
    assert!(Catalog::from_json(r#"{"x": {"several": "y"}}"#).is_err());
}

#[test]
fn each_sense_has_its_own_translation_and_english_is_unchanged() {
    assert_eq!(Localizer::new(Language::En).tr("Capture##button", &[]), "Capture");
    let pseudo = Localizer::pseudo(Language::Ar, |s| format!("‹{s}›"));
    assert_eq!(pseudo.tr("Capture##button", &[]), "‹Capture›");
    // From Tests/CornermarkL10nTests (F1's fixtures have no pseudo language).
    assert_eq!(pseudo.tr("Save", &[]), "‹Save›");
    assert_eq!(pseudo.tr("Version {version}.", &[("version", "2".into())]), "‹Version 2.›");
    assert_eq!(pseudo.tr_plural("{count} day", "{count} days", 1, &[]), "‹١ day›");
    assert_eq!(pseudo.tr_plural("{count} day", "{count} days", 3, &[]), "‹٣ days›");
}
