//! Links the system opens with the app (`cornermark-dev://capture-area`): parsed
//! ([`crate::url_action`]) and run ([`crate::dispatch`]), as Swift `AppCoordinator.handle(url:)`.

use crate::dispatch::{self, Outcome};
use crate::{Shell, identity, url_action};

/// Whether `link` is on `scheme` (case-insensitive, as schemes are).
pub(crate) fn is_ours(link: &str, scheme: &str) -> bool {
    link.split_once("://").is_some_and(|(s, _)| s.eq_ignore_ascii_case(scheme))
}

/// `App::on_open_url`: runs a link on the app's own scheme; anything it cannot run is logged
/// and ignored, as in Swift.
pub(crate) fn on_open_url(s: &mut Shell, link: &str, _: &mut rune::Tx) {
    let scheme = identity::current().url_scheme;
    if is_ours(link, scheme) {
        log_to_file(link);
        s.last_link = Some(link.to_owned());
    }
    // Swift DEBUG: `debug/…` links drive the Settings window for scripted checks.
    if cfg!(debug_assertions)
        && is_ours(link, scheme)
        && let Some((name, query)) = url_action::debug_link(link)
    {
        if !crate::settings::live::debug(&name, &query, log) {
            log(&format!("ignored URL {link}: unknown debug link"));
        }
        return;
    }
    let report = match url_action::parse(link, scheme, s.timer_seconds()) {
        Ok(action) => match dispatch::perform(&action, &mut s.features) {
            Outcome::Done => {
                // Swift logs this line in debug builds only; the dev build is ours.
                if identity::current() == identity::DEV {
                    log(&format!("handled URL {link}"));
                }
                None
            }
            Outcome::Unavailable(feature) => {
                log_error(&format!("handled URL {link}: {} unavailable", feature.name()));
                Some(format!("Unavailable: {}", feature.name()))
            }
        },
        Err(error) => {
            log_error(&format!("ignored URL {link}: {error}"));
            // A foreign link leaves no trace in the state: only the log knows of it.
            is_ours(link, scheme).then(|| format!("Ignored: {error}"))
        }
    };
    if is_ours(link, scheme) {
        s.last_link_report = report;
    }
}

/// A log line about a link or an opened file ([`crate::log`]), also in the dev build's link log.
pub(crate) fn log(line: &str) {
    crate::log::notice(line);
    log_to_file(line);
}

/// [`log`] at Swift's error level (`ignored URL …`).
pub(crate) fn log_error(line: &str) {
    crate::log::error(line);
    log_to_file(line);
}

/// The dev build appends each link, and each log line about one, to the file
/// `CORNERMARK_LINK_LOG` names, so a script can check that a link reached a running bundle
/// (`rust/scripts/check-link.sh`).
fn log_to_file(line: &str) {
    if identity::current() != identity::DEV {
        return;
    }
    let Some(path) = std::env::var_os("CORNERMARK_LINK_LOG") else { return };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}
