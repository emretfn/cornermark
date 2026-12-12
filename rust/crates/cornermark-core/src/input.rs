//! Clicks and key presses, and the marks a recording draws for them (Swift `InputEvents.swift`):
//! click rings that grow and fade, and a keystroke badge that enters, holds and fades. Recording
//! (R5) draws them into a video; the video editor (V4) draws them from a project's tracks.

use std::ops::BitOr;

use unicode_segmentation::UnicodeSegmentation;

use crate::document::raw_enum;
use crate::grid_position::GridPosition;

/// A mouse press, in points of the recorded area with the origin at its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickEvent {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// A key press as it is shown, such as `⇧⌘4`, `a` or `↩`. `is_command` is true when Command or
/// Control was held.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    pub t: f64,
    pub label: String,
    pub is_command: bool,
}

raw_enum!(
    /// Swift `ClickHighlight.Color`.
    ClickColor { Lemon = "lemon", White = "white", Orange = "orange", Red = "red", Green = "green" }
);
raw_enum!(
    /// Swift `ClickHighlight.Style`.
    ClickStyle { Outline = "outline", Filled = "filled" }
);
raw_enum!(
    /// Swift `ClickHighlight.Size`.
    ClickSize { Small = "small", Medium = "medium", Large = "large" }
);

impl ClickSize {
    /// The ring's full radius in points.
    pub fn radius(self) -> f64 {
        match self {
            ClickSize::Small => 14.0,
            ClickSize::Medium => 20.0,
            ClickSize::Large => 28.0,
        }
    }
}

/// Swift `ClickHighlight`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickHighlight {
    pub is_visible: bool,
    pub color: ClickColor,
    pub style: ClickStyle,
    pub size: ClickSize,
    /// Off draws a still ring for the whole lifetime.
    pub animates: bool,
}

impl ClickHighlight {
    /// Seconds a ring stays on screen after a press.
    pub const LIFETIME: f64 = 0.4;
}

impl Default for ClickHighlight {
    fn default() -> ClickHighlight {
        ClickHighlight { is_visible: false, color: ClickColor::Lemon, style: ClickStyle::Outline, size: ClickSize::Medium, animates: true }
    }
}

raw_enum!(
    /// Which keys a badge shows (Swift `KeystrokeDisplay.Keys`): `Shortcuts` only keys pressed
    /// with Command or Control.
    KeystrokeKeys { Shortcuts = "shortcuts", All = "all" }
);

impl KeystrokeKeys {
    pub fn admits(self, is_command: bool) -> bool {
        self == KeystrokeKeys::All || is_command
    }
}

raw_enum!(
    /// Swift `KeystrokeDisplay.Size`.
    KeystrokeSize { Small = "small", Medium = "medium", Large = "large" }
);

impl KeystrokeSize {
    /// The label's font size in points.
    pub fn font_size(self) -> f64 {
        match self {
            KeystrokeSize::Small => 18.0,
            KeystrokeSize::Medium => 24.0,
            KeystrokeSize::Large => 34.0,
        }
    }
}

raw_enum!(
    /// Swift `KeystrokeDisplay.Theme`.
    KeystrokeTheme { Dark = "dark", Light = "light" }
);

/// Swift `KeystrokeDisplay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeystrokeDisplay {
    pub is_visible: bool,
    pub keys: KeystrokeKeys,
    pub position: GridPosition,
    pub size: KeystrokeSize,
    pub theme: KeystrokeTheme,
}

impl KeystrokeDisplay {
    /// Seconds a badge stays fully shown after its last key.
    pub const HOLD: f64 = 1.6;
    pub const ENTER: f64 = 0.2;
    pub const FADE: f64 = 0.2;
    /// The longest text a badge shows, in characters as read. Older ones scroll off the front.
    pub const MAX_CHARACTERS: usize = 24;
}

impl Default for KeystrokeDisplay {
    fn default() -> KeystrokeDisplay {
        KeystrokeDisplay {
            is_visible: false,
            keys: KeystrokeKeys::Shortcuts,
            position: GridPosition::BottomCenter,
            size: KeystrokeSize::Medium,
            theme: KeystrokeTheme::Dark,
        }
    }
}

/// What a recording watches (Swift `InputCapture`). `keys: None` watches no keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCapture {
    pub clicks: bool,
    pub keys: Option<KeystrokeKeys>,
}

impl InputCapture {
    pub fn is_empty(&self) -> bool {
        !self.clicks && self.keys.is_none()
    }

    pub fn admits_key(&self, is_command: bool) -> bool {
        self.keys.is_some_and(|k| k.admits(is_command))
    }
}

/// The modifier keys held with a press (Swift `KeyModifiers`; Option is Alt, Command is the
/// Windows key on Windows).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyModifiers(pub u8);

