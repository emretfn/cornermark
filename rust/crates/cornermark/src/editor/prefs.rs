//! What the editor remembers between windows (Swift `EditorPreferences`): named background
//! styles, named tool styles and favourite colours. Swift keeps them in `UserDefaults` as JSON
//! (`cornermark.presets.background`: `[{id, name, style}]`, `cornermark.presets.style`:
//! `[{id, name, tool, style}]`, `cornermark.palette.favorites`: `[{r, g, b, a}]`); the port keeps
//! the same values in `editor.json` beside `settings.json`, under those keys.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark_core::document::{ArrowStyle, BackgroundStyle, BlurMode, Rgba, TextStylePreset, Uuid};
use cornermark_core::document_json::{background_from_json, background_to_json, to_swift_json};
use serde_json::{Value, json};

use super::tools::ToolStyle;

/// Swift's `UserDefaults` key, also the key in `editor.json`.
pub const BACKGROUND_PRESETS_KEY: &str = "cornermark.presets.background";
/// Swift's key for the tool-style presets.
pub const STYLE_PRESETS_KEY: &str = "cornermark.presets.style";
/// Swift's key for the favourite colours.
pub const FAVORITES_KEY: &str = "cornermark.palette.favorites";
/// Swift keeps the last ten favourites.
pub const MAX_FAVORITES: usize = 10;

/// A named tool style (Swift `StylePreset`): `tool` is the tool's Swift name (`Tool::name`).
#[derive(Clone, Debug, PartialEq)]
pub struct StylePreset {
    pub id: Uuid,
    pub name: String,
    pub tool: String,
    pub style: ToolStyle,
}

/// A named background style (Swift `BackgroundPreset`).
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundPreset {
    pub id: Uuid,
    pub name: String,
    pub style: BackgroundStyle,
}

/// The editor's remembered presets, shared by every editor window. Cloning shares the store.
#[derive(Clone, Default)]
pub struct Prefs(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    path: Option<PathBuf>,
    background_presets: Vec<BackgroundPreset>,
    style_presets: Vec<StylePreset>,
    favorites: Vec<Rgba>,
}

impl std::fmt::Debug for Prefs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prefs").finish_non_exhaustive()
    }
}

impl Prefs {
    /// Kept in memory only (tests, tools).
    pub fn memory() -> Prefs {
        Prefs::default()
    }

    /// Read from and written to `path`; a missing or unreadable file starts empty.
    pub fn open(path: impl Into<PathBuf>) -> Prefs {
        let path = path.into();
        let v = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or(Value::Null);
        Prefs(Arc::new(Mutex::new(Inner {
            path: Some(path),
            background_presets: parse_presets(&v[BACKGROUND_PRESETS_KEY]),
            style_presets: parse_style_presets(&v[STYLE_PRESETS_KEY]),
            favorites: v[FAVORITES_KEY].as_array().map(|a| a.iter().filter_map(parse_rgba).collect()).unwrap_or_default(),
        })))
    }

    /// Writes every key out (Swift writes each on change; one file holds them here).
    fn save(inner: std::sync::MutexGuard<'_, Inner>) {
        let Some(path) = inner.path.clone() else { return };
        let value = json!({
            BACKGROUND_PRESETS_KEY: presets_json(&inner.background_presets),
            STYLE_PRESETS_KEY: Value::Array(inner.style_presets.iter().map(style_preset_json).collect()),
            FAVORITES_KEY: Value::Array(inner.favorites.iter().map(rgba_json).collect()),
        });
        drop(inner);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let partial = path.with_extension("json.partial");
        let written = std::fs::write(&partial, to_swift_json(&value, false)).and_then(|()| std::fs::rename(&partial, &path));
        if let Err(e) = written {
            eprintln!("cornermark: editor presets not saved: {e}");
        }
    }

    pub fn style_presets(&self) -> Vec<StylePreset> {
        self.lock().style_presets.clone()
    }

