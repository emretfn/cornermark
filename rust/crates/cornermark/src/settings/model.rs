//! Everything the user can configure (Swift `Settings.swift`), kept as one JSON value in the
//! Swift app's exact shape: the same keys, raw values and defaults, so the migration (M1) copies
//! the Swift app's `cornermark.settings` value across as it is.
//!
//! Reading is per key, as Swift's: a missing or wrongly typed key takes its default, unknown keys
//! are dropped, and the result is [`Settings::normalized`]. Nothing here touches the OS.

use std::collections::{BTreeMap, BTreeSet};

use cornermark_core::grid_position::GridPosition;
use cornermark_l10n::Language;
use serde_json::{Map, Value, json};

use crate::actions::{self, ActionId, HotKey, Shortcuts};

/// A string enum with the Swift raw values, in Swift's `allCases` order.
macro_rules! raw_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $raw:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }

        impl $name {
            /// Every case, in Swift's order (the order a popup lists them in).
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The Swift raw value, as stored.
            pub const fn raw(self) -> &'static str {
                match self { $($name::$variant => $raw),+ }
            }

            pub fn from_raw(raw: &str) -> Option<$name> {
                match raw { $($raw => Some($name::$variant),)+ _ => None }
            }

            /// Its place in [`Self::ALL`].
            pub fn index(self) -> usize {
                Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
            }
        }
    };
}

raw_enum!(
    /// The saved image's format (Swift `SaveFormat`).
    SaveFormat { Png => "png", Jpeg => "jpeg" }
);
raw_enum!(
    /// Where Quick Access cards stack (Swift `ScreenCorner`).
    ScreenCorner { BottomRight => "bottomRight", BottomLeft => "bottomLeft", TopRight => "topRight", TopLeft => "topLeft" }
);
raw_enum!(
    /// The three sizes cards, rings, badges and the camera bubble come in.
    Size3 { Small => "small", Medium => "medium", Large => "large" }
);
raw_enum!(
    /// Swift `VideoQuality`.
    VideoQuality { High => "high", Medium => "medium", Low => "low" }
);
raw_enum!(
    /// Swift `PixelDensity`.
    PixelDensity { Retina => "retina", Standard => "standard" }
);
raw_enum!(
    /// The largest frame a recording may have (Swift `SizeLimit`).
    SizeLimit { None => "none", Uhd => "uhd", Qhd => "qhd", FullHd => "fullHD", Hd => "hd" }
);
raw_enum!(
    /// Swift `ClickHighlight.Color`.
    ClickColor { Lemon => "lemon", White => "white", Orange => "orange", Red => "red", Green => "green" }
);
raw_enum!(
    /// Swift `ClickHighlight.Style`.
    ClickStyle { Outline => "outline", Filled => "filled" }
);
raw_enum!(
    /// Which keys the keystroke badge shows (Swift `KeystrokeDisplay.Keys`).
    KeystrokeKeys { Shortcuts => "shortcuts", All => "all" }
);
raw_enum!(
    /// Swift `KeystrokeDisplay.Theme`.
    BadgeTheme { Dark => "dark", Light => "light" }
);
raw_enum!(
    /// Swift `CameraBubble.Shape`.
    CameraShape { Circle => "circle", Square => "square", Rectangle => "rectangle" }
);

/// What happens after a capture (Swift `AfterCapture`, an option set stored as its bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AfterCapture(pub i64);

impl AfterCapture {
    pub const SHOW_OVERLAY: AfterCapture = AfterCapture(1);
    pub const COPY: AfterCapture = AfterCapture(2);
    pub const SAVE: AfterCapture = AfterCapture(4);
    pub const OPEN_EDITOR: AfterCapture = AfterCapture(8);

    pub fn contains(self, flag: AfterCapture) -> bool {
        self.0 & flag.0 == flag.0
    }

    pub fn set(&mut self, flag: AfterCapture, on: bool) {
        if on { self.0 |= flag.0 } else { self.0 &= !flag.0 }
    }
}

/// Swift `ClickHighlight`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickHighlight {
    pub is_visible: bool,
    pub color: ClickColor,
    pub style: ClickStyle,
    pub size: Size3,
    pub animates: bool,
}

