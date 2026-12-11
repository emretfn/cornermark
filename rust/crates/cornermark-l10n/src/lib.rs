//! Cornermark's localization runtime (spec #64, L10n): the Swift app's model, ported.
//!
//! - English keys: `tr("Save folder")`; the catalogs are keyed by the English string.
//! - Named `{placeholders}`, filled with locale-formatted numbers.
//! - `tr_plural` with CLDR plural rules (the Swift app's hand-written ones).
//! - The 40 `Localization/<code>.json` catalogs at the repository root, shared with the Swift app
//!   and embedded as they are.

mod language;
mod plural;

pub use language::Language;
pub use plural::PluralCategory;
mod catalog;
mod format;
mod localizer;

pub use catalog::{Catalog, CatalogEntry, CatalogError, embedded_json};
pub use format::Arg;
pub use localizer::{CONTEXT_SEPARATOR, Localizer, Pseudo, english_text};
mod current;

pub use current::{
    LocalizedText, Subscription, current, is_right_to_left, language, on_change, revision, set_language, set_language_in,
    set_pseudo_language, tr, tr_args, tr_ctx, tr_ctx_args, tr_key, tr_key_ctx, tr_plural, tr_plural_args,
};
