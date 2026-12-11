//! One language's lookups: the catalog, the number formats, and the pseudo language.

use std::fmt;
use std::sync::Arc;

use rune_i18n::LocaleFormats;

use crate::Language;
use crate::catalog::{Catalog, CatalogEntry};
use crate::format::{self, Arg};

/// Joins an English string and the context that tells its senses apart into one catalog key.
pub const CONTEXT_SEPARATOR: &str = "##";

/// The English a key shows: the key itself, without a context.
pub fn english_text(key: &str) -> &str {
    key.find(CONTEXT_SEPARATOR).map_or(key, |i| &key[..i])
}

/// A transform the pseudo language renders every string through.
pub type Pseudo = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// Looks strings up in one language. The process-wide current one is [`crate::current`]; tests
/// and tools can make their own.
#[derive(Clone)]
pub struct Localizer {
    language: Language,
    /// The BCP 47 tag numbers are written in.
    locale: String,
    catalog: &'static Catalog,
    formats: Arc<LocaleFormats>,
    pseudo: Option<Pseudo>,
}

impl fmt::Debug for Localizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Localizer").field("language", &self.language).field("pseudo", &self.pseudo.is_some()).finish()
    }
}

impl Localizer {
    /// Lookups in `language` from its shipped catalog, numbers in the language's default locale.
    pub fn new(language: Language) -> Localizer {
        Localizer::make(language, None)
    }

    /// Lookups in `language` on a system whose locale is `system_locale` (`de_CH`, `de-CH`,
    /// `en_US@rg=dezzzz`): when the system already runs in `language`, numbers keep its region
    /// settings; otherwise they use the language's default locale. Strings are the same either way.
    pub fn with_system_locale(language: Language, system_locale: &str) -> Localizer {
        Localizer::make(language, Some(system_locale))
    }

    fn make(language: Language, system_locale: Option<&str>) -> Localizer {
        let locale = format::locale_for(language, system_locale);
        Localizer { language, catalog: Catalog::embedded(language), formats: Arc::new(LocaleFormats::new(&locale)), locale, pseudo: None }
    }

    /// For checks: `language`'s direction and numbers, but every string, translated or not, is the
    /// English rendered through `transform`, so a hard-coded string stands out.
    pub fn pseudo(language: Language, transform: impl Fn(&str) -> String + Send + Sync + 'static) -> Localizer {
        Localizer { pseudo: Some(Arc::new(transform)), ..Localizer::new(language) }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn is_pseudo(&self) -> bool {
        self.pseudo.is_some()
    }

    pub fn is_right_to_left(&self) -> bool {
        self.language.is_right_to_left()
    }

    /// The BCP 47 tag numbers and dates are formatted in (`de-CH`, `ar-u-nu-arab`).
    pub fn locale_tag(&self) -> &str {
        &self.locale
    }

    fn lookup(&self, key: &str) -> Option<CatalogEntry> {
        match &self.pseudo {
            Some(pseudo) => Some(CatalogEntry::Text(pseudo(english_text(key)))),
            None => self.catalog.entries.get(key).cloned(),
        }
    }

    /// The interface string for the English `key` (`English` or `English##context`), with its
    /// `{placeholders}` filled from `args`.
    pub fn tr(&self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        match self.lookup(key) {
            Some(CatalogEntry::Text(translated)) => format::fill(&translated, args, &self.formats),
            _ => format::fill(english_text(key), args, &self.formats),
        }
    }

    /// A counted string. `one` and `other` are the English forms; the catalog key is `other`;
    /// `{count}` is written in the language's digits.
    pub fn tr_plural(&self, one: &str, other: &str, count: i64, args: &[(&str, Arg<'_>)]) -> String {
        let mut all: Vec<(&str, Arg<'_>)> = args.to_vec();
        all.push(("count", Arg::Int(count)));
        match self.lookup(other) {
            Some(CatalogEntry::Plural(forms)) => {
                let category = self.language.plural_category(count);
                let form = forms.get(&category).or_else(|| forms.get(&crate::PluralCategory::Other)).map_or(other, String::as_str);
                return format::fill(form, &all, &self.formats);
            }
            Some(CatalogEntry::Text(pseudo)) if pseudo != other => {
                if count == 1
                    && let Some(CatalogEntry::Text(pseudo_one)) = self.lookup(one)
                {
                    return format::fill(&pseudo_one, &all, &self.formats);
                }
                return format::fill(&pseudo, &all, &self.formats);
            }
            _ => {}
        }
        format::fill(if count == 1 { one } else { other }, &all, &self.formats)
    }

    /// Writes a placeholder value the way this language does (`1.200` in German).
    pub fn format<'a>(&self, value: impl Into<Arg<'a>>) -> String {
        format::write(&value.into(), &self.formats)
    }
}
