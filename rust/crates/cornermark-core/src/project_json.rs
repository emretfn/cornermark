//! A Record Project's `project.json` in the Swift app's Codable encoding (Swift `RecordingProject`
//! and the types it holds). Writing gives the bytes `RecordingProjectFile.write` gives
//! (`JSONEncoder` with `.prettyPrinted` and `.sortedKeys`, slashes escaped, no newline at the end).
//! Reading follows each Swift initializer's rules:
//!
//! - a missing or `null` field takes its default;
//! - a field read with `try` fails the whole object when it has the wrong type, one read with
//!   `try?` falls back to its default (the "soft" fields below);
//! - arrays of events, clips and zooms are lossy: a damaged element costs that element only;
//! - an `Int` takes an integral number (`640.0`, `6.4e2`) and refuses a fraction; a `Bool` takes
//!   only `true`/`false`;
//! - an enum with a payload is `{"case": {labels…}}` with exactly one key;
//! - the clips are put into shape against the source ([`ClipTimeline`]), zooms sorted by start,
//!   camera spans backwards dropped and sorted.
//!
//! `fixtures/golden/recording-project/decoding.json` holds Swift's answer for every rule.

use serde_json::{Map, Value};

use crate::camera::{CameraBubble, CameraShape, CameraSize, CameraSpan};
use crate::clip_timeline::Clip;
use crate::document::{Rgba, Uuid};
use crate::document_json::to_swift_json;
use crate::grid_position::GridPosition;
use crate::input::{
    ClickColor, ClickEvent, ClickHighlight, ClickSize, ClickStyle, KeyEvent, KeystrokeDisplay, KeystrokeKeys, KeystrokeSize, KeystrokeTheme,
};
use crate::project::*;

/// Why a `project.json` could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectError(pub String);

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProjectError {}

// MARK: Writing

fn num(v: f64) -> Value {
    serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
}

fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn case(name: &str, payload: Value) -> Value {
    object([(name, payload)])
}

fn empty() -> Value {
    Value::Object(Map::new())
}

fn source_json(s: &ProjectSource) -> Value {
    let mut m = Map::new();
    m.insert("video".into(), s.video.clone().into());
    m.insert("pixelWidth".into(), s.pixel_width.into());
    m.insert("pixelHeight".into(), s.pixel_height.into());
    m.insert("pointWidth".into(), num(s.point_width));
    m.insert("pointHeight".into(), num(s.point_height));
    m.insert("fps".into(), s.fps.into());
    m.insert("duration".into(), num(s.duration));
    m.insert("origin".into(), s.origin.raw().into());
    // Swift leaves a nil Optional out.
    for (key, value) in [("microphone", &s.microphone), ("systemAudio", &s.system_audio), ("camera", &s.camera)] {
        if let Some(v) = value {
            m.insert(key.into(), v.clone().into());
        }
    }
    Value::Object(m)
}

fn events_json(e: &ProjectEvents) -> Value {
    object([
        ("pointer", e.pointer.iter().map(|p| object([("t", num(p.t)), ("x", num(p.x)), ("y", num(p.y))])).collect()),
        ("clicks", e.clicks.iter().map(|c| object([("t", num(c.t)), ("x", num(c.x)), ("y", num(c.y))])).collect()),
        (
            "keys",
            e.keys
                .iter()
                .map(|k| object([("t", num(k.t)), ("label", k.label.clone().into()), ("isCommand", k.is_command.into())]))
                .collect(),
        ),
    ])
}

fn rgba_json(c: Rgba) -> Value {
    object([("r", num(c.r)), ("g", num(c.g)), ("b", num(c.b)), ("a", num(c.a))])
}

fn fill_json(f: VideoFill) -> Value {
    match f {
        VideoFill::None => case("none", empty()),
        VideoFill::Gradient(i) => case("gradient", object([("index", i.into())])),
        VideoFill::Wallpaper(i) => case("wallpaper", object([("index", i.into())])),
        VideoFill::Solid(c) => case("solid", object([("color", rgba_json(c))])),
        VideoFill::Image => case("image", empty()),
    }
}

fn aspect_json(a: VideoAspect) -> Value {
    match a {
        VideoAspect::Auto => case("auto", empty()),
        VideoAspect::Ratio { width, height } => case("ratio", object([("width", width.into()), ("height", height.into())])),
        VideoAspect::Custom { width, height } => case("custom", object([("width", width.into()), ("height", height.into())])),
    }
}

