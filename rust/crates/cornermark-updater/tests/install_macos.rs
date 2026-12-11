//! cargo-packager-updater installs a test update on macOS, with the Swift updater's guarantees:
//! a fake release on 127.0.0.1 (manifest and `Cornermark.app.tar.gz`, signed with a key the test
//! generates) updates a fake `Cornermark.app` in a scratch folder. No real app is touched.
#![cfg(target_os = "macos")]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use cornermark_updater::manifest::{GeneratedKey, MAC_ASSET, SignedAsset, SigningKey, manifest_json};
use cornermark_updater::{CodeSignature, Codesign, InstallError, Installer, Version};

const REQUIREMENT: &str = "identifier \"local.emretufan.cornermark\" and certificate leaf = H\"0123\"";

/// Code signatures as the test says: the running app's requirement, and whether the update meets it.
struct FakeSignature {
    running: Option<&'static str>,
    accepts: bool,
}

impl CodeSignature for FakeSignature {
    fn requirement(&self, _: &Path) -> Option<String> {
        self.running.map(str::to_owned)
    }
    fn satisfies(&self, _: &Path, requirement: &str) -> bool {
        self.accepts && requirement == REQUIREMENT
    }
}

/// A minimal `Cornermark.app` at `version`, its executable saying `marker`.
fn bundle(folder: &Path, version: &str, marker: &str) -> PathBuf {
    let app = folder.join("Cornermark.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>local.emretufan.cornermark</string><key>CFBundleExecutable</key><string>Cornermark</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    let exe = app.join("Contents/MacOS/Cornermark");
    std::fs::write(&exe, format!("#!/bin/sh\necho {marker}\n")).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    app
}

fn marker(app: &Path) -> String {
    std::fs::read_to_string(app.join("Contents/MacOS/Cornermark")).unwrap()
}

/// `Cornermark.app.tar.gz` as the release job makes it (`tar -czf … -C <dir> Cornermark.app`,
/// without AppleDouble files).
fn tarball(app: &Path) -> Vec<u8> {
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join(MAC_ASSET);
    let status = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&file)
        .arg("-C")
        .arg(app.parent().unwrap())
        .arg("Cornermark.app")
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::read(file).unwrap()
}

struct Release {
    server: common::Server,
    _payload: tempfile::TempDir,
}

/// Serves `latest.json` announcing `manifest_version`, and the tarball of an app at `app_version`,
/// signed by `key`.
fn release(manifest_version: &str, app_version: &str, key: &GeneratedKey) -> Release {
    let payload = tempfile::tempdir().unwrap();
    let data = tarball(&bundle(payload.path(), app_version, "new"));
    let server = common::Server::start();
    let signature = SigningKey::new(&key.secret, &key.password).unwrap().sign(&data, MAC_ASSET).unwrap();
    let manifest = manifest_json(
        manifest_version,
        "notes",
        Some("2026-12-12T10:00:00Z"),
        &server.url("/download"),
        &[SignedAsset { file_name: MAC_ASSET.into(), signature }],
    )
    .unwrap();
    server.serve("/latest.json", manifest);
    server.serve(&format!("/download/{MAC_ASSET}"), data);
    Release { server, _payload: payload }
}

struct Mac {
    folder: tempfile::TempDir,
    app: PathBuf,
}

/// The running app: 0.6.0 in a scratch "Applications" folder.
fn running() -> Mac {
    let folder = tempfile::tempdir().unwrap();
    let app = bundle(folder.path(), "0.6.0", "old");
    Mac { folder, app }
}

fn installer(mac: &Mac, signature: FakeSignature) -> Installer {
    Installer {
        app: mac.app.clone(),
        current: Version::new(0, 6, 0),
        pubkey: common::key().public.clone(),
        user_agent: "Cornermark/0.6.0".into(),
        signature: Arc::new(signature),
        timeout: Duration::from_secs(30),
    }
}

fn genuine() -> FakeSignature {
    FakeSignature { running: Some(REQUIREMENT), accepts: true }
}

fn v070() -> Version {
    Version::new(0, 7, 0)
}

