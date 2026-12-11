//! The app's side of an update (Swift `UpdateInstaller.stage` / `installAndRelaunch`), through
//! cargo-packager-updater.
//!
//! macOS keeps every guarantee of the Swift updater. cargo-packager-updater reads the manifest,
//! downloads `Cornermark.app.tar.gz`, checks its minisign signature and unpacks it into a staging
//! folder beside the running app. Then, as Swift: the staged app must satisfy the running app's
//! designated requirement (same bundle id and certificate, every architecture, nested code, strict)
//! and carry the announced version; only then is it swapped with the running app in one step
//! (`renamex_np(RENAME_SWAP)`), and a small shell relaunches it once this process is gone.
//!
//! Windows: cargo-packager-updater downloads the NSIS installer, checks its signature, starts it
//! silently with `/R` (the installer reopens the app) and ends this process.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use cargo_packager_updater::semver::Version;
use cargo_packager_updater::url::Url;
use cargo_packager_updater::{Config, Error, Update, UpdateFormat, UpdaterBuilder, WindowsConfig, WindowsUpdateInstallMode};

/// Why an update was not installed (Swift `UpdateError`, the installing half).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The running app has no release signature (ad-hoc, unsigned) or no update key built in, so it
    /// cannot tell a genuine update.
    SelfNotReleaseSigned,
    /// The download's minisign signature, or the unpacked app's code signature, is not the release's.
    SignatureMismatch,
    /// The update is not the newer version the release announced.
    VersionMismatch,
    /// The download holds no app.
    BundleMissing,
    /// The release has no update for this platform (yet).
    NoDownload,
    /// The app's folder cannot be written, or the swap failed.
    CannotReplace(PathBuf),
    RelaunchFailed,
    /// The manifest could not be read.
    BadResponse,
    Network(String),
    /// Unpacking or starting the installer failed; the words say why.
    Process(String),
}

impl From<Error> for InstallError {
    fn from(e: Error) -> InstallError {
        match e {
            Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => InstallError::SignatureMismatch,
            Error::TargetNotFound(_) | Error::ReleaseNotFound | Error::UnsupportedUpdateFormat => InstallError::NoDownload,
            Error::Serialization(_) | Error::Semver(_) | Error::UrlParse(_) => InstallError::BadResponse,
            Error::Network(detail) => InstallError::Network(detail),
            Error::Reqwest(e) => InstallError::Network(e.to_string()),
            other => InstallError::Process(other.to_string()),
        }
    }
}

/// Reads and checks code signatures (macOS). The app uses [`Codesign`]; tests a fake.
pub trait CodeSignature: Send + Sync {
    /// The app's designated requirement; `None` when it is ad-hoc signed or not signed at all.
    fn requirement(&self, app: &Path) -> Option<String>;
    /// Whether `app` is validly signed, every architecture and all nested code, strictly, and
    /// satisfies `requirement` (Swift `SecStaticCodeCheckValidity` with
    /// `kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate`).
    fn satisfies(&self, app: &Path, requirement: &str) -> bool;
}

/// `/usr/bin/codesign`.
pub struct Codesign;

impl CodeSignature for Codesign {
    fn requirement(&self, app: &Path) -> Option<String> {
        let info = Command::new("/usr/bin/codesign").arg("-dv").arg(app).output().ok()?;
        let info = String::from_utf8_lossy(&info.stderr).into_owned();
        if !info.contains("Identifier=") || info.lines().any(|l| l.trim() == "Signature=adhoc") {
            return None;
        }
        let out = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(app).output().ok()?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        text.lines().find_map(|l| l.strip_prefix("designated => ")).map(|r| r.trim().to_owned()).filter(|r| !r.is_empty())
    }

    fn satisfies(&self, app: &Path, requirement: &str) -> bool {
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--deep", "--all-architectures", "-R"])
            .arg(format!("={requirement}"))
            .arg(app)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// An update downloaded, verified and (macOS) unpacked, waiting to be installed. Dropping it
/// discards it.
pub struct Staged {
    pub version: Version,
    /// macOS: the staging folder beside the running app, with the new `Cornermark.app` in it.
    dir: Option<tempfile::TempDir>,
    /// Windows: the verified installer, run by cargo-packager-updater.
    installer: Option<(Update, Vec<u8>)>,
}

impl Staged {
    /// The unpacked app (macOS).
    pub fn app(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.path().join(APP_NAME))
    }
}

const APP_NAME: &str = "Cornermark.app";

/// Installs updates for the running app.
pub struct Installer {
    /// macOS: the running `Cornermark.app`. Windows: the running executable.
    pub app: PathBuf,
    pub current: Version,
    /// The minisign public key the release signs with (base64 of the `.pub` file); empty when this
    /// build has none, and then nothing is installed.
    pub pubkey: String,
    pub user_agent: String,
    pub signature: Arc<dyn CodeSignature>,
    pub timeout: Duration,
}

impl Installer {
    /// The installer for the running process: its app bundle (macOS) or executable (Windows).
    pub fn for_running_app(current: Version, pubkey: &str, user_agent: &str) -> Option<Installer> {
        let exe = std::env::current_exe().ok()?;
        let app = if cfg!(target_os = "macos") {
            // …/Cornermark.app/Contents/MacOS/Cornermark
            let app = exe.parent()?.parent()?.parent()?.to_path_buf();
            if app.extension().is_none_or(|e| e != "app") {
                return None;
            }
            app
        } else {
            exe
        };
        Some(Installer {
            app,
            current,
            pubkey: pubkey.to_owned(),
            user_agent: user_agent.to_owned(),
            signature: Arc::new(Codesign),
            timeout: Duration::from_secs(900),
        })
    }

