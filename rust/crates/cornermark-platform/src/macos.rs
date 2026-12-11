//! macOS: Launch Services keeps one process per bundle and delivers `cornermark-dev://` links
//! to it (`App::on_open_url`), so there is nothing to claim for a bundled app. A bare
//! `target/debug` binary claims a per-user socket through Rune, so links still reach it.

pub fn claim_instance(app_id: &str) -> bool {
    rune::single_instance(app_id)
}

pub fn system_locale() -> Option<String> {
    Some(objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string())
}
