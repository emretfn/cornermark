//! Global shortcuts (Swift `HotKey.swift`: `HotKeyManager`, `HotKeyBackend`): the settings'
//! shortcuts registered with the system, and how each registration went, so Settings can say.
//!
//! [`HotKeys`] maps shortcuts to registrations through a [`Registrar`]. The app's registrar is
//! [`RuneRegistrar`] (Rune's global shortcuts: Carbon `RegisterEventHotKey` on macOS, as Swift,
//! `RegisterHotKey` on Windows); tests use [`Fake`], which registers nothing with the system.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use cornermark_l10n::{tr, tr_args};
use rune::{App, AppHandle, Shortcut, ShortcutError, ShortcutId, Tx};

use crate::Shell;
use crate::actions::{self, ActionId, HotKey, Shortcuts, modifiers};
use crate::settings::HotKeyStatus;
use crate::settings::{SharedStore, lock as lock_settings};

/// Why the system refused a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// Another app or the system holds it (Carbon `eventHotKeyExistsErr`).
    Taken,
    /// Any other refusal, with the system's code.
    Code(i64),
}

/// Registers shortcuts with the system (Swift `HotKeyBackend`). A press of a registered key runs
/// its action.
pub trait Registrar: Send {
    fn register(&mut self, key: HotKey, action: ActionId) -> Result<(), RegisterError>;
    fn unregister_all(&mut self);
}

/// Why a shortcut is not working, kept so its message is written in the language of the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Duplicate(ActionId),
    Registration(RegisterError),
}

impl Failure {
    fn message(self) -> String {
        match self {
            Failure::Duplicate(other) => tr_args("Same shortcut as {action}", &[("action", actions::spec(other).title().into())]),
            Failure::Registration(RegisterError::Taken) if actions::KeyLabels::windows_wording() => tr("Taken by another app or Windows"),
            Failure::Registration(RegisterError::Taken) => tr("Taken by another app or macOS"),
            Failure::Registration(RegisterError::Code(code)) => {
                tr_args("Registration failed (error {code})", &[("code", code.to_string().into())])
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Unassigned,
    Registered,
    Failed(Failure),
}

/// The registrations and how each went (Swift `HotKeyManager`).
pub struct HotKeys {
    registrar: Box<dyn Registrar>,
    states: HashMap<ActionId, State>,
}

impl HotKeys {
    pub fn new(registrar: Box<dyn Registrar>) -> HotKeys {
        HotKeys { registrar, states: HashMap::new() }
    }

    /// Registers what `shortcuts` asks for, after letting go of everything registered before
    /// (Swift `apply(_:)`). Actions go in table order; a key already taken by an earlier action
    /// is not registered again, and says which action has it.
    pub fn apply(&mut self, shortcuts: &Shortcuts) {
        self.registrar.unregister_all();
        self.states.clear();
        let mut taken: HashMap<HotKey, ActionId> = HashMap::new();
        for spec in actions::specs() {
            let Some(key) = shortcuts.hot_key(spec.id) else {
                self.states.insert(spec.id, State::Unassigned);
                continue;
            };
            if let Some(other) = taken.get(&key) {
                self.states.insert(spec.id, State::Failed(Failure::Duplicate(*other)));
                continue;
            }
            taken.insert(key, spec.id);
            let state = match self.registrar.register(key, spec.id) {
                Ok(()) => State::Registered,
                Err(e) => State::Failed(Failure::Registration(e)),
            };
            self.states.insert(spec.id, state);
        }
    }

    /// How `id`'s registration went; unassigned until anything is applied.
    pub fn status(&self, id: ActionId) -> HotKeyStatus {
        match self.states.get(&id).copied().unwrap_or(State::Unassigned) {
            State::Unassigned => HotKeyStatus::Unassigned,
            State::Registered => HotKeyStatus::Registered,
            State::Failed(f) => HotKeyStatus::Failed(f.message()),
        }
    }

    /// Every action's status, empty until anything is applied (Swift `status`).
    pub fn statuses(&self) -> HashMap<ActionId, HotKeyStatus> {
        self.states.keys().map(|id| (*id, self.status(*id))).collect()
    }

    /// The shortcuts that are not working, and why, in the current language.
    pub fn failures(&self) -> HashMap<ActionId, String> {
        self.statuses()
            .into_iter()
            .filter_map(|(id, s)| match s {
                HotKeyStatus::Failed(m) => Some((id, m)),
                _ => None,
            })
            .collect()
    }
}

/// [`HotKeys`] shared by the app and the Settings window.
pub type SharedHotKeys = Arc<Mutex<HotKeys>>;

pub fn shared(keys: HotKeys) -> SharedHotKeys {
    Arc::new(Mutex::new(keys))
}

/// The lock, even after a panic elsewhere poisoned it.
pub fn lock(keys: &SharedHotKeys) -> MutexGuard<'_, HotKeys> {
    keys.lock().unwrap_or_else(|e| e.into_inner())
}

/// A registrar that registers nothing and refuses nothing: what a window made without the app
/// (headless tools) reads, where every shortcut stays unassigned until something applies.
pub struct Detached;

impl Registrar for Detached {
    fn register(&mut self, _: HotKey, _: ActionId) -> Result<(), RegisterError> {
        Ok(())
    }
    fn unregister_all(&mut self) {}
}

/// A registrar for tests: it remembers what was registered and refuses what it is told to.
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<FakeState>>);

#[derive(Default)]
struct FakeState {
    registered: Vec<(HotKey, ActionId)>,
    failing: HashMap<HotKey, RegisterError>,
    unregister_calls: usize,
}

impl Fake {
    fn state(&self) -> MutexGuard<'_, FakeState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes registering `key` fail with `error` from now on.
    pub fn fail(&self, key: HotKey, error: RegisterError) {
        self.state().failing.insert(key, error);
    }

