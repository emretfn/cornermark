//! What's New (Swift `WhatsNewWindowController`): a 480 pt wide window, resizable in height only,
//! listing each release up to the running one, newest first: "Version x.y.z" with an Installed
//! badge on the running one, the date it was published, then its notes by section. It reads the
//! notes from GitHub each time it opens, so correcting a note there fixes the app. A failed or
//! empty answer shows one line and a button to the releases page.

use std::sync::Arc;

use cornermark_core::update::{ReleaseEntry, WhatsNewContent};
use cornermark_design::look::{ButtonVariant, Tone};
use cornermark_design::{Badge, Button, Role, Separator, Theme, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{App, AppHandle, AppSpec, Cx, El, ScrollSpec, Tx, col, el, row, text};

use crate::language;
use crate::updates::{UpdateService, display_title};

/// The window's key: headless tools reach it with `--window whats-new`.
pub const KEY: &str = "whats-new";
pub const WIDTH: f32 = 480.0;
pub const HEIGHT: f32 = 560.0;
pub const MIN_HEIGHT: f32 = 280.0;
pub const SCROLL_KEY: &str = "whatsnew.scroll";
pub const OPEN_RELEASES_KEY: &str = "whatsnew.openReleases";
/// Where the failure's button goes.
pub const RELEASES_PAGE: &str = "https://github.com/emretfn/cornermark/releases";

pub fn empty_version_note() -> String {
    tr("Small fixes and improvements.")
}

pub fn failure_note() -> String {
    tr("Cornermark could not load the release notes.")
}

pub fn title() -> String {
    tr("What's New")
}

/// The window's state.
pub struct WhatsNewWindow {
    pub content: WhatsNewContent,
    pub service: Arc<dyn UpdateService>,
    /// How many times the notes were asked for.
    pub fetches: u64,
    /// A newer load replaces an older one still under way.
    generation: u64,
    handle: Option<AppHandle<WhatsNewWindow>>,
    /// [`cornermark_l10n::revision`] the view last saw.
    pub language_revision: u64,
}

impl WhatsNewWindow {
    pub fn new(service: Arc<dyn UpdateService>) -> WhatsNewWindow {
        WhatsNewWindow {
            content: WhatsNewContent::Loading,
            service,
            fetches: 0,
            generation: 0,
            handle: None,
            language_revision: cornermark_l10n::revision(),
        }
    }

    /// Shows the loading state and fetches the history again, off the UI thread.
    pub fn reload(&mut self) {
        self.content = WhatsNewContent::Loading;
        self.generation += 1;
        self.fetches += 1;
        let (generation, service) = (self.generation, Arc::clone(&self.service));
        let load = move || {
            let history = service.release_history().unwrap_or_else(|e| {
                crate::log::error(&format!("release notes failed: {e:?}"));
                Vec::new()
            });
            WhatsNewContent::new(history, service.current_version())
        };
        match self.handle.clone() {
            Some(handle) => {
                std::thread::spawn(move || {
                    let content = load();
                    handle.update(move |s, _| {
                        if s.generation == generation {
                            s.content = content;
                        }
                    });
                });
            }
            None => self.content = load(),
        }
    }
}

thread_local! {
    /// What the next window made on this thread reads from ([`AppSpec`] takes a plain `fn`).
    static SERVICE: std::cell::RefCell<Option<Arc<dyn UpdateService>>> = const { std::cell::RefCell::new(None) };
}

fn init() -> WhatsNewWindow {
    let service = SERVICE.with(|s| s.borrow().clone()).unwrap_or_else(|| Arc::new(crate::updates::NoUpdates));
    WhatsNewWindow::new(service)
}

/// The window as an app of its own (headless tests, `--window whats-new`), reading from `service`.
pub fn app(service: Arc<dyn UpdateService>) -> App<WhatsNewWindow> {
    cornermark_design::register_fonts();
    SERVICE.with(|s| *s.borrow_mut() = Some(service));
    // Only the height follows the user (Swift's content max width is the width).
    let mut options = rune::WindowOptions::default();
    options.max_size = Some((WIDTH, f32::MAX));
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        min_size: Some((WIDTH, MIN_HEIGHT)),
        ..AppSpec::new("What's New", (WIDTH, HEIGHT), init, view)
    })
    .window_options(options);
    let handle = app.handle();
    app.handle().update(move |s, tx| {
        s.handle = Some(handle);
        tx.set_title(title());
    });
    follow_language(&app.handle());
    app
}

/// The window for the running app: created hidden, opened from the menu panel or a link.
pub fn spec(service: Arc<dyn UpdateService>) -> rune::WindowSpec<WhatsNewWindow> {
    rune::WindowSpec::from_app(KEY, app(service).windowless())
}

/// Draws the window again in the new language, where the reader had scrolled to. The notes are
/// the release's own text and stay as published.
pub fn follow_language(handle: &AppHandle<WhatsNewWindow>) {
    let handle = handle.clone();
    cornermark_l10n::on_change(move |_| {
        let revision = cornermark_l10n::revision();
        handle.update(move |s, tx| {
            s.language_revision = revision;
            tx.set_title(title());
        });
    })
    .forever();
}