impl Default for ClickHighlight {
    fn default() -> Self {
        ClickHighlight { is_visible: false, color: ClickColor::Lemon, style: ClickStyle::Outline, size: Size3::Medium, animates: true }
    }
}

/// Swift `KeystrokeDisplay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeystrokeDisplay {
    pub is_visible: bool,
    pub keys: KeystrokeKeys,
    pub position: GridPosition,
    pub size: Size3,
    pub theme: BadgeTheme,
}

impl KeystrokeDisplay {
    /// The places the Recording pane offers (Swift `KeystrokeDisplay.panePositions`).
    pub const PANE_POSITIONS: [GridPosition; 4] =
        [GridPosition::BottomCenter, GridPosition::BottomLeft, GridPosition::BottomRight, GridPosition::TopCenter];
}

impl Default for KeystrokeDisplay {
    fn default() -> Self {
        KeystrokeDisplay {
            is_visible: false,
            keys: KeystrokeKeys::Shortcuts,
            position: GridPosition::BottomCenter,
            size: Size3::Medium,
            theme: BadgeTheme::Dark,
        }
    }
}

/// The camera bubble's settings (Swift `CameraBubble`; settings never keep full-screen spans).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraBubble {
    pub is_visible: bool,
    pub shape: CameraShape,
    pub size: Size3,
    pub position: GridPosition,
    pub is_mirrored: bool,
}

impl CameraBubble {
    /// The places the Camera pane offers (Swift `CameraBubble.paneCorners`).
    pub const PANE_CORNERS: [GridPosition; 4] =
        [GridPosition::BottomLeft, GridPosition::BottomRight, GridPosition::TopLeft, GridPosition::TopRight];
}

/// Swift `CameraBubble()`: visible. Recording settings start it hidden; a stored bubble that
/// leaves `isVisible` out reads as visible, as in Swift.
impl Default for CameraBubble {
    fn default() -> Self {
        CameraBubble {
            is_visible: true,
            shape: CameraShape::Circle,
            size: Size3::Medium,
            position: GridPosition::BottomLeft,
            is_mirrored: true,
        }
    }
}

/// What a recording hears (Swift `AudioPreferences`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioPreferences {
    pub microphone: bool,
    /// `None` records from the system's default input.
    pub microphone_id: Option<String>,
    pub mono: bool,
    pub voice_cleanup: bool,
    pub system_audio: bool,
}

impl Default for AudioPreferences {
    fn default() -> Self {
        AudioPreferences { microphone: false, microphone_id: None, mono: true, voice_cleanup: true, system_audio: false }
    }
}

/// How recordings are made (Swift `RecordingPreferences`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingPreferences {
    pub fps: i64,
    pub quality: VideoQuality,
    pub density: PixelDensity,
    pub limit: SizeLimit,
    pub show_cursor: bool,
    pub show_quick_access: bool,
    pub countdown: i64,
    pub dim_outside: bool,
    pub hide_desktop_icons: bool,
    pub hide_notifications: bool,
    pub clicks: ClickHighlight,
    pub keystrokes: KeystrokeDisplay,
    pub camera: CameraBubble,
    pub audio: AudioPreferences,
}

impl RecordingPreferences {
    /// Swift `RecordingQuickOptions.fpsChoices`.
    pub const FPS_CHOICES: [i64; 2] = [30, 60];
    /// Swift `RecordingQuickOptions.countdownChoices`.
    pub const COUNTDOWN_CHOICES: [i64; 4] = [0, 3, 5, 10];

    /// A frame rate or countdown that is not offered becomes the nearest one that is (the first
    /// of two equally near).
    pub fn normalized(mut self) -> RecordingPreferences {
        self.fps = nearest(&Self::FPS_CHOICES, self.fps);
        self.countdown = nearest(&Self::COUNTDOWN_CHOICES, self.countdown);
        self
    }

    /// Whether clicks or keys are shown, which needs Input Monitoring.
    pub fn shows_input(&self) -> bool {
        self.clicks.is_visible || self.keystrokes.is_visible
    }
}

