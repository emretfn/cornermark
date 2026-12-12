//! The release side: minisign signatures for the update assets and `latest.json`, the manifest
//! cargo-packager-updater reads (`{version, notes, pub_date, platforms: {"<os>-<arch>": {url,
//! signature, format}}}`).
//!
//! Key format, as `cargo packager signer generate` (and Tauri's signer) write it: the secret is the
//! minisign secret key file, base64-encoded; the public key the app embeds is the minisign public
//! key file, base64-encoded; a signature is the `.sig` file, base64-encoded.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// The Actions secret holding the minisign secret key (base64 of the key file).
pub const KEY_ENV: &str = "CORNERMARK_UPDATER_KEY";
/// The Actions secret holding that key's password (empty when it has none).
pub const PASSWORD_ENV: &str = "CORNERMARK_UPDATER_KEY_PASSWORD";
/// The public key the app is built with (base64 of the `.pub` file): a build-time variable of the
/// release job, and what `verify` checks against.
pub const PUBKEY_ENV: &str = "CORNERMARK_UPDATER_PUBKEY";
/// The manifest's file name among the release assets.
pub const MANIFEST_NAME: &str = "latest.json";
/// The macOS update: `Cornermark.app`, tarred and gzipped (`tar -czf … -C <dir> Cornermark.app`).
pub const MAC_ASSET: &str = "Cornermark.app.tar.gz";

/// A secret key ready to sign.
pub struct SigningKey {
    secret: minisign::SecretKey,
}

impl SigningKey {
    /// `secret` as the CI secret holds it (base64 of the key file; the key file's own text is
    /// taken too), unlocked with `password`.
    pub fn new(secret: &str, password: &str) -> Result<SigningKey, String> {
        let secret = secret.trim();
        let text = match STANDARD.decode(secret) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|_| "the key is not a minisign secret key".to_owned())?,
            Err(_) => secret.to_owned(),
        };
        let boxed = minisign::SecretKeyBox::from_string(&text).map_err(|e| format!("the key is not a minisign secret key: {e}"))?;
        // Never `None`: minisign would ask for the password on the terminal.
        let secret = boxed.into_secret_key(Some(password.to_owned())).map_err(|e| format!("could not unlock the key: {e}"))?;
        Ok(SigningKey { secret })
    }

    /// The key from [`KEY_ENV`] and [`PASSWORD_ENV`].
    pub fn from_env() -> Result<SigningKey, String> {
        let secret = std::env::var(KEY_ENV)
            .ok()
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| format!("{KEY_ENV} is not set: it must hold the updater's minisign secret key (an Actions secret)"))?;
        SigningKey::new(&secret, &std::env::var(PASSWORD_ENV).unwrap_or_default())
    }

    /// The signature of `data`, as the manifest and the `.sig` file hold it.
    pub fn sign(&self, data: &[u8], file_name: &str) -> Result<String, String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let trusted = format!("timestamp:{now}\tfile:{file_name}");
        let signature =
            minisign::sign(None, &self.secret, Cursor::new(data), Some(&trusted), Some("signature from the Cornermark updater key"))
                .map_err(|e| format!("could not sign {file_name}: {e}"))?;
        Ok(STANDARD.encode(signature.into_string()))
    }
}

/// A fresh key pair (tests, and the maintainer's one-time setup).
pub struct GeneratedKey {
    /// For the [`KEY_ENV`] secret.
    pub secret: String,
    /// For the [`PASSWORD_ENV`] secret.
    pub password: String,
    /// For the app (`CORNERMARK_UPDATER_PUBKEY` at build time).
    pub public: String,
}

pub fn generate_key(password: &str) -> Result<GeneratedKey, String> {
    let pair = minisign::KeyPair::generate_encrypted_keypair(Some(password.to_owned())).map_err(|e| e.to_string())?;
    let secret = pair.sk.to_box(None).map_err(|e| e.to_string())?.into_string();
    let public = pair.pk.to_box().map_err(|e| e.to_string())?.into_string();
    Ok(GeneratedKey { secret: STANDARD.encode(secret), password: password.to_owned(), public: STANDARD.encode(public) })
}

/// The manifest platforms an asset serves, and its format: the universal macOS app serves both
/// Mac architectures; each Windows installer its own.
pub fn platforms_of(file_name: &str) -> Option<(&'static [&'static str], &'static str)> {
    if file_name == MAC_ASSET {
        Some((&["macos-aarch64", "macos-x86_64"], "app"))
    } else if file_name.ends_with("-x64-setup.exe") {
        Some((&["windows-x86_64"], "nsis"))
    } else if file_name.ends_with("-arm64-setup.exe") {
        Some((&["windows-aarch64"], "nsis"))
    } else {
        None
    }
}

/// One signed asset in the manifest.
pub struct SignedAsset {
    pub file_name: String,
    pub signature: String,
}

/// `latest.json` for `version`, its assets downloaded from `base_url/<file name>`.
pub fn manifest_json(version: &str, notes: &str, pub_date: Option<&str>, base_url: &str, assets: &[SignedAsset]) -> Result<String, String> {
    let mut platforms = serde_json::Map::new();
    for asset in assets {
        let (names, format) =
            platforms_of(&asset.file_name).ok_or_else(|| format!("{}: no update platform takes this file", asset.file_name))?;
        for name in names {
            platforms.insert(
                (*name).to_owned(),
                serde_json::json!({
                    "url": format!("{}/{}", base_url.trim_end_matches('/'), asset.file_name),
                    "signature": asset.signature,
                    "format": format,
                }),
            );
        }
    }
    let mut manifest = serde_json::json!({ "version": version, "notes": notes, "platforms": platforms });
    if let Some(date) = pub_date {
        manifest["pub_date"] = date.into();
    }
    serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())
}

/// Whether `signature` (as the manifest holds it) signs `data` with the key whose public half is
/// `public` (base64 of the `.pub` file), as cargo-packager-updater checks it.
pub fn verify(data: &[u8], signature: &str, public: &str) -> Result<(), String> {
    let text = |b64: &str, what: &str| {
        STANDARD.decode(b64.trim()).ok().and_then(|b| String::from_utf8(b).ok()).ok_or_else(|| format!("the {what} is not base64 text"))
    };
    let pk = minisign::PublicKeyBox::from_string(&text(public, "public key")?)
        .and_then(minisign::PublicKeyBox::into_public_key)
        .map_err(|e| format!("not a minisign public key: {e}"))?;
    let sig = minisign::SignatureBox::from_string(&text(signature, "signature")?).map_err(|e| format!("not a minisign signature: {e}"))?;
    minisign::verify(&pk, &sig, Cursor::new(data), true, false, false).map_err(|e| format!("the signature does not verify: {e}"))
}
