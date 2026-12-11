//! Windows: every launch, including a `cornermark-dev://` link, starts a new process. The first
//! one claims a named pipe (Rune's `single_instance`); later ones hand it their links and exit.

pub fn claim_instance(app_id: &str) -> bool {
    // The taskbar, tray and login item group the app under its id, not the executable's name.
    rune::set_app_id(app_id);
    rune::single_instance(app_id)
}
