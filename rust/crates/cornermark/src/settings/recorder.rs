//! The shortcut recorder (Swift `ShortcutRecorderView`): click it, then press the new shortcut.
//! Escape cancels, Delete switches the shortcut off, a key with no modifier is refused. Only one
//! recorder listens at a time, and only to keys sent to this window: no input tap is involved.

use cornermark_l10n::{tr, tr_args};
use rune::{Key, KeyEvent, Modifier, Mods};

use crate::actions::{ActionId, HotKey, KeyLabels, key_code_named, modifiers};

/// What the recorder is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// Waiting for a key; `held` are the Carbon modifier bits held now.
    Listening { held: u32 },
    /// The last key had no modifier.
    Refused,
}

/// Which shortcut is being recorded, and how far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recorder {
    pub action: Option<ActionId>,
    pub phase: Phase,
}

/// A recorded result: the action and its new shortcut, `None` for switched off.
pub type Recorded = (ActionId, Option<HotKey>);

impl Recorder {
    pub fn begin(&mut self, id: ActionId) {
        *self = Recorder { action: Some(id), phase: Phase::Listening { held: 0 } };
    }

    pub fn stop(&mut self) {
        *self = Recorder::default();
    }

    pub fn is_recording(&self, id: ActionId) -> bool {
        self.action == Some(id) && self.phase != Phase::Idle
    }

    /// What the recorder shows while it records (Swift `recordingPrompt`).
    pub fn prompt(&self, labels: KeyLabels) -> Option<String> {
        match self.phase {
            Phase::Idle => None,
            Phase::Listening { held: 0 } => Some(waiting_prompt()),
            Phase::Listening { held } => Some(modifier_symbols(held, labels) + "\u{2026}"),
            Phase::Refused => Some(modifier_hint(labels)),
        }
    }

    /// Takes a key sent to the window. `None`: not the recorder's (it is not recording).
    /// `Some(None)`: taken, nothing recorded. `Some(Some(r))`: `r` was recorded and recording ended.
    /// `base` is the character the key makes without modifiers, when known.
    pub fn key(&mut self, e: &KeyEvent, base: Option<char>) -> Option<Option<Recorded>> {
        let id = self.action?;
        if self.phase == Phase::Idle {
            return None;
        }
        let held = carbon_modifiers(e.mods);
        match &e.key {
            Key::Escape => {
                self.stop();
                Some(None)
            }
            Key::Backspace | Key::Delete => {
                self.stop();
                Some(Some((id, None)))
            }
            Key::Modifier { .. } => {
                self.phase = Phase::Listening { held };
                Some(None)
            }
            key => match key_code(key, base) {
                Some(code) if held != 0 => {
                    self.stop();
                    Some(Some((id, Some(HotKey::new(code, held)))))
                }
                _ => {
                    self.phase = Phase::Refused;
                    Some(None)
                }
            },
        }
    }
}

/// Swift `ShortcutRecorderView.waitingPrompt`.
pub fn waiting_prompt() -> String {
    tr("Type shortcut\u{2026}")
}

/// Swift `ShortcutRecorderView.modifierHint`; on Windows the keys' localized names.
pub fn modifier_hint(labels: KeyLabels) -> String {
    use crate::actions::windows_key_name as name;
    match labels {
        KeyLabels::Mac => tr("Add \u{2303} \u{2325} \u{21E7} or \u{2318}"),
        KeyLabels::Windows => tr_args(
            "Add {ctrl}, {alt}, {shift} or {win}",
            &[
                ("ctrl", name(modifiers::CONTROL).into()),
                ("alt", name(modifiers::OPTION).into()),
                ("shift", name(modifiers::SHIFT).into()),
                ("win", name(modifiers::COMMAND).into()),
            ],
        ),
    }
}

/// The held modifiers, Mac order (Swift `HotKey.modifierSymbols`), or Windows words.
pub fn modifier_symbols(bits: u32, labels: KeyLabels) -> String {
    match labels {
        KeyLabels::Mac => [
            (modifiers::CONTROL, "\u{2303}"),
            (modifiers::OPTION, "\u{2325}"),
            (modifiers::SHIFT, "\u{21E7}"),
            (modifiers::COMMAND, "\u{2318}"),
        ]
        .into_iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, mac)| mac)
        .collect(),
        KeyLabels::Windows => crate::actions::windows_modifiers(bits).into_iter().map(|n| n + "+").collect(),
    }
}

/// Carbon bits for what is held. On macOS `cmd` is ⌘; elsewhere `cmd` comes with Ctrl and the
/// Windows key is `logo`.
pub fn carbon_modifiers(m: Mods) -> u32 {
    let mut bits = 0;
    let command = if cfg!(target_os = "macos") { m.cmd || m.logo } else { m.logo };
    if command {
        bits |= modifiers::COMMAND;
    }
    if m.ctrl {
        bits |= modifiers::CONTROL;
    }
    if m.alt {
        bits |= modifiers::OPTION;
    }
    if m.shift {
        bits |= modifiers::SHIFT;
    }
    bits
}

/// The Carbon key code of a pressed key: the US key whose unmodified character is `base` (or what
/// was typed), an F-key, Return, Tab, the arrows, Space.
fn key_code(key: &Key, base: Option<char>) -> Option<u32> {
    let from_char = |c: char| key_code_named(&c.to_uppercase().to_string());
    match key {
        Key::Enter => Some(36),
        Key::Tab => Some(48),
        Key::Left => Some(123),
        Key::Right => Some(124),
        Key::Down => Some(125),
        Key::Up => Some(126),
        Key::Function(n) => key_code_named(&format!("F{n}")),
        Key::Command(c) => base.and_then(from_char).or_else(|| from_char(*c)),
        Key::Text(t) => base.and_then(from_char).or_else(|| t.chars().next().and_then(from_char)),
        _ => None,
    }
}

/// Whether `m` is a modifier key event (used by tests that send one).
pub fn modifier_event(modifier: Modifier, pressed: bool, mods: Mods) -> KeyEvent {
    KeyEvent { key: Key::Modifier { modifier, pressed }, mods }
}