    /// Saves `style` for `tool` under `name`, replacing that tool's preset of that name (Swift
    /// `saveStylePreset`). A blank name saves nothing.
    pub fn save_style_preset(&self, name: &str, tool: &str, style: &ToolStyle) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let mut inner = self.lock();
        inner.style_presets.retain(|p| !(p.name == name && p.tool == tool));
        inner.style_presets.push(StylePreset {
            id: super::model::new_id(),
            name: name.to_owned(),
            tool: tool.to_owned(),
            style: style.clone(),
        });
        Prefs::save(inner);
        true
    }

    pub fn delete_style_preset(&self, id: Uuid) {
        let mut inner = self.lock();
        inner.style_presets.retain(|p| p.id != id);
        Prefs::save(inner);
    }

    pub fn favorite_colors(&self) -> Vec<Rgba> {
        self.lock().favorites.clone()
    }

    /// Adds a colour unless one close to it is there, keeping the last ten (Swift `addFavoriteColor`).
    pub fn add_favorite_color(&self, color: Rgba) {
        let mut inner = self.lock();
        if inner.favorites.iter().any(|c| is_close(*c, color)) {
            return;
        }
        inner.favorites.push(color);
        let extra = inner.favorites.len().saturating_sub(MAX_FAVORITES);
        inner.favorites.drain(..extra);
        Prefs::save(inner);
    }

    pub fn remove_favorite_color(&self, color: Rgba) {
        let mut inner = self.lock();
        inner.favorites.retain(|c| !is_close(*c, color));
        Prefs::save(inner);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn background_presets(&self) -> Vec<BackgroundPreset> {
        self.lock().background_presets.clone()
    }

    /// Replaces the presets and writes them out.
    pub fn set_background_presets(&self, presets: Vec<BackgroundPreset>) {
        let mut inner = self.lock();
        inner.background_presets = presets;
        Prefs::save(inner);
    }

    /// Saves the current background under `name`, replacing a preset of that name (Swift
    /// `saveBackgroundPreset`). A blank name or no background saves nothing.
    pub fn save_background_preset(&self, name: &str, style: Option<&BackgroundStyle>) -> bool {
        let name = name.trim();
        let Some(style) = style else { return false };
        if name.is_empty() {
            return false;
        }
        let mut all = self.background_presets();
        all.retain(|p| p.name != name);
        all.push(BackgroundPreset { id: super::model::new_id(), name: name.to_owned(), style: style.clone() });
        self.set_background_presets(all);
        true
    }

    pub fn delete_background_preset(&self, id: Uuid) {
        let mut all = self.background_presets();
        all.retain(|p| p.id != id);
        self.set_background_presets(all);
    }
}

fn presets_json(presets: &[BackgroundPreset]) -> Value {
    Value::Array(presets.iter().map(|p| json!({ "id": p.id.to_string(), "name": p.name, "style": background_to_json(&p.style) })).collect())
}

/// Presets Swift would read; an entry it would refuse is skipped.
fn parse_presets(v: &Value) -> Vec<BackgroundPreset> {
    let Some(items) = v.as_array() else { return vec![] };
    items
        .iter()
        .filter_map(|p| {
            Some(BackgroundPreset {
                id: Uuid::parse(p["id"].as_str()?)?,
                name: p["name"].as_str()?.to_owned(),
                style: background_from_json(&p["style"]).ok()?,
            })
        })
        .collect()
}

/// Swift `RGBA.isClose(to:)`.
pub fn is_close(a: Rgba, b: Rgba) -> bool {
    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 0.02
}

fn rgba_json(c: &Rgba) -> Value {
    json!({ "r": c.r, "g": c.g, "b": c.b, "a": c.a })
}

fn parse_rgba(v: &Value) -> Option<Rgba> {
    Some(Rgba::new(v["r"].as_f64()?, v["g"].as_f64()?, v["b"].as_f64()?, v["a"].as_f64()?))
}

/// Swift's synthesized `ToolStyle` Codable: every key written and required.
fn style_json(s: &ToolStyle) -> Value {
    json!({
        "arrowStyle": s.arrow_style.raw(),
        "blurMode": s.blur_mode.raw(),
        "color": rgba_json(&s.color),
        "fontSize": s.font_size,
        "pixelBlock": s.pixel_block,
        "textStyle": s.text_style.raw(),
        "width": s.width,
    })
}

fn parse_style(v: &Value) -> Option<ToolStyle> {
    Some(ToolStyle {
        color: parse_rgba(&v["color"])?,
        width: v["width"].as_f64()?,
        arrow_style: ArrowStyle::from_raw(v["arrowStyle"].as_str()?)?,
        text_style: TextStylePreset::from_raw(v["textStyle"].as_str()?)?,
        font_size: v["fontSize"].as_f64()?,
        blur_mode: BlurMode::from_raw(v["blurMode"].as_str()?)?,
        pixel_block: v["pixelBlock"].as_i64()?,
    })
}

fn style_preset_json(p: &StylePreset) -> Value {
    json!({ "id": p.id.to_string(), "name": p.name, "style": style_json(&p.style), "tool": p.tool })
}

fn parse_style_presets(v: &Value) -> Vec<StylePreset> {
    let Some(items) = v.as_array() else { return vec![] };
    items
        .iter()
        .filter_map(|p| {
            Some(StylePreset {
                id: Uuid::parse(p["id"].as_str()?)?,
                name: p["name"].as_str()?.to_owned(),
                tool: p["tool"].as_str()?.to_owned(),
                style: parse_style(&p["style"])?,
            })
        })
        .collect()
}
