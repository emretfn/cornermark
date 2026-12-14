//! Installing an update after the first Rust release (spec #64, M3).
//!
//! The first Rust release reaches Swift users through the Swift updater (`Cornermark.dmg`, same
//! certificate; see `rust/scripts/check-swift-update.sh`). From then on Cornermark updates itself
//! with cargo-packager-updater on macOS and Windows: each release uploads `latest.json` and the
//! update assets, each signed with the maintainer's minisign key (CI secret); the app carries the
//! public key and refuses anything it does not verify.
//!
//! - [`install`]: the app's side ([`Installer`]: stage, install, relaunch).
//! - [`manifest`]: the release side (signatures and `latest.json`), used by the
//!   `cornermark-update-manifest` tool in CI.

pub mod install;
pub mod manifest;

pub use cargo_packager_updater::semver::Version;
pub use install::{CodeSignature, Codesign, InstallError, Installer, Staged};
