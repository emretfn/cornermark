//! Signs a release's update assets and writes the updater manifest (release CI, M4).
//!
//!   cornermark-update-manifest --version 0.7.0 \
//!       --base-url https://github.com/emretfn/cornermark/releases/download/v0.7.0 \
//!       [--notes <text>] [--pub-date <RFC 3339>] --out dist/latest.json \
//!       dist/Cornermark.app.tar.gz dist/Cornermark-0.7.0-x64-setup.exe dist/Cornermark-0.7.0-arm64-setup.exe
//!
//! The minisign secret key comes from `CORNERMARK_UPDATER_KEY` and its password from
//! `CORNERMARK_UPDATER_KEY_PASSWORD` (Actions secrets); it never appears on the command line.
//! Writes `<asset>.sig` beside each asset and the manifest; nothing when any step fails.
//!
//!   cornermark-update-manifest generate <dir>
//!
//! Makes a new key pair (maintainer setup, once): `<dir>/cornermark-updater.key` (the secret,
//! base64) and `<dir>/cornermark-updater.key.pub` (the public key the app is built with). The
//! password comes from `CORNERMARK_UPDATER_KEY_PASSWORD`.
//!
//!   cornermark-update-manifest verify <file>
//!
//! Checks `<file>.sig` against the public key in `CORNERMARK_UPDATER_PUBKEY` (the one the app is
//! built with): CI uses it to prove the secret key and the public key belong together.

use std::path::PathBuf;
use std::process::ExitCode;

use cornermark_updater::manifest::{PASSWORD_ENV, PUBKEY_ENV, SignedAsset, SigningKey, generate_key, manifest_json, platforms_of, verify};

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cornermark-update-manifest: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("generate") {
        let dir = PathBuf::from(args.get(1).ok_or("usage: cornermark-update-manifest generate <dir>")?);
        let key = generate_key(&std::env::var(PASSWORD_ENV).unwrap_or_default())?;
        let (secret, public) = (dir.join("cornermark-updater.key"), dir.join("cornermark-updater.key.pub"));
        if secret.exists() || public.exists() {
            return Err(format!("{} already holds a key", dir.display()));
        }
        std::fs::write(&secret, &key.secret).map_err(|e| e.to_string())?;
        std::fs::write(&public, &key.public).map_err(|e| e.to_string())?;
        println!("wrote {} and {}", secret.display(), public.display());
        return Ok(());
    }

    if args.first().map(String::as_str) == Some("verify") {
        let file = PathBuf::from(args.get(1).ok_or("usage: cornermark-update-manifest verify <file>")?);
        let public = std::env::var(PUBKEY_ENV).map_err(|_| format!("{PUBKEY_ENV} is not set"))?;
        let data = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut sig = file.clone().into_os_string();
        sig.push(".sig");
        let signature = std::fs::read_to_string(&sig).map_err(|e| format!("{}: {e}", PathBuf::from(&sig).display()))?;
        verify(&data, &signature, &public)?;
        println!("{}: signed by the updater key", file.display());
        return Ok(());
    }

    let (mut version, mut base_url, mut notes, mut pub_date, mut out, mut files) = (None, None, String::new(), None, None, Vec::new());
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--version" => version = Some(value()?),
            "--base-url" => base_url = Some(value()?),
            "--notes" => notes = value()?,
            "--pub-date" => pub_date = Some(value()?),
            "--out" => out = Some(PathBuf::from(value()?)),
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let version = version.ok_or("--version is missing")?;
    let base_url = base_url.ok_or("--base-url is missing")?;
    let out = out.ok_or("--out is missing")?;
    if files.is_empty() {
        return Err("no assets to sign".into());
    }

    // Check everything before writing anything.
    let names: Vec<String> = files.iter().map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    if let Some(name) = names.iter().find(|n| platforms_of(n).is_none()) {
        return Err(format!("{name}: no update platform takes this file"));
    }
    let key = SigningKey::from_env()?;
    let mut assets = Vec::new();
    for (file, name) in files.iter().zip(&names) {
        let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        assets.push(SignedAsset { file_name: name.clone(), signature: key.sign(&data, name)? });
    }
    let manifest = manifest_json(&version, &notes, pub_date.as_deref(), &base_url, &assets)?;

    for (file, asset) in files.iter().zip(&assets) {
        let mut sig = file.clone().into_os_string();
        sig.push(".sig");
        std::fs::write(&sig, &asset.signature).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, manifest).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {}", out.display());
    Ok(())
}
