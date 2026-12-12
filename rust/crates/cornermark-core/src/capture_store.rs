//! Capture history on disk (Swift `CaptureStore`, `CaptureRecord`, `RecordedVideo`, `CaptureFilter`, `CapturePaths`).
//!
//! `<root>/index.json` lists every capture; each capture has a folder of its own beside it holding `image.png` and, once
//! edited, `project.json` plus `assets/`. The index is written exactly as Swift's `JSONEncoder` (`.prettyPrinted`,
//! `.sortedKeys`) writes it, so the Swift app and the Rust port read each other's history: dates are seconds since
//! 2001-01-01 (Foundation's reference date), sizes `[width, height]`, a recording's location its `file://` URL with
//! escaped slashes. Reading is as strict as Swift's synthesized `Decodable`: an index Swift would refuse is moved aside
//! as `index.corrupt-<seconds>.json` and history is rebuilt from the folders.

use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Map, Value, json};

use crate::document::{CaptureKind, Uuid, raw_enum};
use crate::document_json::to_swift_json;
use crate::geometry::Size;

/// Foundation's reference date, 2001-01-01 00:00:00 UTC, in seconds after 1970.
pub const REFERENCE_DATE: f64 = 978_307_200.0;
/// How long captures stay by default: 30 days (Swift `CaptureStore.defaultRetention`).
pub const DEFAULT_RETENTION: f64 = 30.0 * 24.0 * 60.0 * 60.0;
pub const INDEX_FILE_NAME: &str = "index.json";
pub const IMAGE_FILE_NAME: &str = "image.png";
/// The saved edit of a capture (Swift `ProjectFile.documentFileName`).
pub const PROJECT_FILE_NAME: &str = "project.json";
/// The saved edit's assets (Swift `ProjectFile.assetsDirectoryName`).
pub const ASSETS_DIRECTORY_NAME: &str = "assets";
/// A Record Project's video when its project file names none (Swift `RecordingProjectFile.videoName`).
pub const PROJECT_VIDEO_NAME: &str = "screen.mp4";
/// The only index version Swift writes.
pub const INDEX_VERSION: i64 = 1;

raw_enum!(
    /// What a recording was saved as (Swift `RecordedVideo.Format`).
    /// `Video` is one MP4 file with the pointer in its picture, `Project` a Record Project folder (the video and its
    /// project file side by side), `Gif` one animated GIF with the pointer in its picture.
    VideoFormat { Video = "video", Project = "project", Gif = "gif" }
);

/// A finished recording (Swift `RecordedVideo`). The video stays where the recorder saved it, so deleting the history
/// entry never deletes it, unless it lives in the entry's own folder.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedVideo {
    /// The MP4 file, the project folder or the GIF file, as a `file://` URL (a folder's ends in `/`), kept as written.
    pub location: String,
    pub format: VideoFormat,
    /// Seconds from the first frame to the end of the last one.
    pub duration: f64,
}

impl RecordedVideo {
    /// A recording at `path`; a project is a folder, so its URL ends in `/` as Foundation writes it.
    pub fn at(path: &Path, format: VideoFormat, duration: f64) -> RecordedVideo {
        RecordedVideo { location: file_url(path, format == VideoFormat::Project), format, duration }
    }

    /// The location as a path.
    pub fn path(&self) -> PathBuf {
        url_path(&self.location)
    }

    /// The file a player opens: a project's video as its project file names it (Swift `RecordedVideo.file`).
    pub fn file(&self) -> PathBuf {
        let path = self.path();
        if self.format != VideoFormat::Project {
            return path;
        }
        let named = std::fs::read(path.join(PROJECT_FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|v| v.pointer("/source/video").and_then(Value::as_str).map(str::to_owned));
        path.join(named.unwrap_or_else(|| PROJECT_VIDEO_NAME.to_owned()))
    }

    /// The H.264 file the recorder writes: a GIF's hidden video beside it (Swift `RecordedVideo.film`).
    pub fn film(&self) -> PathBuf {
        if self.format != VideoFormat::Gif {
            return self.file();
        }
        let path = self.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        path.with_file_name(format!(".{name}.mp4"))
    }
}

/// One entry in capture history (Swift `CaptureRecord`). A recording's `image.png` is its first frame, and `video` says
/// where the recording itself is; `kind` stays what was filmed.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureRecord {
    pub id: Uuid,
    /// Seconds since 2001-01-01 00:00:00 UTC, as Swift stores a `Date`. [`CaptureRecord::created_unix`] counts from 1970.
    pub created_at: f64,
    pub kind: CaptureKind,
    /// The picture's size in pixels.
    pub pixel_size: Size,
    /// The capture's folder in the history folder. Only its last path component is trusted ([`CaptureStore::paths`]).
    pub directory_name: String,
    /// Pixels per point of the picture.
    pub point_scale: f64,
    pub video: Option<RecordedVideo>,
}

