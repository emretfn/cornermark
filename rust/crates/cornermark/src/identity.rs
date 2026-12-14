//! Which build this is. The release and dev builds keep the Swift app's identities
//! (scripts/build-app.sh), because macOS ties permissions and the link scheme to them.

/// A build's name, bundle identifier and URL scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// What people see: the menu bar tooltip, the bundle name.
    pub name: &'static str,
    /// The bundle identifier on macOS; the app id (single instance, AppUserModelID) on Windows.
    pub bundle_id: &'static str,
    /// The scheme of the app's links (`cornermark-dev://settings`).
    pub url_scheme: &'static str,
}

/// The development build: runs beside an installed release with its own identity and data.
pub const DEV: Identity = Identity { name: "Cornermark Dev", bundle_id: "local.emretufan.cornermark.dev", url_scheme: "cornermark-dev" };

/// The release build.
pub const RELEASE: Identity = Identity { name: "Cornermark", bundle_id: "local.emretufan.cornermark", url_scheme: "cornermark" };

/// This build: the release identity only when compiled with `CORNERMARK_RELEASE` set (the
/// release bundle script sets it); every other build is the dev build.
pub const fn current() -> Identity {
    if option_env!("CORNERMARK_RELEASE").is_some() { RELEASE } else { DEV }
}