fn nearest(choices: &[i64], value: i64) -> i64 {
    let mut best = choices[0];
    for &c in choices {
        if (c - value).abs() < (best - value).abs() {
            best = c;
        }
    }
    best
}

impl Default for RecordingPreferences {
    fn default() -> Self {
        RecordingPreferences {
            fps: 60,
            quality: VideoQuality::High,
            density: PixelDensity::Retina,
            limit: SizeLimit::None,
            show_cursor: true,
            show_quick_access: true,
            countdown: 0,
            dim_outside: true,
            hide_desktop_icons: false,
            hide_notifications: true,
            clicks: ClickHighlight::default(),
            keystrokes: KeystrokeDisplay::default(),
            camera: CameraBubble { is_visible: false, ..CameraBubble::default() },
            audio: AudioPreferences::default(),
        }
    }
}

/// Everything the user can configure (Swift `Settings`).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub after_capture: AfterCapture,
    /// A tilde path; `None` is the default folder (the Desktop).
    pub save_folder: Option<String>,
    pub image_format: SaveFormat,
    pub play_sound: bool,
    pub launch_at_login: bool,
    /// By Swift `ActionID` raw value; unknown names are kept as they are.
    pub custom_shortcuts: BTreeMap<String, HotKey>,
    pub disabled_shortcuts: BTreeSet<String>,
    pub overlay_corner: ScreenCorner,
    pub overlay_size: Size3,
    /// Seconds until a card closes by itself; 0 keeps it until dismissed.
    pub auto_close_seconds: f64,
    pub window_shadow: bool,
    pub timer_seconds: i64,
    pub retention_days: i64,
    pub check_for_updates_automatically: bool,
    pub last_run_version: Option<String>,
    pub recording: RecordingPreferences,
    /// The interface language picked; `None` follows the system's preferred languages.
    pub language: Option<Language>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            after_capture: AfterCapture(AfterCapture::SHOW_OVERLAY.0 | AfterCapture::COPY.0),
            save_folder: None,
            image_format: SaveFormat::Png,
            play_sound: true,
            launch_at_login: false,
            custom_shortcuts: BTreeMap::new(),
            disabled_shortcuts: BTreeSet::new(),
            overlay_corner: ScreenCorner::BottomRight,
            overlay_size: Size3::Medium,
            auto_close_seconds: 8.0,
            window_shadow: true,
            timer_seconds: 5,
            retention_days: 30,
            check_for_updates_automatically: true,
            last_run_version: None,
            recording: RecordingPreferences::default(),
            language: None,
        }
    }
}

impl Settings {
    /// Where captures are saved: the chosen folder with `~` expanded, else `fallback` (Swift
    /// `resolvedSaveFolder(default:)`).
    pub fn resolved_save_folder(&self, fallback: &std::path::Path) -> std::path::PathBuf {
        match &self.save_folder {
            Some(folder) => std::path::PathBuf::from(expand_tilde(folder)),
            None => fallback.to_path_buf(),
        }
    }

    /// The choices of the Close automatically popup: `None` is Never (Swift `autoCloseChoices`).
    pub const AUTO_CLOSE_CHOICES: [Option<f64>; 6] = [None, Some(3.0), Some(5.0), Some(8.0), Some(15.0), Some(30.0)];

    /// Swift `overlayAutoClose`: `None` keeps a card until dismissed.
    pub fn overlay_auto_close(&self) -> Option<f64> {
        (self.auto_close_seconds > 0.0).then_some(self.auto_close_seconds)
    }

    pub fn set_overlay_auto_close(&mut self, value: Option<f64>) {
        self.auto_close_seconds = value.unwrap_or(0.0);
    }

    /// Clamps what has a range (Swift `Settings.normalized`).
    pub fn normalized(mut self) -> Settings {
        self.timer_seconds = self.timer_seconds.clamp(1, 60);
        self.retention_days = self.retention_days.clamp(1, 3650);
        self.auto_close_seconds = if self.auto_close_seconds > 0.0 { self.auto_close_seconds.clamp(1.0, 600.0) } else { 0.0 };
        self.recording = self.recording.normalized();
        self
    }