fn view(s: &WhatsNewWindow, cx: &mut Cx<WhatsNewWindow>) -> El {
    let t = Theme::from_cx(cx);
    let inner = WIDTH - 2.0 * space::S24;
    let mut column = col().w_full().pt(space::S24).pb(space::S24).pl(space::S24).pr(space::S24).gap(space::S24);
    match &s.content {
        WhatsNewContent::Loading => {
            column = column.child(
                text(tr("Loading release notes\u{2026}")).font(type_::BODY).color(t.c(Role::TextSecondary)).wrap().key("whatsnew.loading"),
            );
        }
        WhatsNewContent::Failed => {
            column = column.child(
                col()
                    .gap(space::S12)
                    .child(text(failure_note()).font(type_::BODY).color(t.c(Role::TextPrimary)).wrap().w(inner).key("whatsnew.failure"))
                    .child(
                        Button::new(tr("Open Releases Page")).variant(ButtonVariant::Secondary).build(t).key(OPEN_RELEASES_KEY).on_press(
                            |_: &mut WhatsNewWindow, tx: &mut Tx| {
                                if let Err(e) = tx.open_url(RELEASES_PAGE) {
                                    crate::log::error(&format!("could not open the releases page: {e:?}"));
                                }
                            },
                        ),
                    ),
            );
        }
        WhatsNewContent::Loaded(entries) => {
            let running = s.service.current_version();
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    column = column.child(Separator::horizontal().build(t));
                }
                column = column.child(version_view(entry, Some(entry.version) == running, t));
            }
        }
    }
    col()
        .key("whatsnew.window")
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(col().key(SCROLL_KEY).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(column))
}

/// One release: its heading (with the Installed badge on the running version), its date, then
/// each section's title and bullets, spaced as Swift's stack is.
fn version_view(entry: &ReleaseEntry, installed: bool, t: Theme) -> El {
    let v = entry.version.to_string();
    let mut header = row().center_y().gap(space::S8).child(
        text(tr_args("Version {version}", &[("version", v.as_str().into())]))
            .font(type_::HEADING)
            .color(t.c(Role::TextPrimary))
            .key(format!("whatsnew.version.{v}")),
    );
    if installed {
        header = header.child(Badge::new(tr("Installed"), "checkmark.circle", Tone::Neutral).build(t).key("whatsnew.installed"));
    }
    let mut stack = col().w_full().child(header);
    if let Some(at) = entry.published_at {
        let date = cornermark_platform::long_date(at, cornermark_l10n::current().locale_tag(), false);
        stack = stack
            .child(el().h(space::S2))
            .child(text(date).font(type_::CAPTION).color(t.c(Role::TextSecondary)).key(format!("whatsnew.date.{v}")));
    }
    stack = stack.child(el().h(space::S12));
    let sections = &entry.notes.sections;
    if sections.is_empty() {
        stack = stack
            .child(text(empty_version_note()).font(type_::BODY).color(t.c(Role::TextPrimary)).wrap().key(format!("whatsnew.empty.{v}")));
    }
    for (index, section) in sections.iter().enumerate() {
        if !section.title.is_empty() {
            stack = stack
                .child(text(display_title(&section.title)).font(type_::CAPTION_STRONG).color(t.c(Role::TextSecondary)))
                .child(el().h(space::S6));
        }
        for (i, item) in section.items.iter().enumerate() {
            stack = stack.child(bullet_row(item, t));
            let last = i == section.items.len() - 1;
            if !(last && index == sections.len() - 1) {
                stack = stack.child(el().h(if last { space::S12 } else { space::S4 }));
            }
        }
    }
    stack
}

fn bullet_row(item: &str, t: Theme) -> El {
    row()
        .w_full()
        .gap(space::S8)
        .child(text("\u{2022}").font(type_::BODY).color(t.c(Role::TextSecondary)).a11y_hidden())
        .child(text(item.to_owned()).font(type_::BODY).color(t.c(Role::TextPrimary)).wrap().grow(1.0).min_w(0.0))
}

/// The window in the running app.
pub mod live {
    use std::sync::{Arc, OnceLock};

    use rune::{App, AppHandle, WindowHandle};

    use super::WhatsNewWindow;
    use crate::updates::UpdateService;

    static WINDOW: OnceLock<(AppHandle<WhatsNewWindow>, WindowHandle)> = OnceLock::new();

    /// Adds the window to `app`, hidden until opened. Nothing is fetched until it opens.
    pub(crate) fn install<S: 'static>(app: &mut App<S>, service: Arc<dyn UpdateService>) {
        WINDOW.set(app.window(super::spec(service))).ok();
    }

    /// Opens the window in front, loading, and fetches the notes again (Swift `showWhatsNew`).
    /// False when the app has no such window (headless runs).
    pub fn open() -> bool {
        let Some((app, _)) = WINDOW.get() else { return false };
        app.update(|s, _| s.reload());
        app.open();
        true
    }
}
