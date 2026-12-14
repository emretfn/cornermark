//! Watching clicks and key presses system-wide while a recording runs (Swift `LiveInputSource`):
//! a listen-only `CGEventTap` on macOS, low-level mouse and keyboard hooks (`WH_MOUSE_LL`,
//! `WH_KEYBOARD_LL`) on Windows. Both only observe; no event is changed or swallowed.
//!
//! [`watch`] never asks for a permission: on macOS, without Input Monitoring it answers
//! [`WatchError::NotPermitted`] and creates nothing. Only [`request_access`] shows the system's
//! prompt, and only a person turning clicks or keystrokes on leads there. Tests never call either
//! with a real watch: the recorder takes its input through `cornermark_record::input::InputSource`,
//! and tests give it a scripted one.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// A key press as the system saw it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawKey {
    /// The platform's key code: a macOS virtual key code, or a Windows virtual-key code.
    pub code: u32,
    /// What the key types with no modifier held.
    pub base: String,
    /// What it typed with the modifiers held.
    pub typed: String,
    pub control: bool,
    /// Option on macOS, Alt on Windows.
    pub option: bool,
    pub shift: bool,
    /// Command on macOS, the Windows key on Windows.
    pub command: bool,
    /// A repeat of a held key.
    pub repeat: bool,
    /// Secure input is on (a password field has the focus): the characters are not read.
    pub secure: bool,
}

/// Answers whether a password field has the keyboard focus. Windows has no secure-input flag, so
/// its keyboard hook asks UI Automation (`IsPassword` of the focused element) for every key;
/// tests give a fake.
pub trait FocusProbe {
    fn password_field_focused(&self) -> bool;
}

/// `key`, marked secure and stripped of its characters when `focus` says a password field has
/// the focus, the way macOS reports a key while secure input is on. A key already secure stays so.
pub fn guard_key(mut key: RawKey, focus: &dyn FocusProbe) -> RawKey {
    if key.secure || focus.password_field_focused() {
        key.secure = true;
        key.base.clear();
        key.typed.clear();
    }
    key
}

/// One click or key press.
#[derive(Clone, Debug, PartialEq)]
pub enum RawInput {
    /// A left or right mouse press, in global points (y up, as [`crate::pointer_location`]).
    Press {
        x: f64,
        y: f64,
    },
    Key(RawKey),
}

/// Why nothing watches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchError {
    /// Input Monitoring is not allowed (macOS). Nothing was asked.
    NotPermitted,
    /// The system refused the tap or hook.
    Failed(String),
}

/// Hears every click and key press, on the thread the system delivers them on.
pub type InputHandler = Arc<dyn Fn(RawInput) + Send + Sync>;

/// A running watch; dropping it removes the tap or hooks.
pub struct InputWatch {
    _watch: super::os::input::Watch,
}

static STARTED: AtomicU32 = AtomicU32::new(0);
static REQUESTS: AtomicU32 = AtomicU32::new(0);

/// Starts watching clicks (left and right presses) and/or key presses. Checks Input Monitoring
/// first, without asking.
pub fn watch(clicks: bool, keys: bool, deliver: InputHandler) -> Result<InputWatch, WatchError> {
    if !super::input_monitoring_allowed() {
        return Err(WatchError::NotPermitted);
    }
    let watch = super::os::input::watch(clicks, keys, deliver)?;
    STARTED.fetch_add(1, Ordering::SeqCst);
    Ok(InputWatch { _watch: watch })
}

/// Shows the system's Input Monitoring prompt (macOS `CGRequestListenEventAccess`). macOS shows it
/// only the first time an app asks, answers later calls without one, and the permission works only
/// after the app reopens. Windows needs no permission: true.
pub fn request_access() -> bool {
    REQUESTS.fetch_add(1, Ordering::SeqCst);
    super::os::input::request_access()
}

/// Taps or hooks created by this process (Swift `LiveInputSource.tapsCreated`), for the log and
/// for tests that prove none was.
pub fn watches_started() -> u32 {
    STARTED.load(Ordering::SeqCst)
}

/// Prompts shown by this process (Swift `LiveInputSource.requests`).
pub fn requests() -> u32 {
    REQUESTS.load(Ordering::SeqCst)
}
