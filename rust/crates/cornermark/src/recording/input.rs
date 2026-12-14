//! Clicks and keystrokes while recording (Swift `RecordingPreferences.inputCapture(for:)`,
//! `marks(for:)`, `AppEnvironment.inputSource`, `hasInputPermission`, `requestInputPermission`,
//! and `RecordingSourceToggles` for Input Monitoring).
//!
//! A video draws click rings and the keystroke badge into its frames. Keys are watched only while
//! the badge shows, since typed text can be private. Input Monitoring is read without asking; a
//! recording without it records anyway, says why the marks are missing and creates no tap. Only the
//! recording panel's Clicks or Keystrokes toggle, turned on while macOS has not asked yet, shows the
//! system's prompt, and the overlay closes first: macOS sends no answer to it, and the permission
//! works only after the app reopens.
//!
//! A scripted (isolated) instance replays [`InputScript::tour`] and never needs the permission.

use std::path::PathBuf;
use std::sync::Arc;

use cornermark_core::document::Rgba;
use cornermark_core::input::{
    ClickColor, ClickHighlight, ClickSize, ClickStyle, InputCapture, KeystrokeDisplay, KeystrokeKeys, KeystrokeSize, KeystrokeTheme,
};
use cornermark_design::{Appearance, Role};
use cornermark_record::input::{InputMarks, InputPacing, InputScript, InputSource, LiveInputSource, ScriptedInputSource};
use cornermark_render::input::InputInk;

use super::sources::{PermissionAnswer, SourceAccess};
use crate::settings::RecordingPreferences;
use crate::url_action::RecordingStyle;

/// Makes the input source for what a recording watches.
pub type MakeInput = Arc<dyn Fn(InputCapture) -> Option<Box<dyn InputSource>> + Send + Sync>;

/// Where a recording's clicks and keys come from.
#[derive(Clone)]
pub struct InputServices {
    /// Input Monitoring, read without asking.
    pub has_permission: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Shows the system's prompt and answers (macOS answers at once; the grant works after a reopen).
    pub request_permission: Arc<dyn Fn() -> bool + Send + Sync>,
    pub source: MakeInput,
    /// Whether the prompt was shown before (macOS reads Input Monitoring only as allowed or not;
    /// Swift `cornermark.inputMonitoringAsked`).
    pub asked: Arc<dyn Fn() -> bool + Send + Sync>,
    pub mark_asked: Arc<dyn Fn() + Send + Sync>,
}

/// `<data folder>/input-monitoring-asked` beside the settings file: present once the prompt was shown.
fn asked_file() -> Option<PathBuf> {
    crate::settings::location(crate::identity::current()).map(|p| p.with_file_name("input-monitoring-asked"))
}

impl InputServices {
    /// The real tap (macOS) or hooks (Windows).
    pub fn live() -> InputServices {
        InputServices {
            has_permission: Arc::new(cornermark_platform::input_monitoring_allowed),
            request_permission: Arc::new(cornermark_platform::input::request_access),
            source: Arc::new(|capture| Some(Box::new(LiveInputSource::new(capture)) as Box<dyn InputSource>)),
            asked: Arc::new(|| asked_file().is_some_and(|p| p.exists())),
            mark_asked: Arc::new(|| {
                if let Some(p) = asked_file() {
                    if let Some(dir) = p.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(p, b"");
                }
            }),
        }
    }

    /// The tour, replayed as time passes; permission reads as allowed and is never asked for.
    pub fn scripted() -> InputServices {
        InputServices {
            has_permission: Arc::new(|| true),
            request_permission: Arc::new(|| {
                eprintln!("cornermark: input monitoring request refused: a scripted instance never asks");
                false
            }),
            source: Arc::new(|capture| {
                Some(Box::new(ScriptedInputSource::new(InputScript::tour(), capture, InputPacing::Realtime)) as Box<dyn InputSource>)
            }),
            asked: Arc::new(|| false),
            mark_asked: Arc::new(|| {}),
        }
    }

    /// Scripted in an isolated debug instance, live otherwise.
    pub fn for_this_instance() -> InputServices {
        if crate::places::is_isolated() { InputServices::scripted() } else { InputServices::live() }
    }
}