fn level_json(l: &AudioTrackLevel) -> Value {
    object([("isOn", l.is_on.into()), ("level", num(l.level))])
}

pub fn camera_json(b: &CameraBubble) -> Value {
    object([
        ("isVisible", b.is_visible.into()),
        ("shape", b.shape.raw().into()),
        ("size", b.size.raw().into()),
        ("position", b.position.raw().into()),
        ("isMirrored", b.is_mirrored.into()),
        ("fullScreen", b.full_screen.iter().map(|s| object([("from", num(s.from)), ("to", num(s.to))])).collect()),
    ])
}

fn edits_json(e: &ProjectEdits) -> Value {
    let c = &e.cursor;
    let v = &e.audio.voice_cleanup;
    let mut background = Map::new();
    background.insert("fill".into(), fill_json(e.background.fill));
    background.insert("padding".into(), num(e.background.padding));
    background.insert("shadow".into(), num(e.background.shadow));
    background.insert("cornerRadius".into(), num(e.background.corner_radius));
    background.insert("aspect".into(), aspect_json(e.background.aspect));
    if let Some(image) = &e.background.image {
        background.insert("image".into(), image.clone().into());
    }
    object([
        (
            "cursor",
            object([
                ("isVisible", c.is_visible.into()),
                ("scale", num(c.scale)),
                ("style", c.style.raw().into()),
                ("motion", c.motion.raw().into()),
                ("hidesWhenIdle", c.hides_when_idle.into()),
                ("hidesWhenTyping", c.hides_when_typing.into()),
                ("pressesOnClick", c.presses_on_click.into()),
            ]),
        ),
        (
            "clicks",
            object([
                ("isVisible", e.clicks.is_visible.into()),
                ("color", e.clicks.color.raw().into()),
                ("style", e.clicks.style.raw().into()),
                ("size", e.clicks.size.raw().into()),
                ("animates", e.clicks.animates.into()),
            ]),
        ),
        (
            "keystrokes",
            object([
                ("isVisible", e.keystrokes.is_visible.into()),
                ("keys", e.keystrokes.keys.raw().into()),
                ("position", e.keystrokes.position.raw().into()),
                ("size", e.keystrokes.size.raw().into()),
                ("theme", e.keystrokes.theme.raw().into()),
            ]),
        ),
        ("clips", e.clips.iter().map(|c| object([("start", num(c.start)), ("end", num(c.end))])).collect()),
        (
            "zooms",
            e.zooms
                .iter()
                .map(|z| {
                    object([
                        ("id", z.id.to_string().into()),
                        ("start", num(z.start)),
                        ("end", num(z.end)),
                        ("scale", num(z.scale)),
                        ("mode", z.mode.raw().into()),
                        ("center", object([("x", num(z.center.x)), ("y", num(z.center.y))])),
                    ])
                })
                .collect(),
        ),
        (
            "zoomAnimation",
            object([
                ("duration", num(e.zoom_animation.duration)),
                ("deadZone", num(e.zoom_animation.dead_zone)),
                ("driftRate", num(e.zoom_animation.drift_rate)),
            ]),
        ),
        ("background", Value::Object(background)),
        ("camera", camera_json(&e.camera)),
        (
            "audio",
            object([
                ("microphone", level_json(&e.audio.microphone)),
                ("systemAudio", level_json(&e.audio.system_audio)),
                (
                    "voiceCleanup",
                    object([
                        ("isOn", v.is_on.into()),
                        ("lowCutOn", v.low_cut_on.into()),
                        ("lowCutFrequency", num(v.low_cut_frequency)),
                        ("noiseRemovalOn", v.noise_removal_on.into()),
                        ("noiseRemovalStrength", num(v.noise_removal_strength)),
                        ("noiseGateOn", v.noise_gate_on.into()),
                        ("noiseGateThreshold", num(v.noise_gate_threshold)),
                        ("levelingOn", v.leveling_on.into()),
                    ]),
                ),
            ]),
        ),
        ("motionBlur", object([("scope", e.motion_blur.scope.raw().into()), ("shutterAngle", num(e.motion_blur.shutter_angle))])),
    ])
}

