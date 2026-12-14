//! The action table (Swift `AppAction.swift`): one row per user intent. The menu panel, the
//! global shortcuts and the URL scheme all read it. Titles are deferred lookups, so a table built
//! once follows a language change.

use std::collections::{HashMap, HashSet};

use cornermark_l10n::{LocalizedText, tr, tr_args, tr_ctx, tr_key, tr_key_ctx};

/// Every action, named by its Swift `ActionID` raw value ([`ActionId::raw`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ActionId {
    AllInOne,
    Area,
    Window,
    Fullscreen,
    PreviousArea,
    Scrolling,
    Ocr,
    Timer,
    RecordScreen,
    RestoreOverlay,
    HideOverlays,
    History,
    Settings,
    CheckForUpdates,
    WhatsNew,
    OpenFile,
    Quit,
    Record,
    StopRecording,
    RecordTestWindow,
    PauseRecording,
    ResumeRecording,
    RestartRecording,
    DiscardRecording,
    EditRecording,
    RecordingCamera,
}

impl ActionId {
    /// The Swift raw value: settings keys (`customShortcuts`) and panel identifiers use it.
    pub const fn raw(self) -> &'static str {
        match self {
            ActionId::AllInOne => "allInOne",
            ActionId::Area => "area",
            ActionId::Window => "window",
            ActionId::Fullscreen => "fullscreen",
            ActionId::PreviousArea => "previousArea",
            ActionId::Scrolling => "scrolling",
            ActionId::Ocr => "ocr",
            ActionId::Timer => "timer",
            ActionId::RecordScreen => "recordScreen",
            ActionId::RestoreOverlay => "restoreOverlay",
            ActionId::HideOverlays => "hideOverlays",
            ActionId::History => "history",
            ActionId::Settings => "settings",
            ActionId::CheckForUpdates => "checkForUpdates",
            ActionId::WhatsNew => "whatsNew",
            ActionId::OpenFile => "openFile",
            ActionId::Quit => "quit",
            ActionId::Record => "record",
            ActionId::StopRecording => "stopRecording",
            ActionId::RecordTestWindow => "recordTestWindow",
            ActionId::PauseRecording => "pauseRecording",
            ActionId::ResumeRecording => "resumeRecording",
            ActionId::RestartRecording => "restartRecording",
            ActionId::DiscardRecording => "discardRecording",
            ActionId::EditRecording => "editRecording",
            ActionId::RecordingCamera => "recordingCamera",
        }
    }
}

/// Carbon modifier bits, as Swift stores them in settings (`cmdKey`, `shiftKey`, `optionKey`,
/// `controlKey`).
pub mod modifiers {
    pub const COMMAND: u32 = 1 << 8;
    pub const SHIFT: u32 = 1 << 9;
    pub const OPTION: u32 = 1 << 11;
    pub const CONTROL: u32 = 1 << 12;
}

/// How shortcuts are written: macOS symbols in Mac order, or Windows words (spec #64 story 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyLabels {
    Mac,
    Windows,
}

impl KeyLabels {
    /// This platform's convention.
    pub const CURRENT: KeyLabels = if cfg!(windows) { KeyLabels::Windows } else { KeyLabels::Mac };

    /// Whether this platform shows the Windows wording (decided 2026-12-14): Windows-only catalog
    /// strings in place of the Mac's ("Show in Explorer" for "Reveal in Finder").
    pub fn windows_wording() -> bool {
        KeyLabels::CURRENT == KeyLabels::Windows
    }
}

/// A modifier's name as Windows prints it in this language (`Strg` in German), for a bit of
/// [`modifiers`]: Ctrl, Alt, Shift or Win.
pub fn windows_key_name(bit: u32) -> String {
    match bit {
        modifiers::CONTROL => tr_ctx("Ctrl", "Windows key name"),
        modifiers::OPTION => tr_ctx("Alt", "Windows key name"),
        modifiers::SHIFT => tr_ctx("Shift", "Windows key name"),
        _ => tr_ctx("Win", "Windows key name"),
    }
}

/// `keys` written the Windows way in this language: the held modifiers' names in Windows order,
/// then `key`, joined by `+` (`Strg+S`).
pub fn windows_shortcut(bits: u32, key: &str) -> String {
    let mut parts = windows_modifiers(bits);
    parts.push(key.to_owned());
    parts.join("+")
}