    /// The language the interface shows: the one picked, else the first of `preferences`
    /// Cornermark speaks, else English (Swift `interfaceLanguage(preferences:)`).
    pub fn interface_language<'a>(&self, preferences: impl IntoIterator<Item = &'a str>) -> Language {
        self.language.unwrap_or_else(|| Language::resolve(preferences))
    }

    /// The shortcuts as the action table reads them (custom and switched-off ones by action).
    pub fn shortcuts(&self) -> Shortcuts {
        let by_raw = |raw: &str| actions::specs().iter().map(|s| s.id).find(|id| id.raw() == raw);
        Shortcuts {
            custom: self.custom_shortcuts.iter().filter_map(|(k, v)| by_raw(k).map(|id| (id, *v))).collect(),
            disabled: self.disabled_shortcuts.iter().filter_map(|k| by_raw(k)).collect(),
            ..Shortcuts::default()
        }
    }

    /// Custom binding, else the table default, unless switched off (Swift `hotKey(for:)`).
    pub fn hot_key(&self, id: ActionId) -> Option<HotKey> {
        self.shortcuts().hot_key(id)
    }

    /// Reads a stored value. One that is not a JSON object is the defaults, as Swift's store
    /// treats a value it cannot read.
    pub fn from_json(text: &str) -> Settings {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(o)) => Settings::from_object(&o),
            _ => Settings::default(),
        }
    }

    fn from_object(o: &Map<String, Value>) -> Settings {
        let d = Settings::default();
        Settings {
            after_capture: int(o, "afterCapture").map(AfterCapture).unwrap_or(d.after_capture),
            save_folder: string(o, "saveFolder").or(d.save_folder),
            image_format: raw(o, "imageFormat", SaveFormat::from_raw).unwrap_or(d.image_format),
            play_sound: boolean(o, "playSound").unwrap_or(d.play_sound),
            launch_at_login: boolean(o, "launchAtLogin").unwrap_or(d.launch_at_login),
            custom_shortcuts: o.get("customShortcuts").and_then(hot_keys).unwrap_or(d.custom_shortcuts),
            disabled_shortcuts: o.get("disabledShortcuts").and_then(string_set).unwrap_or(d.disabled_shortcuts),
            overlay_corner: raw(o, "overlayCorner", ScreenCorner::from_raw).unwrap_or(d.overlay_corner),
            overlay_size: raw(o, "overlaySize", Size3::from_raw).unwrap_or(d.overlay_size),
            auto_close_seconds: o.get("autoCloseSeconds").and_then(Value::as_f64).unwrap_or(d.auto_close_seconds),
            window_shadow: boolean(o, "windowShadow").unwrap_or(d.window_shadow),
            timer_seconds: int(o, "timerSeconds").unwrap_or(d.timer_seconds),
            retention_days: int(o, "retentionDays").unwrap_or(d.retention_days),
            check_for_updates_automatically: boolean(o, "checkForUpdatesAutomatically").unwrap_or(d.check_for_updates_automatically),
            last_run_version: string(o, "lastRunVersion").or(d.last_run_version),
            recording: object(o, "recording").map(recording).unwrap_or(d.recording),
            language: string(o, "language").and_then(|c| Language::from_code(&c).filter(|l| l.code() == c)).or(d.language),
        }
        .normalized()
    }

    /// The stored value: the JSON Swift's `JSONEncoder` writes, keys sorted.
    pub fn to_json(&self) -> String {
        let mut o = Map::new();
        o.insert("afterCapture".into(), json!(self.after_capture.0));
        if let Some(f) = &self.save_folder {
            o.insert("saveFolder".into(), json!(f));
        }
        o.insert("imageFormat".into(), json!(self.image_format.raw()));
        o.insert("playSound".into(), json!(self.play_sound));
        o.insert("launchAtLogin".into(), json!(self.launch_at_login));
        let shortcuts: Map<String, Value> =
            self.custom_shortcuts.iter().map(|(k, h)| (k.clone(), json!({ "keyCode": h.key_code, "modifiers": h.modifiers }))).collect();
        o.insert("customShortcuts".into(), Value::Object(shortcuts));
        o.insert("disabledShortcuts".into(), json!(self.disabled_shortcuts.iter().collect::<Vec<_>>()));
        o.insert("overlayCorner".into(), json!(self.overlay_corner.raw()));
        o.insert("overlaySize".into(), json!(self.overlay_size.raw()));
        o.insert("autoCloseSeconds".into(), number(self.auto_close_seconds));
        o.insert("windowShadow".into(), json!(self.window_shadow));
        o.insert("timerSeconds".into(), json!(self.timer_seconds));
        o.insert("retentionDays".into(), json!(self.retention_days));
        o.insert("checkForUpdatesAutomatically".into(), json!(self.check_for_updates_automatically));
        if let Some(v) = &self.last_run_version {
            o.insert("lastRunVersion".into(), json!(v));
        }
        o.insert("recording".into(), recording_json(&self.recording));
        if let Some(l) = self.language {
            o.insert("language".into(), json!(l.code()));
        }
        Value::Object(o).to_string()
    }
}