impl CaptureRecord {
    /// When it was captured, in seconds after 1970.
    pub fn created_unix(&self) -> f64 {
        self.created_at + REFERENCE_DATE
    }

    pub fn is_recording(&self) -> bool {
        self.video.is_some()
    }

    /// The video lives in this entry's own folder, as an export nobody saved yet does, and leaves with the entry.
    pub fn owns_video(&self) -> bool {
        match &self.video {
            Some(v) if v.format == VideoFormat::Video => {
                let path = v.path();
                path.parent().and_then(Path::file_name).is_some_and(|n| n.to_string_lossy() == self.directory_name)
            }
            _ => false,
        }
    }

    /// A recording for editing, which opens in the video editor (Swift `opensVideoEditor`).
    pub fn opens_video_editor(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.format == VideoFormat::Project)
    }

    /// Only a plain video turns into a GIF: a project's pointer is not in its video's picture.
    pub fn makes_gif(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.format == VideoFormat::Video)
    }
}

/// Which records [`CaptureStore::list`] returns (Swift `CaptureFilter`). Every `None` lets everything through.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptureFilter {
    pub kinds: Option<Vec<CaptureKind>>,
    /// True keeps only recordings, false only pictures.
    pub recordings: Option<bool>,
    /// Seconds since 2001, inclusive.
    pub created_after: Option<f64>,
    /// Seconds since 2001, exclusive.
    pub created_before: Option<f64>,
    pub limit: Option<i64>,
}

impl CaptureFilter {
    pub fn matches(&self, r: &CaptureRecord) -> bool {
        self.kinds.as_ref().is_none_or(|k| k.contains(&r.kind))
            && self.recordings.is_none_or(|want| r.is_recording() == want)
            && self.created_after.is_none_or(|t| r.created_at >= t)
            && self.created_before.is_none_or(|t| r.created_at < t)
    }
}

/// Where a capture's files are (Swift `CapturePaths`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CapturePaths {
    pub directory: PathBuf,
    pub image: PathBuf,
    /// Exists only once the capture has been edited and saved.
    pub project: PathBuf,
    pub assets: PathBuf,
}

#[derive(Debug)]
pub enum StoreError {
    Io(std::io::Error),
    UnknownRecord(Uuid),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "{e}"),
            StoreError::UnknownRecord(id) => write!(f, "unknownRecord({id})"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> StoreError {
        StoreError::Io(e)
    }
}

/// A moment: when, and how the local clock read then (the folder name is local time, as Swift's `DateFormatter` writes it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// Seconds since 2001-01-01 00:00:00 UTC.
    pub since_reference: f64,
    /// `[year, month, day, hour, minute, second]` in local time.
    pub local: [i32; 6],
}

/// The on-disk capture history (Swift `CaptureStore`). Safe to share between threads.
#[derive(Debug)]
pub struct CaptureStore {
    root: PathBuf,
    records: Mutex<Vec<CaptureRecord>>,
}