/// What the folder holds: only the app, no staging leftovers.
fn entries(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_signed_update_is_staged_beside_the_app_then_swapped_in() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::key());
    let installer = installer(&mac, genuine());

    let staged = installer.stage(&r.server.url("/latest.json"), &v070()).expect("staged");
    assert_eq!(marker(&mac.app), "#!/bin/sh\necho old\n", "staging leaves the running app alone");
    let unpacked = staged.app().unwrap();
    assert_eq!(unpacked.parent().unwrap().parent().unwrap(), mac.folder.path(), "staged on the app's own volume");
    assert_eq!(marker(&unpacked), "#!/bin/sh\necho new\n");
    assert_eq!(r.server.requests(), ["/latest.json", "/download/Cornermark.app.tar.gz"]);

    installer.install(staged).expect("installed");
    assert_eq!(marker(&mac.app), "#!/bin/sh\necho new\n");
    let mode = std::fs::metadata(mac.app.join("Contents/MacOS/Cornermark")).unwrap().permissions().mode();
    assert!(mode & 0o111 != 0, "the executable stays executable");
    assert_eq!(entries(mac.folder.path()), ["Cornermark.app"], "the old app and the staging folder are gone");
}

#[test]
fn a_download_signed_by_another_key_is_refused() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::other_key());
    let err = installer(&mac, genuine()).stage(&r.server.url("/latest.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::SignatureMismatch));
    assert_eq!(marker(&mac.app), "#!/bin/sh\necho old\n");
    assert_eq!(entries(mac.folder.path()), ["Cornermark.app"], "nothing left behind");
}

#[test]
fn an_app_signed_by_another_certificate_is_refused() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::key());
    let err =
        installer(&mac, FakeSignature { running: Some(REQUIREMENT), accepts: false }).stage(&r.server.url("/latest.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::SignatureMismatch));
    assert_eq!(marker(&mac.app), "#!/bin/sh\necho old\n");
    assert_eq!(entries(mac.folder.path()), ["Cornermark.app"]);
}

#[test]
fn the_manifest_must_offer_the_announced_version() {
    let mac = running();
    let r = release("0.8.0", "0.8.0", common::key());
    let err = installer(&mac, genuine()).stage(&r.server.url("/latest.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::VersionMismatch));
    assert_eq!(r.server.requests(), ["/latest.json"], "nothing downloaded");
}

#[test]
fn the_unpacked_app_must_be_the_announced_version() {
    let mac = running();
    let r = release("0.7.0", "0.6.5", common::key());
    let err = installer(&mac, genuine()).stage(&r.server.url("/latest.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::VersionMismatch));
    assert_eq!(marker(&mac.app), "#!/bin/sh\necho old\n");
    assert_eq!(entries(mac.folder.path()), ["Cornermark.app"]);
}

#[test]
fn an_ad_hoc_app_or_one_without_the_update_key_cannot_update_itself() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::key());
    let err = installer(&mac, FakeSignature { running: None, accepts: true }).stage(&r.server.url("/latest.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::SelfNotReleaseSigned));
    let mut no_key = installer(&mac, genuine());
    no_key.pubkey = String::new();
    assert_eq!(no_key.stage(&r.server.url("/latest.json"), &v070()).err(), Some(InstallError::SelfNotReleaseSigned));
    assert!(r.server.requests().is_empty(), "neither asks for the release");
}

#[test]
fn a_release_without_the_manifest_has_no_download_yet() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::key());
    let err = installer(&mac, genuine()).stage(&r.server.url("/missing.json"), &v070()).err();
    assert_eq!(err, Some(InstallError::NoDownload));
}

#[test]
fn an_app_in_a_folder_it_cannot_write_to_says_so() {
    let mac = running();
    let r = release("0.7.0", "0.7.0", common::key());
    std::fs::set_permissions(mac.folder.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let err = installer(&mac, genuine()).stage(&r.server.url("/latest.json"), &v070()).err();
    std::fs::set_permissions(mac.folder.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(err, Some(InstallError::CannotReplace(mac.app.clone())));
    assert!(r.server.requests().is_empty());
}

#[test]
fn codesign_finds_no_release_requirement_on_an_unsigned_or_ad_hoc_app() {
    let mac = running();
    assert_eq!(Codesign.requirement(&mac.app), None, "unsigned");
    let status = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--timestamp=none"]).arg(&mac.app).output().unwrap();
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    assert!(Command::new("/usr/bin/codesign").arg("--verify").arg(&mac.app).status().unwrap().success());
    assert_eq!(Codesign.requirement(&mac.app), None, "ad-hoc");
    assert!(!Codesign.satisfies(&mac.app, REQUIREMENT), "an ad-hoc app meets no certificate requirement");
}
