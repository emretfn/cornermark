//! The app's links (Swift `URLCommand` in `AppAction.swift`): `cornermark://capture-area`,
//! `cornermark-dev://record?window=42&style=gif`, … parsed into the [`AppAction`] they ask for.
//!
//! The grammar is Swift's, unchanged (spec #64: no behaviour change, URL hardening is later work):
//! - the scheme must be the build's own (case-insensitive);
//! - the path is the host plus the path segments joined by `/`, looked up lowercased, so
//!   `cornermark://capture-area`, `cornermark:///capture-area` and `CORNERMARK://Capture-Area/` agree;
//! - a query key given twice keeps its first value; values are percent-decoded, `+` stays `+`.
//!
//! Links are untrusted input. A link that names a file must name an absolute path that exists;
//! a recording link must name its target, so a stray link never films the screen.

use std::path::{Path, PathBuf};

use cornermark_core::geometry::Rect;
use cornermark_core::grid_position::GridPosition;

use crate::actions::{self, ActionId};

/// What a capture tile, shortcut or link starts (Swift `CaptureMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    Area,
    Window,
    Fullscreen,
    AllInOne,
    PreviousArea,
    Timed {
        seconds: i64,
    },
    Scrolling,
    /// The recording overlay: an area, a window or a display, then how to record it.
    Recording,
}

/// What a recording becomes (Swift `RecordingStyle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingStyle {
    /// One finished video with the pointer in the picture.
    Video,
    /// A project whose pointer and edits stay changeable.
    Editing,
    /// One animated GIF.
    Gif,
}

impl RecordingStyle {
    fn from_raw(raw: &str) -> Option<RecordingStyle> {
        match raw {
            "video" => Some(RecordingStyle::Video),
            "editing" => Some(RecordingStyle::Editing),
            "gif" => Some(RecordingStyle::Gif),
            _ => None,
        }
    }
}

/// What a recording films (Swift `RecordingTarget`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecordingTarget {
    /// A window by its window number.
    Window(u32),
    /// A nil display means the one holding the area, else the main display. A nil area means the whole display.
    Display { display: Option<u32>, area: Option<Rect> },
}

/// What the recording controls do to a recording under way (Swift `RecordingControl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingControl {
    Pause,
    Resume,
    Restart,
    Discard,
}

/// The camera bubble's shape (Swift `CameraBubble.Shape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraShape {
    Circle,
    Square,
    Rectangle,
}

/// The camera bubble's size (Swift `CameraBubble.Size`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraSize {
    Small,
    Medium,
    Large,
}

impl CameraShape {
    pub const ALL: [CameraShape; 3] = [CameraShape::Circle, CameraShape::Square, CameraShape::Rectangle];
    pub const fn raw(self) -> &'static str {
        match self {
            CameraShape::Circle => "circle",
            CameraShape::Square => "square",
            CameraShape::Rectangle => "rectangle",
        }
    }
}

impl CameraSize {
    pub const ALL: [CameraSize; 3] = [CameraSize::Small, CameraSize::Medium, CameraSize::Large];
    pub const fn raw(self) -> &'static str {
        match self {
            CameraSize::Small => "small",
            CameraSize::Medium => "medium",
            CameraSize::Large => "large",
        }
    }
}

/// `full-screen=on|off|toggle` (Swift `CameraChange.FullScreen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullScreen {
    On,
    Off,
    Toggle,
}

/// A change to the recording's camera bubble (Swift `CameraChange`). `None` leaves a property as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraChange {
    pub shape: Option<CameraShape>,
    pub size: Option<CameraSize>,
    pub corner: Option<GridPosition>,
    pub mirrored: Option<bool>,
    pub full_screen: Option<FullScreen>,
}

impl CameraChange {
    /// What `record/camera` alone and a click on the bubble do.
    pub const TOGGLE_FULL_SCREEN: CameraChange =
        CameraChange { shape: None, size: None, corner: None, mirrored: None, full_screen: Some(FullScreen::Toggle) };
}

