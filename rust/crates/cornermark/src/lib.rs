//! Cornermark, the Rust port (spec #64): the menu bar and tray app.
//!
//! [`app`] builds the Rune app (used as is by headless tests); [`run`] adds what only a real
//! launch has (the single-instance claim, the tray icon) and runs it.

pub mod identity;
mod links;
pub mod tray;
mod view;

use rune::{App, AppSpec, Tray};

/// The app's state.
#[derive(Debug, Default)]
pub struct Shell {
    /// The last link on the app's scheme the system opened with it. URL actions dispatch from
    /// here in milestone 2; until then the app only records it.
    pub last_link: Option<String>,
}

/// The app as Rune runs it: windowless (it lives in the menu bar or tray), receiving links.
pub fn app() -> App<Shell> {
    let id = identity::current();
    App::new(AppSpec::new(id.name, view::SIZE, Shell::default, view::view)).windowless().on_open_url(links::on_open_url)
}

/// Runs the real app until it quits from its menu.
pub fn run() {
    let id = identity::current();
    if !cornermark_platform::claim_instance(id.bundle_id, &[id.url_scheme]) {
        return;
    }
    let app = app();
    let handle = app.handle();
    let tray = match Tray::new(tray::spec(id), move |event| {
        if tray::wants_quit(&event) {
            handle.quit();
        }
    }) {
        Ok(t) => Some(t),
        Err(e) => {
            eprintln!("cornermark: menu bar item unavailable: {e:?}");
            None
        }
    };
    app.run();
    drop(tray);
}
