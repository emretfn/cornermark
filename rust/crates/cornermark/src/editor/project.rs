//! A capture's saved edit (Swift `ProjectFile` and `CaptureStore.openDocument/saveDocument`): a
//! folder holding `project.json` (`{ "document": …, "version": 1 }`, Swift's JSON format) and
//! `assets/<id>.png`, beside the capture's own `image.png`. History's Edit opens it, and the editor
//! writes it back when its window closes.

use std::path::Path;

use cornermark_core::capture_store::{ASSETS_DIRECTORY_NAME, IMAGE_FILE_NAME, PROJECT_FILE_NAME};
use cornermark_core::document::{Document, Uuid};
use cornermark_core::document_json::{document_from_json, document_to_json, to_swift_json};
use cornermark_core::geometry::Size;
use cornermark_render::{Assets, Image};

/// Swift `ProjectFile.currentVersion`.
pub const VERSION: i64 = 1;

fn invalid(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
}

/// Swift `ProjectFile.validate`: an asset id that is safe as a file name.
pub fn valid_asset_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && !id.starts_with('.') && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Reads `folder/project.json` and its assets (Swift `ProjectFile.read`).
pub fn read(folder: &Path) -> std::io::Result<(Document, Assets)> {
    let bytes = std::fs::read(folder.join(PROJECT_FILE_NAME))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(invalid)?;
    let version = value.get("version").and_then(serde_json::Value::as_i64).ok_or_else(|| invalid("project: no version"))?;
    if version > VERSION {
        return Err(invalid(format!("project: unsupported version {version}")));
    }
    let doc = document_from_json(value.get("document").ok_or_else(|| invalid("project: no document"))?).map_err(invalid)?;
    let assets = Assets::new();
    for id in doc.referenced_assets() {
        if !valid_asset_id(&id) {
            return Err(invalid(format!("project: invalid asset id {id}")));
        }
        let png = std::fs::read(folder.join(ASSETS_DIRECTORY_NAME).join(format!("{id}.png")))?;
        assets.insert(id, Image::decode_png(&png).map_err(invalid)?);
    }
    Ok((doc, assets))
}

/// Writes the project (Swift `ProjectFile.write`): assets first, `project.json` last, each through
/// a temporary file, then assets no longer referenced go.
pub fn write(folder: &Path, doc: &Document, assets: &Assets) -> std::io::Result<()> {
    let referenced = doc.referenced_assets();
    if let Some(bad) = referenced.iter().find(|id| !valid_asset_id(id)) {
        return Err(invalid(format!("project: invalid asset id {bad}")));
    }
    let dir = folder.join(ASSETS_DIRECTORY_NAME);
    std::fs::create_dir_all(&dir)?;
    for id in &referenced {
        let file = dir.join(format!("{id}.png"));
        if file.exists() {
            continue;
        }
        let image = assets.image(id).ok_or_else(|| invalid(format!("project: missing asset {id}")))?;
        atomic_write(&file, &image.encode_png(None))?;
    }
    let mut envelope = serde_json::Map::new();
    envelope.insert("document".into(), document_to_json(doc));
    envelope.insert("version".into(), VERSION.into());
    atomic_write(&folder.join(PROJECT_FILE_NAME), to_swift_json(&serde_json::Value::Object(envelope), true).as_bytes())?;
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !referenced.iter().any(|id| format!("{id}.png") == name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let partial = path.with_file_name(format!(".{name}.partial"));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path)
}

/// What the editor opens for a capture folder (Swift `CaptureStore.openDocument`): its saved
/// project, else `image.png` as a fresh document under a new asset id.
pub fn open(folder: &Path, point_scale: f64) -> std::io::Result<(Document, Assets)> {
    if folder.join(PROJECT_FILE_NAME).exists() {
        return read(folder);
    }
    let image = Image::decode_png(&std::fs::read(folder.join(IMAGE_FILE_NAME))?).map_err(invalid)?;
    let id = Uuid(super::model::new_id().0).to_string();
    let doc = Document::new(id.clone(), Size::new(f64::from(image.width()), f64::from(image.height())), point_scale);
    let assets = Assets::new();
    assets.insert(id, image);
    Ok((doc, assets))
}