/// One user intent (Swift `AppAction`). Quit has no link.
#[derive(Clone, Debug, PartialEq)]
pub enum AppAction {
    Capture(CaptureMode),
    CaptureOcr,
    OpenHistory,
    OpenSettings,
    CheckForUpdates,
    WhatsNew,
    RestoreLastOverlay,
    HideOverlays,
    /// An image, or a video that opens as a new project.
    OpenFile(PathBuf),
    StartRecording(RecordingTarget, RecordingStyle),
    StopRecording,
    ControlRecording(RecordingControl),
    ChangeCamera(CameraChange),
    OpenRecordingTestWindow,
    /// A scripted instance shows the editor for a project as its test window and plays a scene in it while it is recorded.
    FilmVideoEditor {
        folder: PathBuf,
        scene: String,
    },
    OpenRecording(PathBuf),
    ExportRecording(PathBuf),
}

/// Why a link was refused (Swift `URLCommandError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UrlCommandError {
    WrongScheme,
    MissingPath,
    UnknownPath(String),
    InvalidFile(String),
    InvalidRecording(String),
    InvalidProject(String),
}

impl std::fmt::Display for UrlCommandError {
    /// Swift's `String(describing:)`, which the "ignored URL" log line carries.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UrlCommandError::WrongScheme => f.write_str("wrongScheme"),
            UrlCommandError::MissingPath => f.write_str("missingPath"),
            UrlCommandError::UnknownPath(v) => write!(f, "unknownPath({v:?})"),
            UrlCommandError::InvalidFile(v) => write!(f, "invalidFile({v:?})"),
            UrlCommandError::InvalidRecording(v) => write!(f, "invalidRecording({v:?})"),
            UrlCommandError::InvalidProject(v) => write!(f, "invalidProject({v:?})"),
        }
    }
}

impl AppAction {
    /// The action for a menu item or shortcut (Swift `AppAction.make`); `None` for the actions
    /// that need a link's arguments (open, record, edit recording) and for Quit, which is no
    /// `AppAction` here.
    pub fn make(id: ActionId, timer_seconds: i64) -> Option<AppAction> {
        Some(match id {
            ActionId::AllInOne => AppAction::Capture(CaptureMode::AllInOne),
            ActionId::Area => AppAction::Capture(CaptureMode::Area),
            ActionId::Window => AppAction::Capture(CaptureMode::Window),
            ActionId::Fullscreen => AppAction::Capture(CaptureMode::Fullscreen),
            ActionId::PreviousArea => AppAction::Capture(CaptureMode::PreviousArea),
            ActionId::Scrolling => AppAction::Capture(CaptureMode::Scrolling),
            ActionId::Timer => AppAction::Capture(CaptureMode::Timed { seconds: timer_seconds }),
            ActionId::RecordScreen => AppAction::Capture(CaptureMode::Recording),
            ActionId::Ocr => AppAction::CaptureOcr,
            ActionId::History => AppAction::OpenHistory,
            ActionId::Settings => AppAction::OpenSettings,
            ActionId::CheckForUpdates => AppAction::CheckForUpdates,
            ActionId::WhatsNew => AppAction::WhatsNew,
            ActionId::RestoreOverlay => AppAction::RestoreLastOverlay,
            ActionId::HideOverlays => AppAction::HideOverlays,
            ActionId::StopRecording => AppAction::StopRecording,
            ActionId::RecordTestWindow => AppAction::OpenRecordingTestWindow,
            ActionId::PauseRecording => AppAction::ControlRecording(RecordingControl::Pause),
            ActionId::ResumeRecording => AppAction::ControlRecording(RecordingControl::Resume),
            ActionId::RestartRecording => AppAction::ControlRecording(RecordingControl::Restart),
            ActionId::DiscardRecording => AppAction::ControlRecording(RecordingControl::Discard),
            ActionId::RecordingCamera => AppAction::ChangeCamera(CameraChange::TOGGLE_FULL_SCREEN),
            ActionId::OpenFile | ActionId::Record | ActionId::EditRecording | ActionId::Quit => return None,
        })
    }
}