impl CaptureStore {
    /// Opens the history at `root`, making the folder if needed. A missing or unreadable index is rebuilt from the
    /// capture folders (an unreadable one is kept aside first).
    pub fn open(root: impl Into<PathBuf>) -> std::io::Result<CaptureStore> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        let store = CaptureStore { root, records: Mutex::new(Vec::new()) };
        let records = store.load_index()?;
        *store.lock() = records;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<CaptureRecord>> {
        self.records.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn index_path(&self) -> PathBuf {
        self.root.join(INDEX_FILE_NAME)
    }

    /// Scratch space for a file on its way into the store, on the same volume so it moves in without a copy.
    pub fn incoming_directory(&self) -> PathBuf {
        self.root.join(".incoming")
    }

    /// Adds a picture: `png` is written as the capture's `image.png`, `pixel_size` is its size.
    pub fn add(
        &self,
        png: &[u8],
        pixel_size: (u32, u32),
        kind: CaptureKind,
        point_scale: f64,
        at: Moment,
    ) -> Result<CaptureRecord, StoreError> {
        self.add_entry(png, Size::new(f64::from(pixel_size.0), f64::from(pixel_size.1)), kind, point_scale, None, at)
    }

    /// Lists a finished recording. `poster` is the frame history shows for it, and the recording itself stays where
    /// `video` says.
    pub fn add_recording(
        &self,
        video: RecordedVideo,
        poster_png: &[u8],
        kind: CaptureKind,
        pixel_size: (u32, u32),
        at: Moment,
    ) -> Result<CaptureRecord, StoreError> {
        self.add_entry(poster_png, Size::new(f64::from(pixel_size.0), f64::from(pixel_size.1)), kind, 1.0, Some(video), at)
    }

    /// Lists an exported video the store keeps (Swift `addOwnedVideo(moving:)`): `file` moves into
    /// the entry's own folder, so deleting the entry deletes it. Put it in
    /// [`CaptureStore::incoming_directory`] first, on the same volume, so the move is a rename.
    pub fn add_owned_video(
        &self,
        file: &Path,
        duration: f64,
        poster_png: &[u8],
        kind: CaptureKind,
        pixel_size: (u32, u32),
        at: Moment,
    ) -> Result<CaptureRecord, StoreError> {
        let size = Size::new(f64::from(pixel_size.0), f64::from(pixel_size.1));
        let video = RecordedVideo::at(file, VideoFormat::Video, duration);
        self.add_entry_moving(poster_png, size, kind, 1.0, Some(video), Some(file), at)
    }

    fn add_entry(
        &self,
        png: &[u8],
        pixel_size: Size,
        kind: CaptureKind,
        point_scale: f64,
        video: Option<RecordedVideo>,
        at: Moment,
    ) -> Result<CaptureRecord, StoreError> {
        self.add_entry_moving(png, pixel_size, kind, point_scale, video, None, at)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_entry_moving(
        &self,
        png: &[u8],
        pixel_size: Size,
        kind: CaptureKind,
        point_scale: f64,
        mut video: Option<RecordedVideo>,
        moving: Option<&Path>,
        at: Moment,
    ) -> Result<CaptureRecord, StoreError> {
        let id = new_id();
        let directory_name = directory_name(at.local, id);
        let dir = self.root.join(&directory_name);
        let target = moving.and_then(|m| m.file_name()).map(|name| dir.join(name));
        if let (Some(v), Some(target)) = (video.as_mut(), &target) {
            *v = RecordedVideo::at(target, v.format, v.duration);
        }
        let record = CaptureRecord { id, created_at: at.since_reference, kind, pixel_size, directory_name, point_scale, video };
        std::fs::create_dir_all(&dir)?;
        let moved = match (moving, &target) {
            (Some(from), Some(to)) => std::fs::rename(from, to),
            _ => Ok(()),
        };
        let result = moved.and_then(|()| write_atomic(&dir.join(IMAGE_FILE_NAME), png)).and_then(|()| {
            let mut records = self.lock();
            records.push(record.clone());
            self.save_index(&records).inspect_err(|_| {
                records.pop();
            })
        });
        if let Err(e) = result {
            if let (Some(from), Some(to)) = (moving, &target) {
                let _ = std::fs::rename(to, from);
            }
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e.into());
        }
        Ok(record)
    }

    /// Newest first; equal dates keep their index order.
    pub fn list(&self, filter: &CaptureFilter) -> Vec<CaptureRecord> {
        let mut out: Vec<CaptureRecord> = self.lock().iter().filter(|r| filter.matches(r)).cloned().collect();
        out.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
        if let Some(limit) = filter.limit {
            out.truncate(limit.max(0) as usize);
        }
        out
    }

    pub fn record(&self, id: Uuid) -> Option<CaptureRecord> {
        self.lock().iter().find(|r| r.id == id).cloned()
    }

    /// Removes a capture from the index and deletes its folder.
    pub fn delete(&self, id: Uuid) -> Result<(), StoreError> {
        let removed = {
            let mut records = self.lock();
            let i = records.iter().position(|r| r.id == id).ok_or(StoreError::UnknownRecord(id))?;
            let record = records.remove(i);
            if let Err(e) = self.save_index(&records) {
                records.insert(i, record);
                return Err(e.into());
            }
            record
        };
        let _ = std::fs::remove_dir_all(self.paths(&removed).directory);
        Ok(())
    }

    /// Removes captures created before `now - age` (seconds; `now` since 2001) and returns them in index order. A
    /// recording loses its history entry, never its video, unless the store owns that video.
    pub fn prune(&self, age: f64, now: f64) -> Result<Vec<CaptureRecord>, StoreError> {
        let cutoff = now - age;
        let removed = {
            let mut records = self.lock();
            let old: Vec<CaptureRecord> = records.iter().filter(|r| r.created_at < cutoff).cloned().collect();
            if old.is_empty() {
                return Ok(old);
            }
            let before = records.clone();
            records.retain(|r| r.created_at >= cutoff);
            if let Err(e) = self.save_index(&records) {
                *records = before;
                return Err(e.into());
            }
            old
        };
        for r in &removed {
            let _ = std::fs::remove_dir_all(self.paths(r).directory);
        }
        Ok(removed)
    }

    /// Locations needed to reopen a capture. The folder name comes from the index, so only its last component is
    /// trusted.
    pub fn paths(&self, record: &CaptureRecord) -> CapturePaths {
        let name = record.directory_name.rsplit(['/', '\\']).next().unwrap_or("");
        let name = if name.is_empty() || name == ".." || name == "." { "_invalid" } else { name };
        let directory = self.root.join(name);
        CapturePaths {
            image: directory.join(IMAGE_FILE_NAME),
            project: directory.join(PROJECT_FILE_NAME),
            assets: directory.join(ASSETS_DIRECTORY_NAME),
            directory,
        }
    }

    /// Whether the capture has a saved edit.
    pub fn has_project(&self, record: &CaptureRecord) -> bool {
        self.paths(record).project.exists()
    }

    fn save_index(&self, records: &[CaptureRecord]) -> std::io::Result<()> {
        write_atomic(&self.index_path(), index_json(records).as_bytes())
    }

    fn load_index(&self) -> std::io::Result<Vec<CaptureRecord>> {
        let path = self.index_path();
        let Ok(bytes) = std::fs::read(&path) else { return self.rebuild_if_directories_exist() };
        match parse_index(&bytes) {
            Ok(records) => Ok(records),
            Err(_) => {
                let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let _ = std::fs::rename(&path, self.root.join(format!("index.corrupt-{seconds}.json")));
                self.rebuild_if_directories_exist()
            }
        }
    }

    /// Recovers history from the capture folders when the index is missing or unreadable. The original kind and time
    /// are lost: each becomes Imported, dated by its folder's creation date.
    fn rebuild_if_directories_exist(&self) -> std::io::Result<Vec<CaptureRecord>> {
        let mut found = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.root) else { return Ok(found) };
        for entry in entries.flatten() {
            let dir = entry.path();
            let Some((w, h)) = std::fs::read(dir.join(IMAGE_FILE_NAME)).ok().and_then(|b| png_size(&b)) else { continue };
            let created =
                entry.metadata().ok().and_then(|m| m.created().or_else(|_| m.modified()).ok()).unwrap_or_else(std::time::SystemTime::now);
            let unix = created.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            found.push(CaptureRecord {
                id: new_id(),
                created_at: unix - REFERENCE_DATE,
                kind: CaptureKind::Imported,
                pixel_size: Size::new(f64::from(w), f64::from(h)),
                directory_name: entry.file_name().to_string_lossy().into_owned(),
                point_scale: 1.0,
                video: None,
            });
        }
        if !found.is_empty() {
            self.save_index(&found)?;
        }
        Ok(found)
    }
}

