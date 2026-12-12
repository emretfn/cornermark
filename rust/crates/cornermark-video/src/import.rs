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
