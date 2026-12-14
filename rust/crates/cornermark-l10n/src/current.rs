//! The interface language for the whole process, and the `tr` family that reads it.
//!
//! It starts as English, so code that never chooses one (tests, tools) reads English whatever the
//! system language is. The app picks the language at launch and on every settings change with
//! [`set_language`]; every window listens through [`on_change`] and re-renders in place.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::localizer::CONTEXT_SEPARATOR;
use crate::{Arg, Language, Localizer};

fn state() -> &'static RwLock<Arc<Localizer>> {
    static STATE: OnceLock<RwLock<Arc<Localizer>>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(Arc::new(Localizer::new(Language::En))))
}

static REVISION: AtomicU64 = AtomicU64::new(0);

type Listener = Arc<dyn Fn(&Localizer) + Send + Sync>;

fn listeners() -> &'static Mutex<Vec<(u64, Listener)>> {
    static LISTENERS: OnceLock<Mutex<Vec<(u64, Listener)>>> = OnceLock::new();
    LISTENERS.get_or_init(|| Mutex::new(Vec::new()))
}

/// The current lookups. Cheap: an `Arc` clone.
pub fn current() -> Arc<Localizer> {
    state().read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The current interface language.
pub fn language() -> Language {
    current().language()
}

/// Whether the current language reads right to left (Arabic, Hebrew, Persian).
pub fn is_right_to_left() -> bool {
    current().is_right_to_left()
}

/// Goes up by one on every language change. A view that caches text can compare it.
pub fn revision() -> u64 {
    REVISION.load(Ordering::SeqCst)
}

/// Switches the interface language, numbers in the language's default locale (tests, tools).
/// The app uses [`set_language_in`]. Returns false, and tells no one, when nothing changes;
/// otherwise every [`on_change`] listener has run by the time it returns.
pub fn set_language(language: Language) -> bool {
    replace(Localizer::new(language))
}

/// Switches the interface language on a system whose locale is `system_locale` (macOS
/// `NSLocale.current` identifier such as `de_CH`, or a Windows locale name such as `de-CH`):
/// when the system already runs in `language`, numbers keep its region settings, as the Swift app
/// does. A change of locale alone counts as a change. Returns false when nothing changes.
pub fn set_language_in(language: Language, system_locale: &str) -> bool {
    replace(Localizer::with_system_locale(language, system_locale))
}

fn replace(next: Localizer) -> bool {
    {
        let mut s = state().write().unwrap_or_else(|e| e.into_inner());
        if s.language() == next.language() && s.locale_tag() == next.locale_tag() && !s.is_pseudo() {
            return false;
        }
        *s = Arc::new(next);
    }
    notify();
    true
}

/// For checks: switches to `language`'s direction and numbers but renders every string,
/// translated or not, through `transform`, so a hard-coded string stands out. Always notifies.
/// [`set_language`] switches back.
pub fn set_pseudo_language(language: Language, transform: impl Fn(&str) -> String + Send + Sync + 'static) {
    *state().write().unwrap_or_else(|e| e.into_inner()) = Arc::new(Localizer::pseudo(language, transform));
    notify();
}

fn notify() {
    REVISION.fetch_add(1, Ordering::SeqCst);
    let now = current();
    let snapshot: Vec<Listener> = listeners().lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, l)| l.clone()).collect();
    for listener in snapshot {
        listener(&now);
    }
}

/// Keeps a listener registered; dropping it unregisters.
#[must_use = "dropping the subscription unregisters the listener"]
#[derive(Debug)]
pub struct Subscription(u64);

impl Drop for Subscription {
    fn drop(&mut self) {
        listeners().lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, _)| *id != self.0);
    }
}

impl Subscription {
    /// Keeps the listener for the life of the process.
    pub fn forever(self) {
        std::mem::forget(self);
    }
}

/// Calls `listener` on the thread that changed the language, after each change. Windows use it
/// to wake their views (`handle.update`), which then rebuild with the new strings.
pub fn on_change(listener: impl Fn(&Localizer) + Send + Sync + 'static) -> Subscription {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    listeners().lock().unwrap_or_else(|e| e.into_inner()).push((id, Arc::new(listener)));
    Subscription(id)
}

/// The interface string for `english` in the current language. `english` must be a string
/// literal so the L10n check can find it.
pub fn tr(english: &str) -> String {
    current().tr(english, &[])
}

/// [`tr`] with values for its `{placeholders}`: `tr_args("Version {version}.", &[("version", v.into())])`.
pub fn tr_args(english: &str, args: &[(&str, Arg<'_>)]) -> String {
    current().tr(english, args)
}

/// For an English string with more than one sense, such as "Capture" as a button and as a
/// settings pane: `context` names this sense. Both must be string literals.
pub fn tr_ctx(english: &str, context: &str) -> String {
    current().tr(&context_key(english, context), &[])
}

/// [`tr_ctx`] with placeholder values.
pub fn tr_ctx_args(english: &str, context: &str, args: &[(&str, Arg<'_>)]) -> String {
    current().tr(&context_key(english, context), args)
}

/// A counted string. `one` and `other` are the English forms (string literals); `{count}` is
/// written in the current language's digits.
pub fn tr_plural(one: &str, other: &str, count: i64) -> String {
    current().tr_plural(one, other, count, &[])
}

/// [`tr_plural`] with values for its other placeholders.
pub fn tr_plural_args(one: &str, other: &str, count: i64, args: &[(&str, Arg<'_>)]) -> String {
    current().tr_plural(one, other, count, args)
}

fn context_key(english: &str, context: &str) -> String {
    format!("{english}{CONTEXT_SEPARATOR}{context}")
}

/// A string to translate later, for tables built once and read after the language may change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalizedText {
    key: String,
}

impl LocalizedText {
    /// The catalog key (English, with `##context` if it has one). Stable; never shown.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The text in the current language.
    pub fn text(&self) -> String {
        current().tr(&self.key, &[])
    }
}

/// Marks `english` (a string literal) for translation without translating it yet.
pub fn tr_key(english: &str) -> LocalizedText {
    LocalizedText { key: english.to_owned() }
}

/// [`tr_key`] for one sense of an English string with several; see [`tr_ctx`].
pub fn tr_key_ctx(english: &str, context: &str) -> LocalizedText {
    LocalizedText { key: context_key(english, context) }
}