    /// Lets every key register again.
    pub fn stop_failing(&self) {
        self.state().failing.clear();
    }

    /// What is registered now, in registration order.
    pub fn registered(&self) -> Vec<(HotKey, ActionId)> {
        self.state().registered.clone()
    }

    /// The action a press of `key` would run now.
    pub fn action_on(&self, key: HotKey) -> Option<ActionId> {
        self.state().registered.iter().find(|(k, _)| *k == key).map(|(_, a)| *a)
    }

    pub fn unregister_calls(&self) -> usize {
        self.state().unregister_calls
    }
}

impl Registrar for Fake {
    fn register(&mut self, key: HotKey, action: ActionId) -> Result<(), RegisterError> {
        let mut s = self.state();
        if let Some(e) = s.failing.get(&key) {
            return Err(*e);
        }
        s.registered.push((key, action));
        Ok(())
    }

    fn unregister_all(&mut self) {
        let mut s = self.state();
        s.registered.clear();
        s.unregister_calls += 1;
    }
}

/// The Rune accelerator for a Carbon key and modifiers: `⌃⇧2` is `ctrl+shift+2`, Command is
/// `super` (the Windows key on Windows). Keys stay physical US positions, as Carbon key codes
/// are. None for a key code Rune has no key for.
pub fn shortcut(key: HotKey) -> Option<Shortcut> {
    let name = rune_key_name(key.key_code)?;
    let mut accelerator = String::new();
    for (bit, word) in
        [(modifiers::CONTROL, "ctrl+"), (modifiers::OPTION, "alt+"), (modifiers::SHIFT, "shift+"), (modifiers::COMMAND, "super+")]
    {
        if key.modifiers & bit != 0 {
            accelerator.push_str(word);
        }
    }
    accelerator.push_str(name);
    accelerator.parse().ok()
}

/// Carbon virtual key code → Rune's physical key name (the inverse of Rune's own Carbon table).
fn rune_key_name(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "a",
        1 => "s",
        2 => "d",
        3 => "f",
        4 => "h",
        5 => "g",
        6 => "z",
        7 => "x",
        8 => "c",
        9 => "v",
        11 => "b",
        12 => "q",
        13 => "w",
        14 => "e",
        15 => "r",
        16 => "y",
        17 => "t",
        18 => "1",
        19 => "2",
        20 => "3",
        21 => "4",
        22 => "6",
        23 => "5",
        24 => "equal",
        25 => "9",
        26 => "7",
        27 => "minus",
        28 => "8",
        29 => "0",
        30 => "bracketright",
        31 => "o",
        32 => "u",
        33 => "bracketleft",
        34 => "i",
        35 => "p",
        36 => "enter",
        37 => "l",
        38 => "j",
        39 => "quote",
        40 => "k",
        41 => "semicolon",
        42 => "backslash",
        43 => "comma",
        44 => "slash",
        45 => "n",
        46 => "m",
        47 => "period",
        48 => "tab",
        49 => "space",
        50 => "backquote",
        51 => "backspace",
        53 => "escape",
        64 => "f17",
        79 => "f18",
        80 => "f19",
        90 => "f20",
        96 => "f5",
        97 => "f6",
        98 => "f7",
        99 => "f3",
        100 => "f8",
        101 => "f9",
        103 => "f11",
        105 => "f13",
        106 => "f16",
        107 => "f14",
        109 => "f10",
        111 => "f12",
        113 => "f15",
        114 => "insert",
        115 => "home",
        116 => "pageup",
        117 => "delete",
        118 => "f4",
        119 => "end",
        120 => "f2",
        121 => "pagedown",
        122 => "f1",
        123 => "left",
        124 => "right",
        125 => "down",
        126 => "up",
        _ => return None,
    })
}