/// A capture's folder name: `yyyy-MM-dd_HHmmss_` and the id's first eight characters, from the local clock.
pub fn directory_name(local: [i32; 6], id: Uuid) -> String {
    let [y, mo, d, h, mi, s] = local;
    format!("{y:04}-{mo:02}-{d:02}_{h:02}{mi:02}{s:02}_{}", &id.to_string()[..8])
}

/// The index file's text, as Swift writes it.
pub fn index_json(records: &[CaptureRecord]) -> String {
    let records: Vec<Value> = records.iter().map(record_to_json).collect();
    to_swift_json(&json!({ "version": INDEX_VERSION, "records": records }), true)
}

/// Reads an index file as Swift's decoder would, or says why it would refuse it.
pub fn parse_index(bytes: &[u8]) -> Result<Vec<CaptureRecord>, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let o = value.as_object().ok_or("the index is not an object")?;
    o.get("version").and_then(Value::as_i64).ok_or("no version")?;
    let records = o.get("records").and_then(Value::as_array).ok_or("no records")?;
    records.iter().map(record_from_json).collect()
}

pub fn record_to_json(r: &CaptureRecord) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(r.id.to_string()));
    o.insert("createdAt".into(), json!(r.created_at));
    o.insert("kind".into(), json!(r.kind.raw()));
    o.insert("pixelSize".into(), json!([r.pixel_size.width, r.pixel_size.height]));
    o.insert("directoryName".into(), json!(r.directory_name));
    o.insert("pointScale".into(), json!(r.point_scale));
    if let Some(v) = &r.video {
        o.insert("video".into(), json!({ "location": v.location, "format": v.format.raw(), "duration": v.duration }));
    }
    Value::Object(o)
}