    /// Downloads and verifies the update `manifest` describes, which must be `announced`. Nothing
    /// of the running app changes; on failure nothing is left behind.
    pub fn stage(&self, manifest: &str, announced: &Version) -> Result<Staged, InstallError> {
        if cfg!(target_os = "macos") { self.stage_app(manifest, announced) } else { self.stage_installer(manifest, announced) }
    }

    fn builder(&self, manifest: &str) -> Result<UpdaterBuilder, InstallError> {
        if self.pubkey.trim().is_empty() {
            return Err(InstallError::SelfNotReleaseSigned);
        }
        let url = Url::parse(manifest).map_err(|_| InstallError::BadResponse)?;
        let config = Config {
            endpoints: vec![url],
            pubkey: self.pubkey.trim().to_owned(),
            // Silent, then the installer reopens the app (`/S /R`).
            windows: Some(WindowsConfig { installer_args: None, install_mode: Some(WindowsUpdateInstallMode::Quiet) }),
        };
        Ok(UpdaterBuilder::new(self.current.clone(), config).timeout(self.timeout).header("User-Agent", self.user_agent.as_str())?)
    }

    /// The update the manifest offers, when it is the announced one.
    fn check(builder: UpdaterBuilder, announced: &Version) -> Result<Update, InstallError> {
        let update = builder.build()?.check()?.ok_or(InstallError::VersionMismatch)?;
        if Version::parse(&update.version).ok().as_ref() != Some(announced) {
            return Err(InstallError::VersionMismatch);
        }
        Ok(update)
    }

    fn stage_app(&self, manifest: &str, announced: &Version) -> Result<Staged, InstallError> {
        let cannot_replace = || InstallError::CannotReplace(self.app.clone());
        let folder = self.app.parent().ok_or_else(cannot_replace)?;
        // Beside the app, so the swap stays on one volume; hidden, as it lives only a moment.
        let dir = tempfile::Builder::new().prefix(".Cornermark-update-").tempdir_in(folder).map_err(|_| cannot_replace())?;
        let requirement = self.signature.requirement(&self.app).ok_or(InstallError::SelfNotReleaseSigned)?;
        let staged = dir.path().join(APP_NAME);
        // cargo-packager-updater replaces the app its executable path names: here the staged one.
        std::fs::create_dir(&staged).map_err(|e| InstallError::Process(e.to_string()))?;
        let builder = self.builder(manifest)?.executable_path(staged.join("Contents/MacOS/Cornermark"));
        let update = Self::check(builder, announced)?;
        if !matches!(update.format, UpdateFormat::App) {
            return Err(InstallError::NoDownload);
        }
        let bytes = update.download()?;
        update.install(bytes).map_err(|e| match InstallError::from(e) {
            InstallError::Network(d) | InstallError::Process(d) => InstallError::Process(d),
            other => other,
        })?;

        if !staged.join("Contents/Info.plist").is_file() {
            return Err(InstallError::BundleMissing);
        }
        if !self.signature.satisfies(&staged, &requirement) {
            return Err(InstallError::SignatureMismatch);
        }
        let shipped = bundle_version(&staged).and_then(|v| Version::parse(&v).ok());
        if shipped.as_ref() != Some(announced) || *announced <= self.current {
            return Err(InstallError::VersionMismatch);
        }
        Ok(Staged { version: announced.clone(), dir: Some(dir), installer: None })
    }

    fn stage_installer(&self, manifest: &str, announced: &Version) -> Result<Staged, InstallError> {
        let update = Self::check(self.builder(manifest)?.executable_path(&self.app), announced)?;
        if !matches!(update.format, UpdateFormat::Nsis) {
            return Err(InstallError::NoDownload);
        }
        let bytes = update.download()?;
        Ok(Staged { version: announced.clone(), dir: None, installer: Some((update, bytes)) })
    }

    /// Puts the staged update in place. macOS swaps it with the running app and discards the old
    /// one. Windows starts the installer and ends this process: it only returns on failure.
    pub fn install(&self, staged: Staged) -> Result<(), InstallError> {
        if let Some(dir) = &staged.dir {
            cornermark_platform::swap_paths(&dir.path().join(APP_NAME), &self.app).map_err(|e| {
                eprintln!("cornermark: swap failed: {e}");
                InstallError::CannotReplace(self.app.clone())
            })?;
            // The staging folder now holds the old app; dropping it removes both.
            drop(staged);
            return Ok(());
        }
        let (update, bytes) = staged.installer.ok_or(InstallError::NoDownload)?;
        update.install(bytes).map_err(|e| InstallError::Process(e.to_string()))
    }

    /// Reopens the app once this process `pid` has ended (macOS; on Windows the installer does).
    pub fn relaunch(&self, pid: u32) -> Result<(), InstallError> {
        if !cfg!(target_os = "macos") {
            return Ok(());
        }
        Command::new("/bin/sh")
            .args(["-c", r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$2""#, "sh"])
            .arg(pid.to_string())
            .arg(&self.app)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|_| InstallError::RelaunchFailed)
    }
}

/// `CFBundleShortVersionString` of a bundle (`plutil` reads XML and binary plists alike).
fn bundle_version(app: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