/// A key and Carbon modifier bits (Swift `HotKey`). The key is a Carbon virtual key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HotKey {
    pub key_code: u32,
    pub modifiers: u32,
}

impl HotKey {
    pub const fn new(key_code: u32, modifiers: u32) -> HotKey {
        HotKey { key_code, modifiers }
    }

    /// The key's name: a letter, digit, F-key or symbol (Swift `HotKey.keyName`).
    pub fn key_name(self) -> String {
        if self.key_code == 49 {
            return tr("Space");
        }
        match key_name(self.key_code) {
            Some(name) => name.to_owned(),
            None => tr_args("Key {code}", &[("code", self.key_code.to_string().into())]),
        }
    }

    /// How a tile or Settings writes it: `⌃⇧2` on macOS, `Ctrl+Shift+2` on Windows.
    pub fn display_string(self, labels: KeyLabels) -> String {
        match labels {
            KeyLabels::Mac => {
                let mut s = String::new();
                for (bit, symbol) in [
                    (modifiers::CONTROL, "\u{2303}"),
                    (modifiers::OPTION, "\u{2325}"),
                    (modifiers::SHIFT, "\u{21E7}"),
                    (modifiers::COMMAND, "\u{2318}"),
                ] {
                    if self.modifiers & bit != 0 {
                        s.push_str(symbol);
                    }
                }
                s + &self.key_name()
            }
            KeyLabels::Windows => windows_shortcut(self.modifiers, &self.key_name()),
        }
    }

    /// The shortcut in words for a screen reader, which reads the symbols as nothing: "Control
    /// Shift 2" (Swift `HotKey.spokenString`).
    pub fn spoken_string(self, labels: KeyLabels) -> String {
        let mut parts = Vec::new();
        match labels {
            KeyLabels::Mac => {
                if self.modifiers & modifiers::CONTROL != 0 {
                    parts.push(tr("Control"));
                }
                if self.modifiers & modifiers::OPTION != 0 {
                    parts.push(tr("Option"));
                }
                if self.modifiers & modifiers::SHIFT != 0 {
                    parts.push(tr("Shift"));
                }
                if self.modifiers & modifiers::COMMAND != 0 {
                    parts.push(tr("Command"));
                }
            }
            KeyLabels::Windows => {
                // Alt and Win are read as the names printed on the keys.
                for bit in WINDOWS_ORDER.into_iter().filter(|bit| self.modifiers & bit != 0) {
                    parts.push(match bit {
                        modifiers::CONTROL => tr("Control"),
                        modifiers::SHIFT => tr("Shift"),
                        other => windows_key_name(other),
                    });
                }
            }
        }
        let name = self.key_name();
        parts.push(spoken_key(&name).unwrap_or(name));
        parts.join(" ")
    }
}

/// Windows order: Ctrl, Alt, Shift, Win.
const WINDOWS_ORDER: [u32; 4] = [modifiers::CONTROL, modifiers::OPTION, modifiers::SHIFT, modifiers::COMMAND];

/// The held modifiers' localized names, Windows order.
pub fn windows_modifiers(bits: u32) -> Vec<String> {
    WINDOWS_ORDER.into_iter().filter(|bit| bits & bit != 0).map(windows_key_name).collect()
}

/// The Carbon key code of the key named `name` on a US keyboard ("K", "2", "F5", "↩"), the
/// reverse of [`HotKey::key_name`]; Space is 49.
pub fn key_code_named(name: &str) -> Option<u32> {
    if name == " " {
        return Some(49);
    }
    (0..128).find(|code| key_name(*code) == Some(name))
}

fn key_name(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "A",
        11 => "B",
        8 => "C",
        2 => "D",
        14 => "E",
        3 => "F",
        5 => "G",
        4 => "H",
        34 => "I",
        38 => "J",
        40 => "K",
        37 => "L",
        46 => "M",
        45 => "N",
        31 => "O",
        35 => "P",
        12 => "Q",
        15 => "R",
        1 => "S",
        17 => "T",
        32 => "U",
        9 => "V",
        13 => "W",
        7 => "X",
        16 => "Y",
        6 => "Z",
        29 => "0",
        18 => "1",
        19 => "2",
        20 => "3",
        21 => "4",
        23 => "5",
        22 => "6",
        26 => "7",
        28 => "8",
        25 => "9",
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
        36 => "\u{21A9}",
        48 => "\u{21E5}",
        51 => "\u{232B}",
        123 => "\u{2190}",
        124 => "\u{2192}",
        125 => "\u{2193}",
        126 => "\u{2191}",
        24 => "=",
        27 => "-",
        33 => "[",
        30 => "]",
        41 => ";",
        39 => "'",
        43 => ",",
        47 => ".",
        44 => "/",
        42 => "\\",
        50 => "`",
        _ => return None,
    })
}

