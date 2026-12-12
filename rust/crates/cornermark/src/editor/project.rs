//! A picture's saved edit (Swift `ProjectFile`): `project.json` (`{"document": …, "version": 1}`,
//! Swift's `JSONEncoder` with sorted keys) and `assets/<id>.png`, in a folder that may hold other
//! files (a history capture keeps its `image.png` beside them).

use std::path::Path;

use cornermark_core::capture_store::{ASSETS_DIRECTORY_NAME, IMAGE_FILE_NAME, PROJECT_FILE_NAME};
use cornermark_core::document::Document;
use cornermark_core::document_json::{document_from_json, document_to_json, to_swift_json};
use cornermark_render::{Assets, Image, render};
use serde_json::{Value, json};

/// The project format version this port reads and writes (Swift `ProjectFile.currentVersion`).
pub const CURRENT_VERSION: i64 = 1;

fn invalid(message: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message)
}

/// Swift `ProjectFile.validate`: 1–128 ASCII letters, digits, `.`, `_`, `-`, not starting with `.`.
pub fn valid_asset_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('.')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Reads the edit saved in `folder` (Swift `ProjectFile.read`).
pub fn read(folder: &Path) -> std::io::Result<(Document, Assets)> {
    let bytes = std::fs::read(folder.join(PROJECT_FILE_NAME))?;
    let envelope: Value = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    let version = envelope["version"].as_i64().ok_or_else(|| invalid("project: no version".into()))?;
    if version > CURRENT_VERSION {
        return Err(invalid(format!("project: unsupported version {version}")));
    }
    let doc = document_from_json(&envelope["document"]).map_err(invalid)?;
    let assets = Assets::new();
    for id in doc.referenced_assets() {
        if !valid_asset_id(&id) {
            return Err(invalid(format!("project: invalid asset id {id}")));
        }
        let png = std::fs::read(folder.join(ASSETS_DIRECTORY_NAME).join(format!("{id}.png")))?;
        assets.insert(id.clone(), Image::decode_png(&png).map_err(|e| invalid(format!("asset {id}: {e}")))?);
    }
    Ok((doc, assets))
}

/// Writes `doc` and the assets it uses to `folder` (Swift `ProjectFile.write`): assets first,
/// `project.json` last, each through a temporary file, then assets no longer used go.
pub fn write(doc: &Document, assets: &Assets, folder: &Path) -> std::io::Result<()> {
    let referenced = doc.referenced_assets();
    if let Some(id) = referenced.iter().find(|id| !valid_asset_id(id)) {
        return Err(invalid(format!("project: invalid asset id {id}")));
    }
    let dir = folder.join(ASSETS_DIRECTORY_NAME);
    std::fs::create_dir_all(&dir)?;
    let atomic = |path: &Path, bytes: &[u8]| -> std::io::Result<()> {
        let partial = path.with_extension("partial");
        std::fs::write(&partial, bytes)?;
        std::fs::rename(&partial, path)
    };
    for id in &referenced {
        let image = assets.image(id).ok_or_else(|| invalid(format!("project: missing asset {id}")))?;
        let png = image.encode_png(None);
        let file = dir.join(format!("{id}.png"));
        if std::fs::read(&file).is_ok_and(|existing| existing == png) {
            continue;
        }
        atomic(&file, &png)?;
    }
    let envelope = json!({ "document": document_to_json(doc), "version": CURRENT_VERSION });
    atomic(&folder.join(PROJECT_FILE_NAME), to_swift_json(&envelope, true).as_bytes())?;
    let keep: std::collections::BTreeSet<String> = referenced.iter().map(|id| format!("{id}.png")).collect();
    for entry in std::fs::read_dir(&dir)?.flatten() {
        if !keep.contains(&entry.file_name().to_string_lossy().into_owned()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// The finished picture of the edit saved in `folder` (Swift `Renderer.render` over
/// `ProjectFile.read`).
pub fn render_saved(folder: &Path) -> std::io::Result<Image> {
    let (doc, assets) = read(folder)?;
    Ok(render(&doc, &assets))
}

/// What the editor opens for a history capture's folder (Swift `CaptureStore.openDocument`): its
/// saved edit, else `image.png` as a fresh document under a new UUID asset id.
pub fn open(folder: &Path, point_scale: f64) -> std::io::Result<(Document, Assets)> {
    if folder.join(PROJECT_FILE_NAME).exists() {
        return read(folder);
    }
    let image = Image::decode_png(&std::fs::read(folder.join(IMAGE_FILE_NAME))?).map_err(|e| invalid(e.to_string()))?;
    let id = super::model::new_id().to_string();
    let size = cornermark_core::geometry::Size::new(f64::from(image.width()), f64::from(image.height()));
    let doc = Document::new(id.clone(), size, point_scale);
    let assets = Assets::new();
    assets.insert(id, image);
    Ok((doc, assets))
}
