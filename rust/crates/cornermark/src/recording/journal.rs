//! Crash recovery for recordings (Swift `RecordingJournal`, `RecordingRecovery`).
//!
//! One small file per recording in progress, `<id>.json` in the journal folder, written as soon as
//! the recorder has started and removed when it ends. A file still there at launch belongs to a
//! recording the app never finished, because it crashed or was killed: [`recover`] turns what it
//! filmed into a finished recording. The writer closes a fragment every second (macOS), so the file
//! holds every frame up to its last full second; rewriting it without fragments gives a file any
//! player reads. A project gets its `project.json` back with an empty pointer track (the track was
//! only in memory), a GIF is made from the rewritten video, and a video gets back the sound still
//! hidden beside it. A crash before the first frame leaves no frames, which is reported as missing
//! or unreadable, so the entry is dropped with a log line.
//!
//! The Swift app and the port read each other's journal: the same folder, the same keys
//! (`fixtures/golden/recording-project/journal.json`). Windows writes no fragments, so a recording
//! cut off there is unreadable and dropped (docs/windows-deviations.md).

use std::path::{Path, PathBuf};

use cornermark_core::capture_store::{RecordedVideo, VideoFormat, new_id, url_path};
use cornermark_core::document::{CaptureKind, Uuid};
use cornermark_core::document_json::swift_double;
use cornermark_core::geometry::Rect;
use cornermark_core::project::{ProjectEvents, ProjectEdits, ProjectFile, ProjectSource, RecordingProject};
use cornermark_record::TrackKind;
use serde_json::Value;

/// One recording in progress (Swift `RecordingJournal.Entry`).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: Uuid,
    /// The MP4 file, the project folder or the GIF file.
    pub location: PathBuf,
    pub format: VideoFormat,
    pub kind: CaptureKind,
    /// The filmed area in points, which a project's pointer track is measured in.
    pub point_width: f64,
    pub point_height: f64,
}

impl Entry {
    /// The recording as history knows it, with no length yet.
    pub fn video(&self) -> RecordedVideo {
        RecordedVideo::at(&self.location, self.format, 0.0)
    }

    /// The entry's file as Foundation's `JSONEncoder()` writes it (compact, slashes escaped; Swift's
    /// key order is a hash order, so the keys are sorted here).
    pub fn to_json(&self) -> String {
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default().replace('/', "\\/");
        format!(
            "{{\"format\":{},\"id\":{},\"kind\":{},\"location\":{},\"pointHeight\":{},\"pointWidth\":{}}}",
            quote(self.format.raw()),
            quote(&self.id.to_string()),
            quote(self.kind.raw()),
            quote(&self.video().location),
            swift_double(self.point_height),
            swift_double(self.point_width)
        )
    }

    /// Reads an entry as Swift's synthesized `Decodable` does: every key must be there.
    pub fn from_json(bytes: &[u8]) -> Option<Entry> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let m = v.as_object()?;
        let text = |k: &str| m.get(k).and_then(Value::as_str);
        Some(Entry {
            id: Uuid::parse(text("id")?)?,
            location: url_path(text("location")?),
            format: VideoFormat::from_raw(text("format")?)?,
            kind: CaptureKind::from_raw(text("kind")?)?,
            point_width: m.get("pointWidth")?.as_f64()?,
            point_height: m.get("pointHeight")?.as_f64()?,
        })
    }
}

/// The journal folder (Swift `RecordingJournal`).
#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    pub folder: PathBuf,
}

impl Journal {
    pub fn new(folder: impl Into<PathBuf>) -> Journal {
        Journal { folder: folder.into() }
    }

    /// `…/Application Support/<app>/Unfinished Recordings` (the Swift app's folder, so either app
    /// recovers the other's recordings); `<root>/unfinished` in an isolated debug instance.
    pub fn live(id: crate::identity::Identity) -> Option<Journal> {
        let settings = crate::settings::location(id)?;
        if crate::recording::audio::isolated()
            && let Some(root) = std::env::var_os(crate::settings::ISOLATED_ROOT)
        {
            return Some(Journal::new(PathBuf::from(root).join("unfinished")));
        }
        Some(Journal::new(settings.parent()?.join("Unfinished Recordings")))
    }

    fn file(&self, entry: &Entry) -> PathBuf {
        self.folder.join(format!("{}.json", entry.id))
    }

    /// Notes a recording that has started. `None` (and a log line) when the note cannot be written.
    pub fn open(&self, location: &Path, format: VideoFormat, kind: CaptureKind, area: Rect) -> Option<Entry> {
        let entry = Entry {
            id: new_id(),
            location: location.to_path_buf(),
            format,
            kind,
            point_width: area.width(),
            point_height: area.height(),
        };
        let written = std::fs::create_dir_all(&self.folder).and_then(|()| {
            let path = self.file(&entry);
            let temporary = path.with_extension("json.tmp");
            std::fs::write(&temporary, entry.to_json())?;
            std::fs::rename(&temporary, &path)
        });
        match written {
            Ok(()) => Some(entry),
            Err(e) => {
                eprintln!("cornermark: recording journal not written: {e}");
                None
            }
        }
    }