impl KeyModifiers {
    pub const CONTROL: KeyModifiers = KeyModifiers(1);
    pub const OPTION: KeyModifiers = KeyModifiers(2);
    pub const SHIFT: KeyModifiers = KeyModifiers(4);
    pub const COMMAND: KeyModifiers = KeyModifiers(8);

    pub const fn empty() -> KeyModifiers {
        KeyModifiers(0)
    }

    pub fn contains(self, other: KeyModifiers) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn intersection(self, other: KeyModifiers) -> KeyModifiers {
        KeyModifiers(self.0 & other.0)
    }

    pub fn without(self, other: KeyModifiers) -> KeyModifiers {
        KeyModifiers(self.0 & !other.0)
    }
}

impl BitOr for KeyModifiers {
    type Output = KeyModifiers;
    fn bitor(self, rhs: KeyModifiers) -> KeyModifiers {
        KeyModifiers(self.0 | rhs.0)
    }
}

/// How a label names its modifiers: macOS menu glyphs (`⇧⌘4`), or Windows words (`Ctrl+Shift+4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLabelStyle {
    Mac,
    Windows,
}

impl KeyLabelStyle {
    /// This platform's convention.
    pub const CURRENT: KeyLabelStyle = if cfg!(windows) { KeyLabelStyle::Windows } else { KeyLabelStyle::Mac };
}

/// Swift `KeyLabel`: what a key press shows as.
pub struct KeyLabel;

impl KeyLabel {
    /// Keys whose glyph does not come from the keyboard layout, by macOS virtual key code.
    pub fn special_mac(code: u16) -> Option<&'static str> {
        Some(match code {
            36 => "\u{21A9}",
            76 => "\u{2324}",
            48 => "\u{21E5}",
            49 => "\u{2423}",
            51 => "\u{232B}",
            117 => "\u{2326}",
            53 => "esc",
            123 => "\u{2190}",
            124 => "\u{2192}",
            125 => "\u{2193}",
            126 => "\u{2191}",
            115 => "\u{2196}",
            119 => "\u{2198}",
            116 => "\u{21DE}",
            121 => "\u{21DF}",
            122 => "F1",
            120 => "F2",
            99 => "F3",
            118 => "F4",
            96 => "F5",
            97 => "F6",
            98 => "F7",
            100 => "F8",
            101 => "F9",
            109 => "F10",
            103 => "F11",
            111 => "F12",
            _ => return None,
        })
    }

    /// The same keys by Windows virtual-key code (`VK_RETURN`, `VK_TAB`, …).
    pub fn special_windows(vk: u32) -> Option<&'static str> {
        const F: [&str; 12] = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
        Some(match vk {
            0x0D => "\u{21A9}",
            0x09 => "\u{21E5}",
            0x20 => "\u{2423}",
            0x08 => "\u{232B}",
            0x2E => "\u{2326}",
            0x1B => "esc",
            0x25 => "\u{2190}",
            0x27 => "\u{2192}",
            0x28 => "\u{2193}",
            0x26 => "\u{2191}",
            0x24 => "\u{2196}",
            0x23 => "\u{2198}",
            0x21 => "\u{21DE}",
            0x22 => "\u{21DF}",
            0x70..=0x7B => F[(vk - 0x70) as usize],
            _ => return None,
        })
    }

    /// `special` is the key's glyph when it has one, `base` the character the key makes with no
    /// modifier, `typed` what it made with the held ones. A shortcut (Command or Control held)
    /// shows every modifier and the base key, so ⇧⌘4 reads as pressed. Anything else shows what
    /// was typed. `None` when the press shows nothing, such as a dead key.
    ///
    /// Windows: Ctrl+Alt is AltGr when it typed a character, which is typing, not a shortcut.
    pub fn make(special: Option<&str>, base: &str, typed: &str, modifiers: KeyModifiers, style: KeyLabelStyle) -> Option<KeyEvent> {
        let mut modifiers = modifiers;
        let alt_gr = KeyModifiers::CONTROL | KeyModifiers::OPTION;
        if style == KeyLabelStyle::Windows
            && modifiers.contains(alt_gr)
            && !modifiers.contains(KeyModifiers::COMMAND)
            && special.is_none()
            && visible(typed).is_some()
        {
            modifiers = modifiers.without(alt_gr);
        }
        let is_command = modifiers.contains(KeyModifiers::COMMAND) || modifiers.contains(KeyModifiers::CONTROL);
        let event = |label: String, is_command| Some(KeyEvent { t: 0.0, label, is_command });
        if is_command {
            let key = special.map(str::to_owned).or_else(|| visible(base).map(|b| b.to_uppercase()))?;
            return event(Self::symbols(modifiers, style) + &key, true);
        }
        if let Some(key) = special {
            let held = modifiers.intersection(KeyModifiers::OPTION | KeyModifiers::SHIFT);
            return event(Self::symbols(held, style) + key, false);
        }
        event(visible(typed)?, false)
    }

    /// In the order macOS menus print them (`⌃⌥⇧⌘`), or Windows' `Ctrl+Alt+Shift+Win+`.
    pub fn symbols(m: KeyModifiers, style: KeyLabelStyle) -> String {
        let names = match style {
            KeyLabelStyle::Mac => ["\u{2303}", "\u{2325}", "\u{21E7}", "\u{2318}"],
            KeyLabelStyle::Windows => ["Ctrl+", "Alt+", "Shift+", "Win+"],
        };
        [KeyModifiers::CONTROL, KeyModifiers::OPTION, KeyModifiers::SHIFT, KeyModifiers::COMMAND]
            .iter()
            .zip(names)
            .filter(|(k, _)| m.contains(**k))
            .map(|(_, n)| n)
            .collect()
    }
}