/// Parses `link` for a build whose scheme is `scheme`. `timer_seconds` is the Settings timer, used
/// by `timer` without `seconds`. Links that name files are checked against the file system.
pub fn parse(link: &str, scheme: &str, timer_seconds: i64) -> Result<AppAction, UrlCommandError> {
    let url = Url::split(link);
    if !url.scheme.is_some_and(|s| s.eq_ignore_ascii_case(scheme)) {
        return Err(UrlCommandError::WrongScheme);
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(host) = url.host.filter(|h| !h.is_empty()) {
        parts.push(percent_decode(host));
    }
    parts.extend(url.path.split('/').filter(|s| !s.is_empty()).map(percent_decode));
    let raw_path = parts.join("/");
    if raw_path.is_empty() {
        return Err(UrlCommandError::MissingPath);
    }
    let lowered = raw_path.to_lowercase();
    let Some(spec) = actions::specs().iter().find(|s| s.url_path == Some(lowered.as_str())) else {
        return Err(UrlCommandError::UnknownPath(raw_path));
    };
    let query = Query::parse(url.query);

    match spec.id {
        ActionId::OpenFile => {
            let path = query.get("path").filter(|p| !p.is_empty()).ok_or(UrlCommandError::MissingPath)?;
            if let Ok(folder) = validated_project_folder(path) {
                return Ok(AppAction::OpenRecording(folder));
            }
            if let Ok(video) = validated_video(path) {
                return Ok(AppAction::OpenFile(video));
            }
            validated_image(path).map(AppAction::OpenFile)
        }
        ActionId::EditRecording => {
            let path = query.get("path").filter(|p| !p.is_empty()).ok_or(UrlCommandError::MissingPath)?;
            let folder = validated_project_folder(path)?;
            Ok(if query.get("export") == Some("1") { AppAction::ExportRecording(folder) } else { AppAction::OpenRecording(folder) })
        }
        ActionId::RecordTestWindow if query.get("editor").is_some() => {
            let folder = validated_project_folder(query.get("editor").unwrap_or_default())?;
            Ok(AppAction::FilmVideoEditor { folder, scene: query.get("scene").unwrap_or_default().to_owned() })
        }
        ActionId::Record => {
            // A link records for editing unless it asks otherwise, which keeps older links meaning what they did.
            let style = match query.get("style") {
                None => RecordingStyle::Editing,
                Some(raw) => RecordingStyle::from_raw(raw).ok_or_else(|| invalid_recording("style"))?,
            };
            recording_target(&query).map(|t| AppAction::StartRecording(t, style))
        }
        ActionId::RecordingCamera => camera_change(&query).map(AppAction::ChangeCamera),
        id => {
            let seconds = query.get("seconds").and_then(swift_int).map_or(timer_seconds, |s| s.clamp(1, 60));
            AppAction::make(id, seconds).ok_or(UrlCommandError::UnknownPath(raw_path))
        }
    }
}

fn invalid_recording(reason: &str) -> UrlCommandError {
    UrlCommandError::InvalidRecording(reason.to_owned())
}

/// `window=<id>` films one window; `display=<id>`, or `x`, `y`, `width` and `height`, or both, film
/// a display or an area of it. A link that names no target is refused.
fn recording_target(query: &Query) -> Result<RecordingTarget, UrlCommandError> {
    const AREA_KEYS: [&str; 4] = ["x", "y", "width", "height"];
    let named = AREA_KEYS.iter().filter(|k| query.get(k).is_some()).count();
    if let Some(window) = query.get("window") {
        if query.get("display").is_some() || named > 0 {
            return Err(invalid_recording("window excludes display and area"));
        }
        return match swift_u32(window) {
            Some(id) if id != 0 => Ok(RecordingTarget::Window(id)),
            _ => Err(invalid_recording("window")),
        };
    }
    let mut area = None;
    if named > 0 {
        let values: Vec<Option<f64>> = AREA_KEYS.iter().map(|k| query.get(k).and_then(swift_double)).collect();
        let finite = values.iter().all(|v| v.is_some_and(f64::is_finite));
        match (named, finite, values.as_slice()) {
            (4, true, &[Some(x), Some(y), Some(w), Some(h)]) if w > 0.0 && h > 0.0 => area = Some(Rect::new(x, y, w, h)),
            _ => return Err(invalid_recording("area needs x, y, width and height, with a positive size")),
        }
    }
    let mut display = None;
    if let Some(raw) = query.get("display") {
        match swift_u32(raw) {
            Some(id) if id != 0 => display = Some(id),
            _ => return Err(invalid_recording("display")),
        }
    }
    if display.is_none() && area.is_none() {
        return Err(invalid_recording("name a window, a display or an area"));
    }
    Ok(RecordingTarget::Display { display, area })
}

/// `record/camera` alone toggles full screen, as a click on the bubble does. `shape`, `size`,
/// `corner` (a corner only), `mirror` (`0` or `1`) and `full-screen` (`on`, `off`, `toggle`) change the rest.
fn camera_change(query: &Query) -> Result<CameraChange, UrlCommandError> {
    fn value<T: Copy>(query: &Query, key: &str, all: &[T], raw: fn(T) -> &'static str) -> Result<Option<T>, UrlCommandError> {
        match query.get(key) {
            None => Ok(None),
            Some(v) => all.iter().copied().find(|t| raw(*t) == v).map(Some).ok_or_else(|| invalid_recording(&format!("camera {key}"))),
        }
    }
    let mut change = CameraChange {
        shape: value(query, "shape", &CameraShape::ALL, CameraShape::raw)?,
        size: value(query, "size", &CameraSize::ALL, CameraSize::raw)?,
        corner: value(query, "corner", GridPosition::ALL, GridPosition::raw)?,
        ..CameraChange::default()
    };
    // A recording starts and snaps in a corner; the other cells of the grid are the video editor's.
    if change.corner.is_some_and(|c| !GridPosition::CORNERS.contains(&c)) {
        return Err(invalid_recording("camera corner"));
    }
    change.full_screen = value(query, "full-screen", &[FullScreen::On, FullScreen::Off, FullScreen::Toggle], |f| match f {
        FullScreen::On => "on",
        FullScreen::Off => "off",
        FullScreen::Toggle => "toggle",
    })?;
    if let Some(raw) = query.get("mirror") {
        if raw != "0" && raw != "1" {
            return Err(invalid_recording("camera mirror"));
        }
        change.mirrored = Some(raw == "1");
    }
    if change == CameraChange::default() {
        change.full_screen = Some(FullScreen::Toggle);
    }
    Ok(change)
}

// MARK: Files

/// The file name of a recording project's description inside its folder (Swift `RecordingProjectFile.projectName`).
pub const PROJECT_FILE: &str = "project.json";

/// Whether a link's path counts as absolute: a leading `/`, as in Swift; on Windows also a drive
/// or UNC path (`C:\…`), which Swift never sees (docs/windows-deviations.md).
fn is_absolute(raw: &str) -> bool {
    raw.starts_with('/') || (cfg!(windows) && Path::new(raw).is_absolute())
}

/// Swift's `standardizedFileURL.resolvingSymlinksInPath()` for a path that must exist.
fn resolve(raw: &str) -> Option<PathBuf> {
    let p = std::fs::canonicalize(raw).ok()?;
    // Windows answers with a verbatim `\\?\C:\…` path; keep the form people write.
    #[cfg(windows)]
    let p = match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    };
    Some(p)
}