/// A symbol key's name in words.
fn spoken_key(name: &str) -> Option<String> {
    let key = match name {
        "\u{21A9}" => tr_key("Return"),
        "\u{21E5}" => tr_key("Tab"),
        "\u{232B}" => tr_key_ctx("Delete", "key name"),
        "\u{2190}" => tr_key("Left Arrow"),
        "\u{2192}" => tr_key("Right Arrow"),
        "\u{2191}" => tr_key("Up Arrow"),
        "\u{2193}" => tr_key("Down Arrow"),
        "=" => tr_key("Equals"),
        "-" => tr_key("Minus"),
        "[" => tr_key("Left Bracket"),
        "]" => tr_key("Right Bracket"),
        ";" => tr_key("Semicolon"),
        "'" => tr_key("Quote"),
        "," => tr_key("Comma"),
        "." => tr_key("Period"),
        "/" => tr_key("Slash"),
        "\\" => tr_key("Backslash"),
        "`" => tr_key("Grave"),
        _ => return None,
    };
    Some(key.text())
}

/// One row of the table.
pub struct ActionSpec {
    pub id: ActionId,
    title: LocalizedText,
    short_title: Option<LocalizedText>,
    /// The glyph's name in the design system's icon set (named after the SF Symbol Swift draws).
    pub symbol: &'static str,
    /// The default shortcut's Carbon key code; the modifiers are ⌃⇧ (plus ⌥ in the dev build).
    hot_key_code: Option<u32>,
    pub url_path: Option<&'static str>,
    /// Where the panel shows it: 0 the capture grid, 1 the overlay rows, 2 and up the footer.
    pub menu_group: Option<u8>,
}

impl ActionSpec {
    /// Read in the current language each time.
    pub fn title(&self) -> String {
        self.title.text()
    }

    /// The name on a capture tile, where the title would not fit.
    pub fn tile_title(&self) -> String {
        self.short_title.as_ref().unwrap_or(&self.title).text()
    }

    /// The default shortcut. The dev build adds Option, so it never collides with a running release.
    pub fn default_hot_key(&self, dev: bool) -> Option<HotKey> {
        let extra = if dev { modifiers::OPTION } else { 0 };
        self.hot_key_code.map(|code| HotKey::new(code, modifiers::CONTROL | modifiers::SHIFT | extra))
    }
}

macro_rules! spec {
    ($id:ident, $title:expr, $symbol:expr, $short:expr, $key:expr, $url:expr, $group:expr) => {
        ActionSpec {
            id: ActionId::$id,
            title: $title,
            short_title: $short,
            symbol: $symbol,
            hot_key_code: $key,
            url_path: $url,
            menu_group: $group,
        }
    };
}

