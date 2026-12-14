//! Where the app keeps and puts things, in one place: the isolated root a scripted instance
//! runs in, the home folder, the app's data folder and the default save folder.
//!
//! Isolation (Swift `AppEnvironment.isolated`) follows the build's identity, not the compiler
//! profile: the Dev build honours [`ISOLATED_ROOT`] whether it was compiled for debugging or in
//! release (the dev bundle is built `--release`), so a verify-style run never touches the
//! developer's data. The release identity ignores it.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::identity::{self, Identity};

/// The environment variable the verification skill sets so a scripted instance shares nothing
/// with the developer's (Swift `AppEnvironment.isolatedRoot`).
pub const ISOLATED_ROOT: &str = "CORNERMARK_ISOLATED_ROOT";

/// The isolated root `id` runs in when the environment gives `value` for [`ISOLATED_ROOT`]:
/// only the Dev identity has one.
pub fn isolated_root_in(id: Identity, value: Option<OsString>) -> Option<PathBuf> {
    if id != identity::DEV {
        return None;
    }
    value.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// This instance's isolated root, if it runs isolated.
pub fn isolated_root() -> Option<PathBuf> {
    isolated_root_in(identity::current(), std::env::var_os(ISOLATED_ROOT))
}

/// Whether this instance runs isolated (synthetic sources, private clipboard, no prompts).
pub fn is_isolated() -> bool {
    isolated_root().is_some()
}

/// The user's home folder (empty when the system does not say).
pub fn home() -> PathBuf {
    cornermark_platform::home_folder().unwrap_or_default()
}

/// Where `id` keeps its settings and History: `<app data>/<name>`.
pub fn data_folder(id: Identity) -> Option<PathBuf> {
    cornermark_platform::app_data_folder().map(|d| d.join(id.name))
}

/// Where captures and recordings go when the settings name no folder: the Desktop the file
/// manager shows, or `<root>/saved` in an isolated instance.
pub fn default_save_folder() -> PathBuf {
    match isolated_root() {
        Some(root) => root.join("saved"),
        None => cornermark_platform::desktop_folder().unwrap_or_else(|| home().join("Desktop")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_dev_build_runs_isolated() {
        let root = Some(OsString::from("/tmp/run"));
        assert_eq!(isolated_root_in(identity::DEV, root.clone()), Some(PathBuf::from("/tmp/run")));
        assert_eq!(isolated_root_in(identity::RELEASE, root), None, "a release build ignores the variable");
        assert_eq!(isolated_root_in(identity::DEV, None), None);
        assert_eq!(isolated_root_in(identity::DEV, Some(OsString::new())), None);
    }
}