/// A whole number is written without a fraction, as Swift's encoder writes a `Double`.
fn number(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 { json!(v as i64) } else { json!(v) }
}

fn boolean(o: &Map<String, Value>, key: &str) -> Option<bool> {
    o.get(key)?.as_bool()
}

/// A whole number (Swift decodes `9.0` into an `Int` too, but not `9.5`).
fn int(o: &Map<String, Value>, key: &str) -> Option<i64> {
    let v = o.get(key)?;
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15).map(|f| f as i64))
}

fn string(o: &Map<String, Value>, key: &str) -> Option<String> {
    o.get(key)?.as_str().map(str::to_owned)
}

fn raw<T>(o: &Map<String, Value>, key: &str, parse: fn(&str) -> Option<T>) -> Option<T> {
    o.get(key)?.as_str().and_then(parse)
}

fn object<'a>(o: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    o.get(key)?.as_object()
}

fn grid(o: &Map<String, Value>, key: &str) -> Option<GridPosition> {
    GridPosition::from_raw(o.get(key)?.as_str()?)
}

/// The whole map or nothing: one entry Swift cannot read fails the key.
fn hot_keys(v: &Value) -> Option<BTreeMap<String, HotKey>> {
    let mut out = BTreeMap::new();
    for (k, h) in v.as_object()? {
        let h = h.as_object()?;
        let code = |key: &str| h.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok());
        out.insert(k.clone(), HotKey::new(code("keyCode")?, code("modifiers")?));
    }
    Some(out)
}

fn string_set(v: &Value) -> Option<BTreeSet<String>> {
    v.as_array()?.iter().map(|s| s.as_str().map(str::to_owned)).collect()
}

fn recording(o: &Map<String, Value>) -> RecordingPreferences {
    let d = RecordingPreferences::default();
    RecordingPreferences {
        fps: int(o, "fps").unwrap_or(d.fps),
        quality: raw(o, "quality", VideoQuality::from_raw).unwrap_or(d.quality),
        density: raw(o, "density", PixelDensity::from_raw).unwrap_or(d.density),
        limit: raw(o, "limit", SizeLimit::from_raw).unwrap_or(d.limit),
        show_cursor: boolean(o, "showCursor").unwrap_or(d.show_cursor),
        show_quick_access: boolean(o, "showQuickAccess").unwrap_or(d.show_quick_access),
        countdown: int(o, "countdown").unwrap_or(d.countdown),
        dim_outside: boolean(o, "dimOutside").unwrap_or(d.dim_outside),
        hide_desktop_icons: boolean(o, "hideDesktopIcons").unwrap_or(d.hide_desktop_icons),
        hide_notifications: boolean(o, "hideNotifications").unwrap_or(d.hide_notifications),
        clicks: object(o, "clicks").map(clicks).unwrap_or(d.clicks),
        keystrokes: object(o, "keystrokes").map(keystrokes).unwrap_or(d.keystrokes),
        camera: object(o, "camera").map(camera).unwrap_or(d.camera),
        audio: object(o, "audio").map(audio).unwrap_or(d.audio),
    }
}

