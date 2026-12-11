//! Settings (Swift `Settings.swift`, `SettingsWindow.swift`, `SettingsControls.swift`,
//! `AudioPane.swift`, `CameraPane.swift`): the model, where it is stored, what the window asks
//! of the system, and the window with its eight panes.

pub mod editor_keys;
pub mod form;
pub mod live;
mod model;
pub mod panes;
pub mod recorder;
mod store;
pub mod system;
pub mod window;

pub use model::*;
pub use store::{ISOLATED_ROOT, SettingsStore, SharedStore, location, lock, open_for, shared};
pub use window::{HotKeyStatus, Pane, SettingsWindow};