/// The settings' click rings as Core's (the same values; Swift has one type).
pub fn highlight(p: &RecordingPreferences) -> ClickHighlight {
    let c = &p.clicks;
    ClickHighlight {
        is_visible: c.is_visible,
        color: ClickColor::from_raw(c.color.raw()).unwrap_or(ClickColor::Lemon),
        style: ClickStyle::from_raw(c.style.raw()).unwrap_or(ClickStyle::Outline),
        size: ClickSize::from_raw(c.size.raw()).unwrap_or(ClickSize::Medium),
        animates: c.animates,
    }
}

/// The settings' keystroke badge as Core's.
pub fn keystrokes(p: &RecordingPreferences) -> KeystrokeDisplay {
    let k = &p.keystrokes;
    KeystrokeDisplay {
        is_visible: k.is_visible,
        keys: KeystrokeKeys::from_raw(k.keys.raw()).unwrap_or(KeystrokeKeys::Shortcuts),
        position: k.position,
        size: KeystrokeSize::from_raw(k.size.raw()).unwrap_or(KeystrokeSize::Medium),
        theme: KeystrokeTheme::from_raw(k.theme.raw()).unwrap_or(KeystrokeTheme::Dark),
    }
}

/// What a recording watches (Swift `inputCapture(for:)`): keys only while shown, since typed text
/// can be private; a project keeps every click so rings can be added later.
pub fn capture(p: &RecordingPreferences, style: RecordingStyle) -> InputCapture {
    let k = keystrokes(p);
    InputCapture { clicks: style == RecordingStyle::Editing || p.clicks.is_visible, keys: k.is_visible.then_some(k.keys) }
}

/// The marks drawn into the picture (Swift `marks(for:)`): a project draws none, its marks stay
/// editable.
pub fn marks(p: &RecordingPreferences, style: RecordingStyle) -> Option<InputMarks> {
    (style != RecordingStyle::Editing).then(|| InputMarks { clicks: highlight(p), keystrokes: keystrokes(p), ink: design_ink() })
}

/// The marks' colours from the design tokens (Swift `InputOverlayInk.design`): rings in the accent
/// or the editor's swatches (never the status colours: a ring means a click), the badge dark or light.
pub fn design_ink() -> InputInk {
    let dark = Appearance { dark: true, ..Appearance::default() };
    let light = Appearance::default();
    let rgba = |a: Appearance, r: Role| {
        let c = a.srgb(r);
        Rgba::new(c.r, c.g, c.b, c.a)
    };
    let hex = |v: u32| Rgba::new(f64::from(v >> 16) / 255.0, f64::from((v >> 8) & 0xFF) / 255.0, f64::from(v & 0xFF) / 255.0, 1.0);
    InputInk {
        clicks: [rgba(dark, Role::AccentSolid), rgba(dark, Role::SelectionStroke), hex(0xF28C28), hex(0xE5303A), hex(0x2FBF5B)],
        halo: rgba(dark, Role::SelectionHalo),
        badge_fill: [rgba(dark, Role::BgHud), rgba(light, Role::BgRaised)],
        badge_text: [rgba(dark, Role::TextPrimary), rgba(light, Role::TextPrimary)],
        badge_border: [rgba(dark, Role::BorderSubtle), rgba(light, Role::Border)],
    }
}

/// The recording panel's Clicks and Keystrokes toggles (Swift `RecordingSourceToggles` for
/// Input Monitoring). `before_request` runs just before the prompt: the overlay closes, since
/// macOS sends no answer and the permission works only after the app reopens.
pub struct InputAccess {
    pub services: InputServices,
    pub before_request: Arc<dyn Fn() + Send + Sync>,
}

impl SourceAccess for InputAccess {
    fn answer(&self) -> Option<PermissionAnswer> {
        Some(if (self.services.has_permission)() {
            PermissionAnswer::Allowed
        } else if (self.services.asked)() {
            PermissionAnswer::Denied
        } else {
            PermissionAnswer::NotAsked
        })
    }

    fn request(&self, done: Box<dyn FnOnce(bool) + Send>) {
        (self.before_request)();
        (self.services.mark_asked)();
        done((self.services.request_permission)())
    }
}