/// A recording's project folder: an absolute path to a folder that holds `project.json`.
pub fn validated_project_folder(raw: &str) -> Result<PathBuf, UrlCommandError> {
    let refuse = || UrlCommandError::InvalidProject(raw.to_owned());
    if !is_absolute(raw) {
        return Err(refuse());
    }
    let folder = resolve(raw).ok_or_else(refuse)?;
    if folder.is_dir() && folder.join(PROJECT_FILE).exists() { Ok(folder) } else { Err(refuse()) }
}

/// An absolute path to an MP4 or QuickTime file, which opens as a new project (Swift `VideoImport.canImport`).
pub fn validated_video(raw: &str) -> Result<PathBuf, UrlCommandError> {
    let refuse = || UrlCommandError::InvalidFile(raw.to_owned());
    if !is_absolute(raw) {
        return Err(refuse());
    }
    let file = resolve(raw).ok_or_else(refuse)?;
    if has_extension(&file, VIDEO_EXTENSIONS) && file.is_file() { Ok(file) } else { Err(refuse()) }
}

/// An absolute path or a `file://` URL to an image file.
pub fn validated_image(raw: &str) -> Result<PathBuf, UrlCommandError> {
    let path = if let Some(rest) = raw.strip_prefix("file://") {
        // URL.path: whatever follows the authority, percent-decoded.
        let path = percent_decode(rest.find('/').map_or("", |i| &rest[i..]));
        let path = path.split(['?', '#']).next().unwrap_or_default().to_owned();
        #[cfg(windows)]
        let path = if path.len() > 2 && path.as_bytes()[2] == b':' { path[1..].to_owned() } else { path };
        if path.is_empty() {
            return Err(UrlCommandError::InvalidFile(raw.to_owned()));
        }
        path
    } else if is_absolute(raw) {
        raw.to_owned()
    } else {
        return Err(UrlCommandError::InvalidFile(raw.to_owned()));
    };
    match resolve(&path) {
        Some(file) if file.is_file() && has_extension(&file, IMAGE_EXTENSIONS) => Ok(file),
        _ => Err(UrlCommandError::InvalidFile(path)),
    }
}

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Extensions whose type conforms to `public.mpeg-4` or `com.apple.quicktime-movie` on macOS 26.
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "mov", "qt"];

