//! Placeholder values and how they are written: numbers in the language's digits and grouping.

use std::borrow::Cow;

use rune_i18n::LocaleFormats;

use crate::Language;

/// A value for a `{placeholder}`. Integers are written with the locale's digits and grouping,
/// floats with 0 to 2 fraction digits; text goes in as it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg<'a> {
    Text(Cow<'a, str>),
    Int(i64),
    Float(f64),
}

impl<'a> From<&'a str> for Arg<'a> {
    fn from(s: &'a str) -> Self {
        Arg::Text(Cow::Borrowed(s))
    }
}
impl<'a> From<&'a String> for Arg<'a> {
    fn from(s: &'a String) -> Self {
        Arg::Text(Cow::Borrowed(s))
    }
}
impl From<String> for Arg<'_> {
    fn from(s: String) -> Self {
        Arg::Text(Cow::Owned(s))
    }
}
macro_rules! int_arg {
    ($($t:ty),*) => {$(
        impl From<$t> for Arg<'_> {
            fn from(n: $t) -> Self { Arg::Int(i64::try_from(n).unwrap_or(i64::MAX)) }
        }
    )*};
}
int_arg!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);
impl From<f64> for Arg<'_> {
    fn from(n: f64) -> Self {
        Arg::Float(n)
    }
}
impl From<f32> for Arg<'_> {
    fn from(n: f32) -> Self {
        Arg::Float(f64::from(n))
    }
}

/// The locale numbers are written in for `language`, matching what the Swift app's Foundation
/// writes: Arabic's CLDR default writes Latin digits, but the Arabic catalog writes Arabic-Indic
/// digits inside sentences, so Swift asks for `arab`; Apple's Bengali writes Latin digits where
/// ICU4X's CLDR data picks Bengali ones.
pub(crate) fn number_locale(language: Language) -> &'static str {
    match language {
        Language::Ar => "ar-u-nu-arab",
        Language::Bn => "bn-u-nu-latn",
        other => other.code(),
    }
}

/// The locale numbers are written in when the system's locale is `system` (a macOS identifier
/// such as `de_CH` or `en_US@rg=dezzzz`, or a BCP 47 tag such as `de-CH`): the system's own when
/// it already runs in `language`, so its region settings are kept (Swift `L10n.apply`), else the
/// language's default ([`number_locale`]). Returned as a BCP 47 tag.
pub(crate) fn locale_for(language: Language, system: Option<&str>) -> String {
    match system {
        Some(system) if Language::from_preference(system.split('@').next().unwrap_or("")) == Some(language) => bcp47(system),
        _ => number_locale(language).to_owned(),
    }
}

/// A macOS locale identifier as a BCP 47 tag: `de_CH` → `de-CH`, `ar@numbers=arab` →
/// `ar-u-nu-arab`, `en_US@rg=dezzzz` → `en-DE` (the region override decides the region).
fn bcp47(identifier: &str) -> String {
    let (main, keywords) = identifier.split_once('@').unwrap_or((identifier, ""));
    let mut parts: Vec<String> = main.split(['_', '-']).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    let mut numbers = None;
    for keyword in keywords.split(';') {
        match keyword.split_once('=') {
            Some(("numbers", n)) if !n.is_empty() => numbers = Some(n.to_ascii_lowercase()),
            Some(("rg", r)) if r.len() >= 2 && r[..2].chars().all(|c| c.is_ascii_alphabetic()) => {
                let region = r[..2].to_ascii_uppercase();
                // The region is a later subtag (the first is the language): two letters or three digits.
                match parts.iter().skip(1).position(|p| p.len() == 2 || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))) {
                    Some(i) => parts[i + 1] = region,
                    None => parts.push(region),
                }
            }
            _ => {}
        }
    }
    let mut tag = parts.join("-");
    if let Some(n) = numbers {
        tag.push_str("-u-nu-");
        tag.push_str(&n);
    }
    tag
}

pub(crate) fn write(value: &Arg<'_>, formats: &LocaleFormats) -> String {
    match value {
        Arg::Text(s) => s.to_string(),
        Arg::Int(n) => formats.integer(*n),
        Arg::Float(n) => formats.decimal(*n, 2),
    }
}

/// Fills `{name}` placeholders of `template` from `args`.
pub(crate) fn fill(template: &str, args: &[(&str, Arg<'_>)], formats: &LocaleFormats) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_owned();
    }
    let mut out = template.to_owned();
    for (name, value) in args {
        let needle = format!("{{{name}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, &write(value, formats));
        }
    }
    out
}
