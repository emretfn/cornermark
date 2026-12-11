//! The translation catalogs: `Localization/<code>.json` at the repository root, shared with the
//! Swift app and embedded byte for byte (never copied into the Rust tree).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::{Language, PluralCategory};

/// One translated entry: a plain string, or one string per plural category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogEntry {
    Text(String),
    Plural(HashMap<PluralCategory, String>),
}

/// A translation table keyed by the English source string. For a plural the key is the English
/// `other` form; a string with a context is keyed `English##context`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub entries: HashMap<String, CatalogEntry>,
}

/// Why a catalog could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    NotJson(String),
    NotAnObject,
    BadEntry(String),
}

impl Catalog {
    /// Reads a catalog: a flat JSON object whose values are strings or objects of plural forms.
    pub fn from_json(json: &str) -> Result<Catalog, CatalogError> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(|e| CatalogError::NotJson(e.to_string()))?;
        let object = value.as_object().ok_or(CatalogError::NotAnObject)?;
        let mut entries = HashMap::with_capacity(object.len());
        for (key, value) in object {
            let entry = match value {
                serde_json::Value::String(s) => CatalogEntry::Text(s.clone()),
                serde_json::Value::Object(forms) => {
                    let mut out = HashMap::new();
                    for (name, form) in forms {
                        let category = PluralCategory::from_name(name).ok_or_else(|| CatalogError::BadEntry(key.clone()))?;
                        let form = form.as_str().ok_or_else(|| CatalogError::BadEntry(key.clone()))?;
                        out.insert(category, form.to_owned());
                    }
                    CatalogEntry::Plural(out)
                }
                _ => return Err(CatalogError::BadEntry(key.clone())),
            };
            entries.insert(key.clone(), entry);
        }
        Ok(Catalog { entries })
    }

    /// The embedded catalog of `language`, parsed once. English has none: the code is English.
    pub fn embedded(language: Language) -> &'static Catalog {
        static EMPTY: OnceLock<Catalog> = OnceLock::new();
        static PARSED: [OnceLock<Catalog>; 40] = [const { OnceLock::new() }; 40];
        let Some(json) = embedded_json(language) else { return EMPTY.get_or_init(Catalog::default) };
        let index = Language::ALL.iter().position(|l| *l == language).unwrap_or(0);
        PARSED[index].get_or_init(|| Catalog::from_json(json).unwrap_or_else(|e| panic!("Localization/{}.json: {e:?}", language.code())))
    }
}

/// The JSON of `language`'s catalog as shipped in `Localization/`, or `None` for English.
pub fn embedded_json(language: Language) -> Option<&'static str> {
    Some(match language.code() {
        "ar" => include_str!("../../../../Localization/ar.json"),
        "bg" => include_str!("../../../../Localization/bg.json"),
        "bn" => include_str!("../../../../Localization/bn.json"),
        "ca" => include_str!("../../../../Localization/ca.json"),
        "cs" => include_str!("../../../../Localization/cs.json"),
        "da" => include_str!("../../../../Localization/da.json"),
        "de" => include_str!("../../../../Localization/de.json"),
        "el" => include_str!("../../../../Localization/el.json"),
        "es" => include_str!("../../../../Localization/es.json"),
        "fa" => include_str!("../../../../Localization/fa.json"),
        "fi" => include_str!("../../../../Localization/fi.json"),
        "fil" => include_str!("../../../../Localization/fil.json"),
        "fr" => include_str!("../../../../Localization/fr.json"),
        "he" => include_str!("../../../../Localization/he.json"),
        "hi" => include_str!("../../../../Localization/hi.json"),
        "hr" => include_str!("../../../../Localization/hr.json"),
        "hu" => include_str!("../../../../Localization/hu.json"),
        "id" => include_str!("../../../../Localization/id.json"),
        "it" => include_str!("../../../../Localization/it.json"),
        "ja" => include_str!("../../../../Localization/ja.json"),
        "ko" => include_str!("../../../../Localization/ko.json"),
        "ms" => include_str!("../../../../Localization/ms.json"),
        "nb" => include_str!("../../../../Localization/nb.json"),
        "nl" => include_str!("../../../../Localization/nl.json"),
        "pl" => include_str!("../../../../Localization/pl.json"),
        "pt-BR" => include_str!("../../../../Localization/pt-BR.json"),
        "pt-PT" => include_str!("../../../../Localization/pt-PT.json"),
        "ro" => include_str!("../../../../Localization/ro.json"),
        "ru" => include_str!("../../../../Localization/ru.json"),
        "sk" => include_str!("../../../../Localization/sk.json"),
        "sr" => include_str!("../../../../Localization/sr.json"),
        "sv" => include_str!("../../../../Localization/sv.json"),
        "ta" => include_str!("../../../../Localization/ta.json"),
        "th" => include_str!("../../../../Localization/th.json"),
        "tr" => include_str!("../../../../Localization/tr.json"),
        "uk" => include_str!("../../../../Localization/uk.json"),
        "vi" => include_str!("../../../../Localization/vi.json"),
        "zh-Hans" => include_str!("../../../../Localization/zh-Hans.json"),
        "zh-Hant" => include_str!("../../../../Localization/zh-Hant.json"),
        _ => return None,
    })
}