/// Extensions whose type conforms to `public.image` on macOS 26 (asked of `UTType(filenameExtension:)`).
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "heic", "heics", "heif", "hif", "avif", "gif", "tif", "tiff", "bmp", "dib", "ico", "icns", "webp", "psd",
    "tga", "jp2", "j2k", "jpf", "jpx", "jxl", "svg", "svgz", "pict", "pct", "pic", "sgi", "exr", "hdr", "dng", "cr2", "cr3", "nef", "nrw",
    "arw", "srf", "sr2", "orf", "raf", "rw2", "pef", "raw", "3fr", "erf", "mrw", "srw", "dcr", "mos", "rwl", "iiq", "fff", "pbm", "pgm",
    "ppm", "xbm", "astc", "ktx", "dds", "pvr", "qtif", "qti", "fpx", "mpo", "ai",
];

// MARK: URL pieces

/// A debug build's `<scheme>://debug/<name>?…` link, cut as `URLComponents` cuts it: the name
/// after `debug/` and the query items (first value of a key wins). `None` for any other link.
pub(crate) fn debug_link(link: &str) -> Option<(String, Vec<(String, String)>)> {
    let url = Url::split(link);
    if !url.host.is_some_and(|h| h.eq_ignore_ascii_case("debug")) {
        return None;
    }
    let query = Query::parse(url.query);
    Some((url.path.trim_start_matches('/').to_owned(), query.0))
}

/// A link cut the way Foundation's `URLComponents` cuts it.
struct Url<'a> {
    scheme: Option<&'a str>,
    host: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
}

impl<'a> Url<'a> {
    fn split(link: &'a str) -> Url<'a> {
        let link = link.split('#').next().unwrap_or_default();
        let (scheme, rest) = match link.split_once(':') {
            Some((s, rest)) if is_scheme(s) => (Some(s), rest),
            _ => (None, link),
        };
        let (rest, query) = match rest.split_once('?') {
            Some((r, q)) => (r, Some(q)),
            None => (rest, None),
        };
        let (host, path) = match rest.strip_prefix("//") {
            Some(after) => {
                let (authority, path) = after.find('/').map_or((after, ""), |i| (&after[..i], &after[i..]));
                let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
                let host = match host.rsplit_once(':') {
                    Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
                    _ => host,
                };
                (Some(host), path)
            }
            None => (None, rest),
        };
        Url { scheme, host, path, query }
    }
}

fn is_scheme(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic()) && bytes.all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
}

/// Query items in order; `get` answers with the first value of a key (Swift's `uniquingKeysWith: { a, _ in a }`).
struct Query(Vec<(String, String)>);

impl Query {
    fn parse(query: Option<&str>) -> Query {
        let Some(query) = query else { return Query(Vec::new()) };
        Query(
            query
                .split('&')
                .map(|item| match item.split_once('=') {
                    Some((k, v)) => (percent_decode(k), percent_decode(v)),
                    None => (percent_decode(item), String::new()),
                })
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Swift `Int(String)`: an optional sign and decimal digits, nothing else.
fn swift_int(s: &str) -> Option<i64> {
    s.parse().ok()
}

/// Swift `UInt32(String)`.
fn swift_u32(s: &str) -> Option<u32> {
    s.parse().ok()
}

/// Swift `Double(String)` (strtod without surrounding space). Hex floats, which Swift also reads,
/// are refused here; no recording link uses them.
fn swift_double(s: &str) -> Option<f64> {
    s.parse().ok()
}