/// The table, in Swift's order (`ActionTable.specs`).
pub fn specs() -> &'static [ActionSpec] {
    static SPECS: std::sync::OnceLock<Vec<ActionSpec>> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| {
        vec![
            spec!(
                AllInOne,
                tr_key("Capture All-in-One"),
                "camera.viewfinder",
                Some(tr_key("All-in-One")),
                Some(18),
                Some("all-in-one"),
                Some(0)
            ),
            spec!(Area, tr_key("Capture Area"), "rectangle.dashed", Some(tr_key("Area")), Some(19), Some("capture-area"), Some(0)),
            spec!(Window, tr_key("Capture Window"), "macwindow", Some(tr_key("Window")), Some(20), Some("capture-window"), Some(0)),
            spec!(
                Fullscreen,
                tr_key("Capture Fullscreen"),
                "macbook",
                Some(tr_key("Screen")),
                Some(21),
                Some("capture-fullscreen"),
                Some(0)
            ),
            spec!(
                PreviousArea,
                tr_key("Capture Previous Area"),
                "arrow.counterclockwise",
                Some(tr_key("Previous")),
                Some(23),
                Some("previous-area"),
                Some(0)
            ),
            spec!(
                Scrolling,
                tr_key("Capture Scrolling"),
                "arrow.up.and.down.square",
                Some(tr_key("Scroll")),
                Some(22),
                Some("scrolling"),
                Some(0)
            ),
            spec!(Ocr, tr_key("Capture Text (OCR)"), "text.viewfinder", Some(tr_key("Text")), Some(26), Some("ocr"), Some(0)),
            spec!(Timer, tr_key("Capture with Timer"), "timer", Some(tr_key("Timer")), Some(28), Some("timer"), Some(0)),
            spec!(RecordScreen, tr_key("Record Screen"), "record.circle", Some(tr_key("Record")), Some(25), Some("record-screen"), Some(0)),
            spec!(RestoreOverlay, tr_key("Restore Last Overlay"), "arrow.uturn.backward", None, None, Some("restore-overlay"), Some(1)),
            spec!(HideOverlays, tr_key("Hide Overlays"), "eye.slash", None, None, Some("hide-overlays"), Some(1)),
            spec!(History, tr_key("Capture History\u{2026}"), "clock", None, None, Some("history"), Some(2)),
            spec!(Settings, tr_key("Settings\u{2026}"), "gearshape", None, None, Some("settings"), Some(2)),
            spec!(
                CheckForUpdates,
                tr_key("Check for Updates\u{2026}"),
                "arrow.triangle.2.circlepath",
                None,
                None,
                Some("check-for-updates"),
                Some(2)
            ),
            spec!(WhatsNew, tr_key("What's New\u{2026}"), "sparkles", None, None, Some("whats-new"), Some(2)),
            spec!(OpenFile, tr_key("Open Image"), "photo", None, None, Some("open"), None),
            spec!(Record, tr_key("Record"), "record.circle", None, None, Some("record"), None),
            spec!(StopRecording, tr_key("Stop Recording"), "stop.circle", None, None, Some("record/stop"), None),
            spec!(PauseRecording, tr_key("Pause Recording"), "pause.fill", None, None, Some("record/pause"), None),
            spec!(ResumeRecording, tr_key("Resume Recording"), "play.fill", None, None, Some("record/resume"), None),
            spec!(RestartRecording, tr_key("Restart Recording"), "arrow.counterclockwise", None, None, Some("record/restart"), None),
            spec!(DiscardRecording, tr_key("Delete Recording"), "trash", None, None, Some("record/discard"), None),
            spec!(
                RecordingCamera,
                tr_key("Camera Full Screen"),
                "arrow.up.left.and.arrow.down.right",
                None,
                None,
                Some("record/camera"),
                None
            ),
            spec!(RecordTestWindow, tr_key("Show Recording Test Window"), "macwindow", None, None, Some("record/test-window"), None),
            spec!(EditRecording, tr_key("Edit Recording"), "slider.horizontal.3", None, None, Some("edit-recording"), None),
            spec!(Quit, tr_key("Quit Cornermark"), "power", None, None, None, Some(3)),
        ]
    })
}

/// The row for `id`.
pub fn spec(id: ActionId) -> &'static ActionSpec {
    specs().iter().find(|s| s.id == id).expect("every action has a row")
}

/// The shortcuts the user set (Swift `Settings.customShortcuts`, `disabledShortcuts`), plus how
/// this platform writes them and whether defaults carry the dev build's extra Option.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcuts {
    pub custom: HashMap<ActionId, HotKey>,
    pub disabled: HashSet<ActionId>,
    pub dev: bool,
    pub labels: KeyLabels,
}

impl Default for Shortcuts {
    fn default() -> Shortcuts {
        Shortcuts {
            custom: HashMap::new(),
            disabled: HashSet::new(),
            dev: crate::identity::current() == crate::identity::DEV,
            labels: KeyLabels::CURRENT,
        }
    }
}

impl Shortcuts {
    /// The shortcut `id` runs on: none when switched off, else the user's, else the default
    /// (Swift `Settings.hotKey(for:)`).
    pub fn hot_key(&self, id: ActionId) -> Option<HotKey> {
        if self.disabled.contains(&id) {
            return None;
        }
        self.custom.get(&id).copied().or_else(|| spec(id).default_hot_key(self.dev))
    }
}