fn clicks(o: &Map<String, Value>) -> ClickHighlight {
    let d = ClickHighlight::default();
    ClickHighlight {
        is_visible: boolean(o, "isVisible").unwrap_or(d.is_visible),
        color: raw(o, "color", ClickColor::from_raw).unwrap_or(d.color),
        style: raw(o, "style", ClickStyle::from_raw).unwrap_or(d.style),
        size: raw(o, "size", Size3::from_raw).unwrap_or(d.size),
        animates: boolean(o, "animates").unwrap_or(d.animates),
    }
}

fn keystrokes(o: &Map<String, Value>) -> KeystrokeDisplay {
    let d = KeystrokeDisplay::default();
    KeystrokeDisplay {
        is_visible: boolean(o, "isVisible").unwrap_or(d.is_visible),
        keys: raw(o, "keys", KeystrokeKeys::from_raw).unwrap_or(d.keys),
        position: grid(o, "position").unwrap_or(d.position),
        size: raw(o, "size", Size3::from_raw).unwrap_or(d.size),
        theme: raw(o, "theme", BadgeTheme::from_raw).unwrap_or(d.theme),
    }
}

/// Files written before the 3×3 grid name one of four corners under `corner`.
fn camera(o: &Map<String, Value>) -> CameraBubble {
    let d = CameraBubble::default();
    CameraBubble {
        is_visible: boolean(o, "isVisible").unwrap_or(d.is_visible),
        shape: raw(o, "shape", CameraShape::from_raw).unwrap_or(d.shape),
        size: raw(o, "size", Size3::from_raw).unwrap_or(d.size),
        position: grid(o, "position").or_else(|| grid(o, "corner")).unwrap_or(d.position),
        is_mirrored: boolean(o, "isMirrored").unwrap_or(d.is_mirrored),
    }
}

fn audio(o: &Map<String, Value>) -> AudioPreferences {
    let d = AudioPreferences::default();
    AudioPreferences {
        microphone: boolean(o, "microphone").unwrap_or(d.microphone),
        microphone_id: string(o, "microphoneID").or(d.microphone_id),
        mono: boolean(o, "mono").unwrap_or(d.mono),
        voice_cleanup: boolean(o, "voiceCleanup").unwrap_or(d.voice_cleanup),
        system_audio: boolean(o, "systemAudio").unwrap_or(d.system_audio),
    }
}

fn recording_json(r: &RecordingPreferences) -> Value {
    let mut audio = Map::new();
    audio.insert("microphone".into(), json!(r.audio.microphone));
    if let Some(id) = &r.audio.microphone_id {
        audio.insert("microphoneID".into(), json!(id));
    }
    audio.insert("mono".into(), json!(r.audio.mono));
    audio.insert("voiceCleanup".into(), json!(r.audio.voice_cleanup));
    audio.insert("systemAudio".into(), json!(r.audio.system_audio));
    json!({
        "fps": r.fps,
        "quality": r.quality.raw(),
        "density": r.density.raw(),
        "limit": r.limit.raw(),
        "showCursor": r.show_cursor,
        "showQuickAccess": r.show_quick_access,
        "countdown": r.countdown,
        "dimOutside": r.dim_outside,
        "hideDesktopIcons": r.hide_desktop_icons,
        "hideNotifications": r.hide_notifications,
        "clicks": {
            "isVisible": r.clicks.is_visible,
            "color": r.clicks.color.raw(),
            "style": r.clicks.style.raw(),
            "size": r.clicks.size.raw(),
            "animates": r.clicks.animates,
        },
        "keystrokes": {
            "isVisible": r.keystrokes.is_visible,
            "keys": r.keystrokes.keys.raw(),
            "position": r.keystrokes.position.raw(),
            "size": r.keystrokes.size.raw(),
            "theme": r.keystrokes.theme.raw(),
        },
        "camera": {
            "isVisible": r.camera.is_visible,
            "shape": r.camera.shape.raw(),
            "size": r.camera.size.raw(),
            "position": r.camera.position.raw(),
            "isMirrored": r.camera.is_mirrored,
            "fullScreen": [],
        },
        "audio": Value::Object(audio),
    })
}

/// `~/x` as the full path (Swift `expandingTildeInPath`).
pub fn expand_tilde(path: &str) -> String {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
            format!("{home}{rest}")
        }
        _ => path.to_owned(),
    }
}
