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