pub fn record_from_json(v: &Value) -> Result<CaptureRecord, String> {
    let o = v.as_object().ok_or("a record is not an object")?;
    let number = |key: &str| o.get(key).and_then(Value::as_f64).ok_or(format!("no {key}"));
    let string = |key: &str| o.get(key).and_then(Value::as_str).ok_or(format!("no {key}"));
    let id = Uuid::parse(string("id")?).ok_or("bad id")?;
    let kind = CaptureKind::from_raw(string("kind")?).ok_or("unknown kind")?;
    let size = o.get("pixelSize").and_then(Value::as_array).filter(|a| a.len() == 2).ok_or("no pixelSize")?;
    let side = |i: usize| size[i].as_f64().ok_or("bad pixelSize");
    let video = match o.get("video") {
        None | Some(Value::Null) => None,
        Some(Value::Object(v)) => Some(RecordedVideo {
            location: v.get("location").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("no location")?.to_owned(),
            format: v.get("format").and_then(Value::as_str).and_then(VideoFormat::from_raw).ok_or("unknown format")?,
            duration: v.get("duration").and_then(Value::as_f64).ok_or("no duration")?,
        }),
        Some(_) => return Err("bad video".into()),
    };
    Ok(CaptureRecord {
        id,
        created_at: number("createdAt")?,
        kind,
        pixel_size: Size::new(side(0)?, side(1)?),
        directory_name: string("directoryName")?.to_owned(),
        point_scale: number("pointScale")?,
        video,
    })
}

/// A path as Foundation's `URL(fileURLWithPath:).absoluteString` writes it: `file://`, the path percent-encoded
/// outside the URL path characters, and a trailing `/` for a folder. A Windows path becomes `file:///C:/…`.
pub fn file_url(path: &Path, directory: bool) -> String {
    let mut text = path.to_string_lossy().replace('\\', "/");
    if !text.starts_with('/') {
        text.insert(0, '/');
    }
    if directory && !text.ends_with('/') {
        text.push('/');
    }
    let mut out = String::from("file://");
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The path of a `file://` URL (any other text is taken as a path), percent-decoded, without a folder's trailing `/`.
pub fn url_path(url: &str) -> PathBuf {
    let rest = match url.strip_prefix("file://") {
        // `file://host/path`: the path starts at the first slash after the host.
        Some(rest) => rest.find('/').map_or("", |i| &rest[i..]),
        None => url,
    };
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let Some(b) = std::str::from_utf8(&raw[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            bytes.push(b);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    // `/C:/Users/…` is a Windows drive path.
    let drive = text.as_bytes();
    if drive.len() >= 3 && drive[0] == b'/' && drive[1].is_ascii_alphabetic() && drive[2] == b':' {
        text.remove(0);
    }
    PathBuf::from(text)
}

/// The width and height a PNG's header states.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

/// A random (version 4) UUID.
pub fn new_id() -> Uuid {
    // `RandomState` is seeded from the system's random source; two hashers give 128 random bits.
    let half = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.finish()
    };
    let bits = (u128::from(half(1)) << 64) | u128::from(half(2));
    Uuid((bits & !(0xF << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62))
}

/// Writes `bytes` to a temporary file beside `path`, then renames it over `path`.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let partial = path.with_file_name(format!(".{name}.{:x}.partial", new_id().0 as u64));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_version_four_and_differ() {
        let (a, b) = (new_id(), new_id());
        assert_ne!(a, b);
        let text = a.to_string();
        assert_eq!(&text[14..15], "4");
        assert!("89AB".contains(&text[19..20]), "{text}");
    }

    #[test]
    fn file_urls_round_trip() {
        let path = Path::new("/Users/me/Movies/Loop ü #1.gif");
        let url = file_url(path, false);
        assert_eq!(url, "file:///Users/me/Movies/Loop%20%C3%BC%20%231.gif");
        assert_eq!(url_path(&url), path);
        assert_eq!(file_url(Path::new("/a/b.cornermarkvideo"), true), "file:///a/b.cornermarkvideo/");
        assert_eq!(url_path("file:///a/b.cornermarkvideo/"), Path::new("/a/b.cornermarkvideo"));
        assert_eq!(file_url(Path::new(r"C:\Users\me\x.mp4"), false), "file:///C:/Users/me/x.mp4");
        assert_eq!(url_path("file:///C:/Users/me/x.mp4"), Path::new("C:/Users/me/x.mp4"));
        assert_eq!(url_path("file://localhost/tmp/a"), Path::new("/tmp/a"));
    }

    #[test]
    fn png_sizes_come_from_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((640, 480)));
        assert_eq!(png_size(b"GIF89a"), None);
    }
}
