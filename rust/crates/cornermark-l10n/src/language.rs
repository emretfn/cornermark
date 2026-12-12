//! The 40 interface languages (Swift `Language`).

/// A language the interface is translated into. [`Language::code`] is the catalog name
/// (`Localization/<code>.json`) and the BCP 47 tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Language {
    En,
    Ar,
    Bg,
    Bn,
    Ca,
    Cs,
    Da,
    De,
    El,
    Es,
    Fa,
    Fi,
    Fil,
    Fr,
    He,
    Hi,
    Hr,
    Hu,
    Id,
    It,
    Ja,
    Ko,
    Ms,
    Nb,
    Nl,
    Pl,
    PtBr,
    PtPt,
    Ro,
    Ru,
    Sk,
    Sr,
    Sv,
    Ta,
    Th,
    Tr,
    Uk,
    Vi,
    ZhHans,
    ZhHant,
}

use Language::*;

impl Language {
    /// Every language, in the Swift app's order (English first; the picker's order).
    pub const ALL: [Language; 40] = [
        En, Ar, Bg, Bn, Ca, Cs, Da, De, El, Es, Fa, Fi, Fil, Fr, He, Hi, Hr, Hu, Id, It, Ja, Ko, Ms, Nb, Nl, Pl, PtBr, PtPt, Ro, Ru, Sk,
        Sr, Sv, Ta, Th, Tr, Uk, Vi, ZhHans, ZhHant,
    ];

    /// The catalog name and BCP 47 tag: `en`, `pt-BR`, `zh-Hant`.
    pub const fn code(self) -> &'static str {
        match self {
            En => "en",
            Ar => "ar",
            Bg => "bg",
            Bn => "bn",
            Ca => "ca",
            Cs => "cs",
            Da => "da",
            De => "de",
            El => "el",
            Es => "es",
            Fa => "fa",
            Fi => "fi",
            Fil => "fil",
            Fr => "fr",
            He => "he",
            Hi => "hi",
            Hr => "hr",
            Hu => "hu",
            Id => "id",
            It => "it",
            Ja => "ja",
            Ko => "ko",
            Ms => "ms",
            Nb => "nb",
            Nl => "nl",
            Pl => "pl",
            PtBr => "pt-BR",
            PtPt => "pt-PT",
            Ro => "ro",
            Ru => "ru",
            Sk => "sk",
            Sr => "sr",
            Sv => "sv",
            Ta => "ta",
            Th => "th",
            Tr => "tr",
            Uk => "uk",
            Vi => "vi",
            ZhHans => "zh-Hans",
            ZhHant => "zh-Hant",
        }
    }

    /// The language whose [`code`](Self::code) is exactly `code` (what settings store).
    pub fn from_code(code: &str) -> Option<Language> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// The language's name for itself, shown in the picker so anyone can find their own.
    pub const fn native_name(self) -> &'static str {
        match self {
            En => "English",
            Ar => "العربية",
            Bg => "Български",
            Bn => "বাংলা",
            Ca => "Català",
            Cs => "Čeština",
            Da => "Dansk",
            De => "Deutsch",
            El => "Ελληνικά",
            Es => "Español",
            Fa => "فارسی",
            Fi => "Suomi",
            Fil => "Filipino",
            Fr => "Français",
            He => "עברית",
            Hi => "हिन्दी",
            Hr => "Hrvatski",
            Hu => "Magyar",
            Id => "Bahasa Indonesia",
            It => "Italiano",
            Ja => "日本語",
            Ko => "한국어",
            Ms => "Bahasa Melayu",
            Nb => "Norsk bokmål",
            Nl => "Nederlands",
            Pl => "Polski",
            PtBr => "Português (Brasil)",
            PtPt => "Português (Portugal)",
            Ro => "Română",
            Ru => "Русский",
            Sk => "Slovenčina",
            Sr => "Српски",
            Sv => "Svenska",
            Ta => "தமிழ்",
            Th => "ไทย",
            Tr => "Türkçe",
            Uk => "Українська",
            Vi => "Tiếng Việt",
            ZhHans => "简体中文",
            ZhHant => "繁體中文",
        }
    }

    /// Arabic, Hebrew and Persian read right to left; the interface mirrors for them.
    pub const fn is_right_to_left(self) -> bool {
        matches!(self, Ar | He | Fa)
    }

    /// Picks the first of `preferences` (most preferred first, as the OS lists them) that names a
    /// supported language, or English when none does.
    pub fn resolve<'a>(preferences: impl IntoIterator<Item = &'a str>) -> Language {
        preferences.into_iter().find_map(Language::from_preference).unwrap_or(En)
    }

    /// Maps one language tag such as `pt-PT`, `zh-Hant-TW`, `nb-NO`, `tr` or `zh_TW` to a
    /// supported language.
    pub fn from_preference(tag: &str) -> Option<Language> {
        let tag = tag.replace('_', "-");
        let mut parts = tag.split('-').filter(|p| !p.is_empty());
        let code = parts.next()?.to_ascii_lowercase();
        let rest: Vec<&str> = parts.collect();
        let script = rest.iter().find(|p| p.len() == 4).map(|s| {
            let mut c = s.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + &c.as_str().to_ascii_lowercase()).unwrap_or_default()
        });
        let region =
            rest.iter().find(|p| p.len() == 2 || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))).map(|r| r.to_ascii_uppercase());
        Some(match code.as_str() {
            "zh" => {
                let traditional =
                    script.as_deref() == Some("Hant") || (script.is_none() && matches!(region.as_deref(), Some("TW" | "HK" | "MO")));
                if traditional { ZhHant } else { ZhHans }
            }
            // Brazil writes the unmarked form; every other Portuguese-speaking region follows the European norm.
            "pt" => {
                if region.is_none() || region.as_deref() == Some("BR") {
                    PtBr
                } else {
                    PtPt
                }
            }
            "no" | "nb" | "nn" => Nb,
            "tl" | "fil" => Fil,
            "iw" => He,
            "in" => Id,
            other => return Self::ALL.into_iter().find(|l| l.code() == other),
        })
    }
}