/// The project as a JSON value with Swift's keys.
pub fn to_value(p: &RecordingProject) -> Value {
    object([
        ("version", p.version.into()),
        ("source", source_json(&p.source)),
        ("events", events_json(&p.events)),
        ("edits", edits_json(&p.edits)),
    ])
}

/// `project.json` as the app writes it: slashes escaped, no newline at the end.
pub fn to_app_json(p: &RecordingProject) -> String {
    to_swift_json(&to_value(p), true)
}

// MARK: Reading

/// A field that is there and not `null` (Swift `decodeIfPresent`).
fn present<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.get(key).filter(|v| !v.is_null())
}

fn f64_of(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// Swift's `Int` from a JSON number: integral values only, `640.0` included.
fn int_of(v: &Value) -> Option<i64> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i);
    }
    if n.is_u64() {
        return None;
    }
    let f = n.as_f64()?;
    (f.fract() == 0.0 && f >= i64::MIN as f64 && f < i64::MAX as f64).then_some(f as i64)
}

fn bool_of(v: &Value) -> Option<bool> {
    v.as_bool()
}

fn string_of(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// A field read with `try`: missing gives `None`, a wrong type fails.
fn hard<T>(m: &Map<String, Value>, key: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Option<T>, ()> {
    match present(m, key) {
        None => Ok(None),
        Some(v) => read(v).map(Some).ok_or(()),
    }
}

/// A field read with `try?`: missing or wrong both give `None`.
fn soft<T>(m: &Map<String, Value>, key: &str, read: impl Fn(&Value) -> Option<T>) -> Option<T> {
    present(m, key).and_then(read)
}

/// A field that must be there (Swift `decode`).
fn required<T>(m: &Map<String, Value>, key: &str, read: impl Fn(&Value) -> Option<T>) -> Option<T> {
    present(m, key).and_then(read)
}

/// `[Lossy<T>]`: anything but an array is empty, and a damaged element is left out.
fn lossy<T>(m: &Map<String, Value>, key: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    present(m, key).and_then(Value::as_array).map_or_else(Vec::new, |items| items.iter().filter_map(read).collect())
}

fn raw<T>(from: fn(&str) -> Option<T>) -> impl Fn(&Value) -> Option<T> {
    move |v| v.as_str().and_then(from)
}

/// A Swift enum with associated values: exactly one key, whose payload is an object.
fn enum_case(v: &Value) -> Option<(&str, &Map<String, Value>)> {
    let m = v.as_object()?;
    if m.len() != 1 {
        return None;
    }
    let (name, payload) = m.iter().next()?;
    Some((name.as_str(), payload.as_object()?))
}

fn source_of(v: &Value) -> Result<ProjectSource, ProjectError> {
    let bad = |key: &str| ProjectError(format!("source.{key} has the wrong type"));
    let m = v.as_object().ok_or_else(|| ProjectError("source is not an object".into()))?;
    let d = ProjectSource::default();
    Ok(ProjectSource {
        video: hard(m, "video", string_of).map_err(|()| bad("video"))?.unwrap_or(d.video),
        pixel_width: hard(m, "pixelWidth", int_of).map_err(|()| bad("pixelWidth"))?.unwrap_or(0),
        pixel_height: hard(m, "pixelHeight", int_of).map_err(|()| bad("pixelHeight"))?.unwrap_or(0),
        point_width: hard(m, "pointWidth", f64_of).map_err(|()| bad("pointWidth"))?.unwrap_or(0.0),
        point_height: hard(m, "pointHeight", f64_of).map_err(|()| bad("pointHeight"))?.unwrap_or(0.0),
        fps: hard(m, "fps", int_of).map_err(|()| bad("fps"))?.unwrap_or(60),
        duration: hard(m, "duration", f64_of).map_err(|()| bad("duration"))?.unwrap_or(0.0),
        microphone: soft(m, "microphone", string_of),
        system_audio: soft(m, "systemAudio", string_of),
        camera: soft(m, "camera", string_of),
        origin: soft(m, "origin", raw(Origin::from_raw)).unwrap_or(Origin::Recording),
    })
}

fn pointer_sample(v: &Value) -> Option<PointerSample> {
    let m = v.as_object()?;
    Some(PointerSample { t: required(m, "t", f64_of)?, x: required(m, "x", f64_of)?, y: required(m, "y", f64_of)? })
}

fn click_event(v: &Value) -> Option<ClickEvent> {
    let m = v.as_object()?;
    Some(ClickEvent { t: required(m, "t", f64_of)?, x: required(m, "x", f64_of)?, y: required(m, "y", f64_of)? })
}

fn key_event(v: &Value) -> Option<KeyEvent> {
    let m = v.as_object()?;
    Some(KeyEvent { t: required(m, "t", f64_of)?, label: required(m, "label", string_of)?, is_command: required(m, "isCommand", bool_of)? })
}

fn events_of(v: &Value) -> Result<ProjectEvents, ProjectError> {
    let m = v.as_object().ok_or_else(|| ProjectError("events is not an object".into()))?;
    Ok(ProjectEvents::new(lossy(m, "pointer", pointer_sample), lossy(m, "clicks", click_event), lossy(m, "keys", key_event)))
}

fn cursor_of(v: &Value) -> Option<CursorSettings> {
    let m = v.as_object()?;
    let d = CursorSettings::default();
    Some(CursorSettings {
        is_visible: hard(m, "isVisible", bool_of).ok()?.unwrap_or(d.is_visible),
        scale: hard(m, "scale", f64_of).ok()?.unwrap_or(d.scale),
        style: soft(m, "style", raw(CursorStyle::from_raw)).unwrap_or(d.style),
        motion: soft(m, "motion", raw(CursorMotion::from_raw)).unwrap_or(d.motion),
        hides_when_idle: soft(m, "hidesWhenIdle", bool_of).unwrap_or(d.hides_when_idle),
        hides_when_typing: soft(m, "hidesWhenTyping", bool_of).unwrap_or(d.hides_when_typing),
        presses_on_click: soft(m, "pressesOnClick", bool_of).unwrap_or(d.presses_on_click),
    })
}

fn clicks_of(v: &Value) -> Option<ClickHighlight> {
    let m = v.as_object()?;
    let d = ClickHighlight::default();
    Some(ClickHighlight {
        is_visible: soft(m, "isVisible", bool_of).unwrap_or(d.is_visible),
        color: soft(m, "color", raw(ClickColor::from_raw)).unwrap_or(d.color),
        style: soft(m, "style", raw(ClickStyle::from_raw)).unwrap_or(d.style),
        size: soft(m, "size", raw(ClickSize::from_raw)).unwrap_or(d.size),
        animates: soft(m, "animates", bool_of).unwrap_or(d.animates),
    })
}

fn keystrokes_of(v: &Value) -> Option<KeystrokeDisplay> {
    let m = v.as_object()?;
    let d = KeystrokeDisplay::default();
    Some(KeystrokeDisplay {
        is_visible: soft(m, "isVisible", bool_of).unwrap_or(d.is_visible),
        keys: soft(m, "keys", raw(KeystrokeKeys::from_raw)).unwrap_or(d.keys),
        position: soft(m, "position", raw(GridPosition::from_raw)).unwrap_or(d.position),
        size: soft(m, "size", raw(KeystrokeSize::from_raw)).unwrap_or(d.size),
        theme: soft(m, "theme", raw(KeystrokeTheme::from_raw)).unwrap_or(d.theme),
    })
}

fn span_of(v: &Value) -> Option<CameraSpan> {
    let m = v.as_object()?;
    Some(CameraSpan { from: required(m, "from", f64_of)?, to: required(m, "to", f64_of)? })
}

/// Swift `CameraBubble(from:)`: files written before the 3×3 grid name one of four corners under
/// `corner`, and one damaged span empties the list.
pub fn camera_of(v: &Value) -> Option<CameraBubble> {
    let m = v.as_object()?;
    let d = CameraBubble::default();
    let position = soft(m, "position", raw(GridPosition::from_raw)).or_else(|| soft(m, "corner", raw(GridPosition::from_raw)));
    let spans = soft(m, "fullScreen", |v| v.as_array().and_then(|a| a.iter().map(span_of).collect::<Option<Vec<_>>>()));
    Some(
        CameraBubble {
            is_visible: soft(m, "isVisible", bool_of).unwrap_or(d.is_visible),
            shape: soft(m, "shape", raw(CameraShape::from_raw)).unwrap_or(d.shape),
            size: soft(m, "size", raw(CameraSize::from_raw)).unwrap_or(d.size),
            position: position.unwrap_or(d.position),
            is_mirrored: soft(m, "isMirrored", bool_of).unwrap_or(d.is_mirrored),
            full_screen: Vec::new(),
        }
        .with_spans(spans.unwrap_or_default()),
    )
}

fn clip_of(v: &Value) -> Option<Clip> {
    let m = v.as_object()?;
    Some(Clip { start: required(m, "start", f64_of)?, end: required(m, "end", f64_of)? })
}

fn zoom_point(v: &Value) -> Option<ZoomPoint> {
    let m = v.as_object()?;
    Some(ZoomPoint { x: required(m, "x", f64_of)?, y: required(m, "y", f64_of)? })
}

fn zoom_of(v: &Value) -> Option<Zoom> {
    let m = v.as_object()?;
    let id = match hard(m, "id", |v| v.as_str().and_then(Uuid::parse)).ok()? {
        Some(id) => id,
        None => crate::capture_store::new_id(),
    };
    let (start, end) = (required(m, "start", f64_of)?, required(m, "end", f64_of)?);
    if !(start.is_finite() && end.is_finite() && end > start) {
        return None;
    }
    let s = hard(m, "scale", f64_of).ok()?.unwrap_or(Zoom::DEFAULT_SCALE);
    let scale = if s.is_finite() { s.max(Zoom::SCALE_RANGE.0).min(Zoom::SCALE_RANGE.1) } else { Zoom::DEFAULT_SCALE };
    Some(Zoom {
        id,
        start,
        end,
        scale,
        mode: soft(m, "mode", raw(ZoomMode::from_raw)).unwrap_or(ZoomMode::FollowCursor),
        center: soft(m, "center", zoom_point).unwrap_or(ZoomPoint::MIDDLE),
    })
}

fn zoom_animation_of(v: &Value) -> Option<ZoomAnimation> {
    let m = v.as_object()?;
    let d = ZoomAnimation::default();
    Some(ZoomAnimation::new(
        soft(m, "duration", f64_of).unwrap_or(d.duration),
        soft(m, "deadZone", f64_of).unwrap_or(d.dead_zone),
        soft(m, "driftRate", f64_of).unwrap_or(d.drift_rate),
    ))
}

fn rgba_of(v: &Value) -> Option<Rgba> {
    let m = v.as_object()?;
    Some(Rgba::new(required(m, "r", f64_of)?, required(m, "g", f64_of)?, required(m, "b", f64_of)?, required(m, "a", f64_of)?))
}

fn fill_of(v: &Value) -> Option<VideoFill> {
    let (name, p) = enum_case(v)?;
    match name {
        "none" => Some(VideoFill::None),
        "gradient" => Some(VideoFill::Gradient(required(p, "index", int_of)?)),
        "wallpaper" => Some(VideoFill::Wallpaper(required(p, "index", int_of)?)),
        "solid" => Some(VideoFill::Solid(required(p, "color", rgba_of)?)),
        "image" => Some(VideoFill::Image),
        _ => None,
    }
}

fn aspect_of(v: &Value) -> Option<VideoAspect> {
    let (name, p) = enum_case(v)?;
    let sides = || Some((required(p, "width", int_of)?, required(p, "height", int_of)?));
    match name {
        "auto" => Some(VideoAspect::Auto),
        "ratio" => sides().map(|(width, height)| VideoAspect::Ratio { width, height }),
        "custom" => sides().map(|(width, height)| VideoAspect::Custom { width, height }),
        _ => None,
    }
}

fn background_of(v: &Value) -> Option<VideoBackground> {
    let m = v.as_object()?;
    let d = VideoBackground::default();
    Some(VideoBackground {
        fill: soft(m, "fill", fill_of).unwrap_or(d.fill),
        padding: soft(m, "padding", f64_of).unwrap_or(d.padding),
        shadow: soft(m, "shadow", f64_of).unwrap_or(d.shadow),
        corner_radius: soft(m, "cornerRadius", f64_of).unwrap_or(d.corner_radius),
        image: soft(m, "image", string_of),
        aspect: soft(m, "aspect", aspect_of).unwrap_or(d.aspect),
    })
}

fn level_of(v: &Value) -> Option<AudioTrackLevel> {
    let m = v.as_object()?;
    let d = AudioTrackLevel::default();
    Some(AudioTrackLevel { is_on: soft(m, "isOn", bool_of).unwrap_or(d.is_on), level: soft(m, "level", f64_of).unwrap_or(d.level) })
}

fn voice_cleanup_of(v: &Value) -> Option<VoiceCleanup> {
    let m = v.as_object()?;
    let d = VoiceCleanup::default();
    Some(
        VoiceCleanup {
            is_on: soft(m, "isOn", bool_of).unwrap_or(d.is_on),
            low_cut_on: soft(m, "lowCutOn", bool_of).unwrap_or(d.low_cut_on),
            low_cut_frequency: soft(m, "lowCutFrequency", f64_of).unwrap_or(d.low_cut_frequency),
            noise_removal_on: soft(m, "noiseRemovalOn", bool_of).unwrap_or(d.noise_removal_on),
            noise_removal_strength: soft(m, "noiseRemovalStrength", f64_of).unwrap_or(d.noise_removal_strength),
            noise_gate_on: soft(m, "noiseGateOn", bool_of).unwrap_or(d.noise_gate_on),
            noise_gate_threshold: soft(m, "noiseGateThreshold", f64_of).unwrap_or(d.noise_gate_threshold),
            leveling_on: soft(m, "levelingOn", bool_of).unwrap_or(d.leveling_on),
        }
        .clamped(),
    )
}

fn audio_of(v: &Value) -> Option<AudioEdits> {
    let m = v.as_object()?;
    Some(AudioEdits {
        microphone: soft(m, "microphone", level_of).unwrap_or_default(),
        system_audio: soft(m, "systemAudio", level_of).unwrap_or_default(),
        voice_cleanup: soft(m, "voiceCleanup", voice_cleanup_of).unwrap_or_default(),
    })
}

fn motion_blur_of(v: &Value) -> Option<MotionBlur> {
    let m = v.as_object()?;
    let d = MotionBlur::default();
    Some(MotionBlur {
        scope: soft(m, "scope", raw(MotionBlurScope::from_raw)).unwrap_or(d.scope),
        shutter_angle: soft(m, "shutterAngle", f64_of).unwrap_or(d.shutter_angle),
    })
}

fn edits_of(v: &Value) -> Result<ProjectEdits, ProjectError> {
    let m = v.as_object().ok_or_else(|| ProjectError("edits is not an object".into()))?;
    let mut zooms = lossy(m, "zooms", zoom_of);
    zooms.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    Ok(ProjectEdits {
        cursor: soft(m, "cursor", cursor_of).unwrap_or_default(),
        clicks: soft(m, "clicks", clicks_of).unwrap_or_default(),
        keystrokes: soft(m, "keystrokes", keystrokes_of).unwrap_or_default(),
        clips: lossy(m, "clips", clip_of),
        zooms,
        zoom_animation: soft(m, "zoomAnimation", zoom_animation_of).unwrap_or_default(),
        background: soft(m, "background", background_of).unwrap_or_default(),
        camera: soft(m, "camera", camera_of).unwrap_or_default(),
        audio: soft(m, "audio", audio_of).unwrap_or_default(),
        motion_blur: soft(m, "motionBlur", motion_blur_of).unwrap_or_default(),
    })
}

/// Reads a project from its JSON value with Swift's rules.
pub fn from_value(v: &Value) -> Result<RecordingProject, ProjectError> {
    let m = v.as_object().ok_or_else(|| ProjectError("project.json is not an object".into()))?;
    let version = hard(m, "version", int_of)
        .map_err(|()| ProjectError("version has the wrong type".into()))?
        .unwrap_or(RecordingProject::CURRENT_VERSION);
    let source = present(m, "source").map(source_of).transpose()?.unwrap_or_default();
    let events = present(m, "events").map(events_of).transpose()?.unwrap_or_default();
    let edits = present(m, "edits").map(edits_of).transpose()?.unwrap_or_default();
    let mut project = RecordingProject { version, source, events, edits };
    project.edits.clips = project.timeline().clips;
    Ok(project)
}

/// Reads `project.json`'s bytes.
pub fn from_json_bytes(bytes: &[u8]) -> Result<RecordingProject, ProjectError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| ProjectError(format!("project.json is not JSON: {e}")))?;
    from_value(&value)
}