/// Windows' `ERROR_HOTKEY_ALREADY_REGISTERED`, which Rune reports as a conflict.
const WINDOWS_TAKEN: i64 = 1409;

/// What Rune's refusal means for the message: macOS's taken key reads as Swift's; Windows has no
/// such message, so it shows its own error code (docs/windows-deviations.md).
fn register_error(e: ShortcutError) -> RegisterError {
    match e {
        ShortcutError::Conflict if cfg!(windows) => RegisterError::Code(WINDOWS_TAKEN),
        ShortcutError::Conflict => RegisterError::Taken,
        ShortcutError::Backend(text) => RegisterError::Code(text.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(UNKNOWN)),
        _ => RegisterError::Code(UNKNOWN),
    }
}

/// The code shown for a refusal that came without one (a key Rune cannot register).
const UNKNOWN: i64 = -1;

/// Registers through Rune's global shortcuts on the app: a press runs the action on the app's
/// state, as a menu item does (Swift `perform(id:)`).
pub struct RuneRegistrar {
    handle: AppHandle<Shell>,
    ids: Vec<ShortcutId>,
}

impl RuneRegistrar {
    pub fn new(handle: AppHandle<Shell>) -> RuneRegistrar {
        RuneRegistrar { handle, ids: Vec::new() }
    }
}

impl Registrar for RuneRegistrar {
    fn register(&mut self, key: HotKey, action: ActionId) -> Result<(), RegisterError> {
        let shortcut = shortcut(key).ok_or(RegisterError::Code(UNKNOWN))?;
        let id = self
            .handle
            .register_shortcut(shortcut, move |s: &mut Shell, tx: &mut Tx| s.perform(crate::menu::model::PanelItem::Action(action), tx))
            .map_err(register_error)?;
        self.ids.push(id);
        Ok(())
    }

    fn unregister_all(&mut self) {
        for id in self.ids.drain(..) {
            let _ = self.handle.unregister_shortcut(id);
        }
    }
}

/// Lets `app` take global shortcuts and registers the ones in the settings `store` as soon as
/// the app runs (Swift `installHotKeys`). Returns the registrations, for Settings to re-apply and
/// read.
pub fn install(app: App<Shell>, store: SharedStore) -> (App<Shell>, SharedHotKeys) {
    // Swift registers any key with a modifier, Shift alone included; Rune asks for ⌘, ⌃ or ⌥.
    let app = app.allow_unmodified_shortcuts();
    let keys = shared(HotKeys::new(Box::new(RuneRegistrar::new(app.handle()))));
    let applied = keys.clone();
    app.handle().update(move |_, _| {
        let shortcuts = lock_settings(&store).value().shortcuts();
        lock(&applied).apply(&shortcuts);
    });
    (app, keys)
}
