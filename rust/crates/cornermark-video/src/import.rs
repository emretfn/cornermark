//! A video file made into a project (Swift `VideoImport`). The video is copied into the new
//! package as it is, never encoded again, and the original is only read. A video from a file has
//! no pointer, click or key tracks: whatever was filmed is already in its picture.

use std::path::{Path, PathBuf};

use cornermark_core::project::{Origin, ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject};
use cornermark_platform::media;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The file is not an MP4 or QuickTime movie.
    NotAVideo,
    /// The file holds no picture to edit.
    NoPicture,
    /// The picture is stored turned, which the preview and the export would show on its side.
    Turned,
    /// The package could not be written.
    Write(String),
}

/// The extensions Swift's `VideoImport.types` (MPEG-4 and QuickTime movies) cover.
pub const EXTENSIONS: [&str; 3] = ["mp4", "m4v", "mov"];

pub fn can_import(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Writes `<save_folder>/<video name>.cornermarkvideo` (" 2", " 3" … when taken) and returns it
/// with its project.
pub fn make_project(video: &Path, save_folder: &Path) -> Result<(PathBuf, RecordingProject), ImportError> {
    if !can_import(video) {
        return Err(ImportError::NotAVideo);
    }
    let info = media::video_info(video).map_err(|_| ImportError::NoPicture)?;
    // Swift: the track's `preferredTransform` must be the identity (its scale and turn part).
    if video_matrix(video).is_some_and(|[a, b, c, d]| (a, b, c, d) != (1.0, 0.0, 0.0, 1.0)) {
        return Err(ImportError::Turned);
    }
    let duration = info.duration_ns as f64 / 1e9;
    if info.width < 1 || info.height < 1 || !duration.is_finite() || duration <= 0.0 {
        return Err(ImportError::NoPicture);
    }
    let base = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    std::fs::create_dir_all(save_folder).map_err(|e| ImportError::Write(e.to_string()))?;
    let ext = ProjectFile::PACKAGE_EXTENSION;
    let mut folder = save_folder.join(format!("{base}.{ext}"));
    let mut n = 2;
    while folder.exists() {
        folder = save_folder.join(format!("{base} {n}.{ext}"));
        n += 1;
    }
    let name = video.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let source = ProjectSource {
        video: name.clone(),
        pixel_width: i64::from(info.width),
        pixel_height: i64::from(info.height),
        point_width: f64::from(info.width),
        point_height: f64::from(info.height),
        fps: if info.nominal_fps > 0.0 { info.nominal_fps.round() as i64 } else { 30 },
        duration,
        origin: Origin::File,
        ..ProjectSource::default()
    };
    let project = RecordingProject::new(source, ProjectEvents::default(), ProjectEdits::default());
    std::fs::create_dir(&folder).map_err(|e| ImportError::Write(e.to_string()))?;
    let written = std::fs::copy(video, folder.join(&name)).and_then(|_| ProjectFile::write(&project, &folder));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(ImportError::Write(e.to_string()));
    }
    Ok((folder, project))
}

/// The first video track's matrix (`a`, `b`, `c`, `d` of its track header, AVFoundation's
/// `preferredTransform` without the shift), read from the file's `moov` box. `None` when the
/// file has no readable one.
fn video_matrix(path: &Path) -> Option<[f64; 4]> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut at = 0u64;
    // The top-level boxes, until `moov`; it is small, so it is read whole.
    while at + 8 <= len {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head[..8]).ok()?;
        let mut size = u64::from(u32::from_be_bytes(head[0..4].try_into().ok()?));
        let mut header = 8;
        if size == 1 {
            file.read_exact(&mut head[8..16]).ok()?;
            size = u64::from_be_bytes(head[8..16].try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = len - at;
        }
        if size < header {
            return None;
        }
        if &head[4..8] == b"moov" {
            let mut moov = vec![0u8; usize::try_from(size - header).ok()?];
            file.read_exact(&mut moov).ok()?;
            return boxes(&moov).filter(|(kind, _)| kind == b"trak").find_map(|(_, trak)| track_matrix(trak));
        }
        at += size;
    }
    None
}

/// A video track's header matrix; `None` for any other track.
fn track_matrix(trak: &[u8]) -> Option<[f64; 4]> {
    let mdia = boxes(trak).find(|(kind, _)| kind == b"mdia")?.1;
    let hdlr = boxes(mdia).find(|(kind, _)| kind == b"hdlr")?.1;
    if hdlr.get(8..12)? != b"vide" {
        return None;
    }
    let tkhd = boxes(trak).find(|(kind, _)| kind == b"tkhd")?.1;
    let times = if *tkhd.first()? == 1 { 32 } else { 20 };
    let m = 4 + times + 16;
    let fixed = |i: usize| -> Option<f64> {
        let v = i32::from_be_bytes(tkhd.get(m + i * 4..m + i * 4 + 4)?.try_into().ok()?);
        Some(f64::from(v) / 65536.0)
    };
    Some([fixed(0)?, fixed(1)?, fixed(3)?, fixed(4)?])
}

/// The boxes laid one after another in `data`: each one's type and contents.
fn boxes(data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let head = data.get(at..at + 8)?;
        let mut size = u32::from_be_bytes(head[0..4].try_into().ok()?) as usize;
        let mut header = 8;
        if size == 1 {
            size = usize::try_from(u64::from_be_bytes(data.get(at + 8..at + 16)?.try_into().ok()?)).ok()?;
            header = 16;
        } else if size == 0 {
            size = data.len() - at;
        }
        let body = data.get(at + header..at + size)?;
        let kind: [u8; 4] = head[4..8].try_into().ok()?;
        at += size;
        Some((kind, body))
    })
}
