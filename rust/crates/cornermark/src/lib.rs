//! Cornermark, the Rust port (spec #64): the menu bar and tray app.
//!
//! [`app`] builds the Rune app (used as is by headless tests); [`run`] adds what only a real
//! launch has (the single-instance claim, the tray icon) and runs it.

pub mod actions;
pub mod identity;
pub mod language;
mod links;
pub mod menu;
pub mod tray;
mod view;

use std::sync::{Arc, Weak};

use rune::{App, AppSpec, Tray};

/// The app's state.
#[derive(Debug, Default)]
pub struct Shell {
    /// The last link on the app's scheme the system opened with it. URL actions dispatch from
    /// here in milestone 2; until then the app only records it.
    pub last_link: Option<String>,
    /// [`cornermark_l10n::revision`] the view last saw; a language change bumps it, which
    /// re-renders the window in place.
    pub language_revision: u64,
    /// Whether the window lays out right to left (Arabic, Hebrew, Persian).
    pub right_to_left: bool,
}

/// The app as Rune runs it: windowless (it lives in the menu bar or tray), receiving links.
pub fn app() -> App<Shell> {
    let id = identity::current();
    let app = App::new(AppSpec::new(id.name, view::SIZE, shell, view::view)).windowless().on_open_url(links::on_open_url);
    language::follow(app.handle());
    app
}

fn shell() -> Shell {
    Shell { language_revision: cornermark_l10n::revision(), right_to_left: cornermark_l10n::is_right_to_left(), ..Shell::default() }
}

/// Runs the real app until it quits from its menu.
pub fn run() {
    let id = identity::current();
    if !cornermark_platform::claim_instance(id.bundle_id, &[id.url_scheme]) {
        return;
    }
    language::set_at_launch();
    language::apply_to_rune(&cornermark_l10n::current());
    let app = app();
    let handle = app.handle();
    let tray = match Tray::new(tray::spec(id), move |event| {
        if tray::wants_quit(&event) {
            handle.quit();
        }
    }) {
        Ok(t) => Some(Arc::new(t)),
        Err(e) => {
            eprintln!("cornermark: menu bar item unavailable: {e:?}");
            None
        }
    };
    // The menu's labels follow a language change at once, even while it is closed.
    let live = tray.as_ref().map(Arc::downgrade);
    let menu_language = cornermark_l10n::on_change(move |_| {
        if let Some(t) = live.as_ref().and_then(Weak::upgrade) {
            t.set_menu(tray::menu());
        }
    });
    app.run();
    drop(menu_language);
    drop(tray);
}
