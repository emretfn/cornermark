//! cargo-packager-updater installs a test update on Windows: a fake release on 127.0.0.1
//! (manifest and a setup program, signed with a key the test generates). cargo-packager-updater
//! starts the installer and ends its process, so a child process (this binary, running
//! `child_installs_the_update`) does the update. The "installer" is `cornermark-fake-setup`: it
//! writes the arguments it got to a scratch file and installs nothing.
#![cfg(windows)]

mod common;

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cornermark_updater::manifest::{GeneratedKey, SignedAsset, SigningKey, manifest_json};
use cornermark_updater::{Codesign, Installer, Version};

const SETUP_OUT: &str = "CORNERMARK_TEST_FAKE_SETUP_OUT";
const CHILD: &str = "CORNERMARK_TEST_CHILD_MANIFEST";
const PUBKEY: &str = "CORNERMARK_TEST_CHILD_PUBKEY";

fn asset() -> &'static str {
    if cfg!(target_arch = "aarch64") { "Cornermark-0.7.0-arm64-setup.exe" } else { "Cornermark-0.7.0-x64-setup.exe" }
}

/// The app's side, in the child. Does nothing in a normal test run.
#[test]
fn child_installs_the_update() {
    let Ok(manifest) = std::env::var(CHILD) else { return };
    let installer = Installer {
        app: std::env::current_exe().unwrap(),
        current: Version::new(0, 6, 0),
        pubkey: std::env::var(PUBKEY).unwrap(),
        user_agent: "Cornermark/0.6.0".into(),
        signature: Arc::new(Codesign),
        timeout: Duration::from_secs(60),
    };
    let staged = installer.stage(&manifest, &Version::new(0, 7, 0)).expect("staged");
    installer.install(staged).expect("installed");
    // cargo-packager-updater ends the process once the installer has started.
    std::process::exit(3);
}

fn release(signing: &GeneratedKey) -> (common::Server, Vec<u8>) {
    let setup = std::fs::read(env!("CARGO_BIN_EXE_cornermark-fake-setup")).unwrap();
    let server = common::Server::start();
    let signature = SigningKey::new(&signing.secret, &signing.password).unwrap().sign(&setup, asset()).unwrap();
    let manifest =
        manifest_json("0.7.0", "notes", None, &server.url("/download"), &[SignedAsset { file_name: asset().into(), signature }]).unwrap();
    server.serve("/latest.json", manifest);
    server.serve(&format!("/download/{}", asset()), setup.clone());
    (server, setup)
}

fn child(server: &common::Server, out: &PathBuf) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_installs_the_update", "--nocapture", "--test-threads=1"])
        .env(CHILD, server.url("/latest.json"))
        .env(PUBKEY, &common::key().public)
        .env(SETUP_OUT, out)
        .output()
        .unwrap()
}

#[test]
fn the_signed_installer_runs_silently_and_reopens_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("setup-args.txt");
    let (server, _) = release(common::key());
    let result = child(&server, &out);
    assert_eq!(
        result.status.code(),
        Some(0),
        "the updater ends the app once the installer runs: {}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert_eq!(server.requests(), ["/latest.json".to_owned(), format!("/download/{}", asset())]);

    let start = Instant::now();
    while !out.exists() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let args = std::fs::read_to_string(&out).expect("the installer ran");
    let args: Vec<&str> = args.lines().collect();
    assert_eq!(args, ["/S", "/R"], "silent, then reopen the app (cornermark.nsi)");
}

#[test]
fn an_installer_signed_by_another_key_never_runs() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("setup-args.txt");
    let (server, _) = release(common::other_key());
    let result = child(&server, &out);
    assert_ne!(result.status.code(), Some(0), "the child must fail on the signature");
    std::thread::sleep(Duration::from_secs(3));
    assert!(!out.exists(), "a wrongly signed installer ran");
}
