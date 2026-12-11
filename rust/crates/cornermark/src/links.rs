//! Links the system opens with the app (`cornermark-dev://capture-area`).

use crate::{Shell, identity};

/// Whether `link` is on `scheme` (case-insensitive, as schemes are).
pub(crate) fn is_ours(link: &str, scheme: &str) -> bool {
    link.split_once("://").is_some_and(|(s, _)| s.eq_ignore_ascii_case(scheme))
}

/// `App::on_open_url`: keeps a link on the app's own scheme, drops any other.
pub(crate) fn on_open_url(s: &mut Shell, link: &str, _: &mut rune::Tx) {
    if !is_ours(link, identity::current().url_scheme) {
        return;
    }
    log(link);
    s.last_link = Some(link.to_owned());
}

/// The dev build appends each link to the file `CORNERMARK_LINK_LOG` names, so a script can
/// check that a link reached a running bundle (`rust/scripts/check-link.sh`).
fn log(link: &str) {
    if identity::current() != identity::DEV {
        return;
    }
    let Some(path) = std::env::var_os("CORNERMARK_LINK_LOG") else { return };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{link}");
    }
}