/// Swift `CharacterSet.controlCharacters` (Cc and Cf) and private-use characters.
fn hidden(c: char) -> bool {
    let u = c as u32;
    c.is_control()
        || matches!(
            u,
            0xAD | 0x600..=0x605
                | 0x61C
                | 0x6DD
                | 0x70F
                | 0x890..=0x891
                | 0x8E2
                | 0x180E
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0xFEFF
                | 0xFFF9..=0xFFFB
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D173..=0x1D17A
                | 0xE0001
                | 0xE0020..=0xE007F
                | 0xE000..=0xF8FF
                | 0xF0000..=0xFFFFD
                | 0x100000..=0x10FFFD
        )
}

fn visible(s: &str) -> Option<String> {
    let kept: String = s.chars().filter(|c| !hidden(*c)).collect();
    (!kept.is_empty()).then_some(kept)
}

/// One click mark at one instant, in points of the recorded area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickRing {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub opacity: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyBadge {
    pub text: String,
    pub scale: f64,
    pub opacity: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputOverlayState {
    pub rings: Vec<ClickRing>,
    pub badge: Option<KeyBadge>,
}

impl InputOverlayState {
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty() && self.badge.is_none()
    }
}

/// Swift `InputOverlay`.
pub struct InputOverlay;

impl InputOverlay {
    /// The marks at `t`. Events and `t` only have to share a clock, so raw recording times work as
    /// well as video times. Both slices are sorted by `t`.
    pub fn state(
        clicks: &[ClickEvent],
        keys: &[KeyEvent],
        highlight: &ClickHighlight,
        keystrokes: &KeystrokeDisplay,
        t: f64,
    ) -> InputOverlayState {
        let mut state = InputOverlayState::default();
        if highlight.is_visible {
            state.rings = clicks.iter().filter_map(|c| Self::ring(c, highlight, t)).collect();
        }
        if keystrokes.is_visible {
            let shown: Vec<&KeyEvent> = keys.iter().filter(|k| k.t <= t && keystrokes.keys.admits(k.is_command)).collect();
            state.badge = Self::badge(&shown, t);
        }
        state
    }

    pub fn ring(click: &ClickEvent, h: &ClickHighlight, t: f64) -> Option<ClickRing> {
        let age = t - click.t;
        if !(0.0..ClickHighlight::LIFETIME).contains(&age) {
            return None;
        }
        let r = h.size.radius();
        if !h.animates {
            return Some(ClickRing { x: click.x, y: click.y, radius: r, opacity: 1.0 });
        }
        let p = age / ClickHighlight::LIFETIME;
        let grow = 1.0 - (1.0 - (p / 0.6).min(1.0)).powi(3);
        let fade = if p < 0.45 { 1.0 } else { 1.0 - (p - 0.45) / 0.55 };
        Some(ClickRing { x: click.x, y: click.y, radius: r * (0.6 + 0.4 * grow), opacity: fade.max(0.0) })
    }

    fn badge(keys: &[&KeyEvent], t: f64) -> Option<KeyBadge> {
        let last = keys.last()?;
        let age = t - last.t;
        if age >= KeystrokeDisplay::HOLD + KeystrokeDisplay::FADE {
            return None;
        }
        let mut start = keys.len() - 1;
        if !last.is_command {
            while start > 0 && !keys[start - 1].is_command && keys[start].t - keys[start - 1].t < KeystrokeDisplay::HOLD {
                start -= 1;
            }
        }
        let mut text: String = keys[start..].iter().map(|k| k.label.as_str()).collect();
        let count = text.graphemes(true).count();
        if count > KeystrokeDisplay::MAX_CHARACTERS {
            text = text.graphemes(true).skip(count - KeystrokeDisplay::MAX_CHARACTERS).collect();
        }
        let since = t - keys[start].t;
        let enter = (since / KeystrokeDisplay::ENTER).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - enter).powi(3);
        let opacity = if age <= KeystrokeDisplay::HOLD {
            (since / 0.06).min(1.0)
        } else {
            1.0 - (age - KeystrokeDisplay::HOLD) / KeystrokeDisplay::FADE
        };
        Some(KeyBadge { text, scale: 0.9 + 0.1 * eased, opacity: opacity.clamp(0.0, 1.0) })
    }
}