    pub fn close(&self, entry: &Entry) {
        let _ = std::fs::remove_file(self.file(entry));
    }

    /// Every entry that reads, by file name. A damaged file is skipped.
    pub fn entries(&self) -> Vec<Entry> {
        let Ok(dir) = std::fs::read_dir(&self.folder) else { return Vec::new() };
        let mut files: Vec<PathBuf> =
            dir.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        files.iter().filter_map(|p| std::fs::read(p).ok()).filter_map(|b| Entry::from_json(&b)).collect()
    }
}

/// Why a cut-off recording could not be finished (Swift `RecordingRecovery.Failure`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Missing,
    Unreadable,
    Export(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Missing => f.write_str("the file is gone"),
            Failure::Unreadable => f.write_str("the file holds no frames"),
            Failure::Export(m) => write!(f, "rewrite failed: {m}"),
        }
    }
}

/// A recording recovery finished (Swift `FinishedRecording`).
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub location: PathBuf,
    pub format: VideoFormat,
    pub duration: f64,
    pub pixel_size: (u32, u32),
    pub kind: CaptureKind,
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Turns the file of a recording that was cut off into a finished one (Swift
/// `RecordingRecovery.finish`). Safe to run again on a file it already finished.
pub fn recover(entry: &Entry, convert: &crate::recording::gif::Convert) -> Result<Finished, Failure> {
    let film = entry.video().film();
    if !film.exists() {
        return Err(Failure::Missing);
    }
    let info = cornermark_platform::media::video_info(&film).map_err(|_| Failure::Unreadable)?;
    if info.duration_ns <= 0 {
        return Err(Failure::Unreadable);
    }
    let size = (info.width, info.height);
    let fps = info.nominal_fps.round() as i64;
    let rewritten = film.with_file_name(format!(".recovering-{}", name(&film)));
    let _ = std::fs::remove_file(&rewritten);
    if let Err(e) = cornermark_platform::media::remux(&film, &rewritten) {
        let _ = std::fs::remove_file(&rewritten);
        return Err(Failure::Export(e.to_string()));
    }
    std::fs::rename(&rewritten, &film).map_err(|e| Failure::Export(e.to_string()))?;
    let seconds = cornermark_platform::media::video_info(&film).map_or(info.duration_ns, |i| i.duration_ns) as f64 / 1e9;

    match entry.format {
        VideoFormat::Video => mix_hidden_sound(&film, seconds),
        VideoFormat::Gif => {
            return match crate::recording::gif::finish_gif(convert, &entry.location) {
                crate::recording::gif::Finished::Gif(made) => Ok(Finished {
                    location: entry.location.clone(),
                    format: VideoFormat::Gif,
                    duration: made.duration,
                    pixel_size: (made.width, made.height),
                    kind: entry.kind,
                }),
                crate::recording::gif::Finished::KeptVideo { path, duration, pixel_size } => {
                    Ok(Finished { location: path, format: VideoFormat::Video, duration, pixel_size, kind: entry.kind })
                }
                crate::recording::gif::Finished::Lost => Err(Failure::Export("the GIF and its video are gone".into())),
            };
        }
        VideoFormat::Project => {
            let project = RecordingProject::new(
                ProjectSource {
                    video: name(&film),
                    pixel_width: i64::from(size.0),
                    pixel_height: i64::from(size.1),
                    point_width: entry.point_width,
                    point_height: entry.point_height,
                    fps,
                    duration: seconds,
                    ..ProjectSource::default()
                },
                ProjectEvents::default(),
                ProjectEdits::default(),
            );
            ProjectFile::write(&project, &entry.location).map_err(|e| Failure::Export(e.to_string()))?;
        }
    }
    Ok(Finished { location: entry.location.clone(), format: entry.format, duration: seconds, pixel_size: size, kind: entry.kind })
}

/// Mixes the sound files a video recording left hidden beside it into the video, as recorded with
/// no Voice cleanup, then removes them. When they cannot be mixed the video stays silent and the
/// sound files are kept beside it, with their paths logged, so no sound is lost.
fn mix_hidden_sound(film: &Path, seconds: f64) {
    let mixed = crate::recording::audio::mixing_file(film);
    let sound: Vec<PathBuf> = [TrackKind::Microphone, TrackKind::System]
        .into_iter()
        .map(|k| crate::recording::audio::track_file(k, film))
        .filter(|p| p.exists())
        .collect();
    if sound.is_empty() {
        let _ = std::fs::remove_file(&mixed);
        return;
    }
    let keep = |files: &[PathBuf], e: &dyn std::fmt::Display| {
        let kept = files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
        eprintln!("cornermark: recording recovered without its sound file={}, kept {kept}: {e}", name(film));
    };
    if let Err(e) = cornermark_record::mix::mux(film, &sound, seconds, &mixed) {
        let _ = std::fs::remove_file(&mixed);
        return keep(&sound, &e);
    }
    if let Err(e) = std::fs::rename(&mixed, film) {
        let mut files = sound.clone();
        files.push(mixed);
        return keep(&files, &e);
    }
    for f in &sound {
        let _ = std::fs::remove_file(f);
    }
    eprintln!("cornermark: recording recovered its sound file={} tracks={}", name(film), sound.len());
}
