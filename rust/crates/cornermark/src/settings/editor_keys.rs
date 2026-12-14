//! The video editor's keys as Settings lists them (Swift `EditorShortcuts.all`, read by
//! `ShortcutsPane.editorGroups`). They work only while an editor is in front, so Settings lists
//! them and records nothing. The video editor (V tickets) answers from this same table.

use cornermark_l10n::{tr, tr_ctx};

/// A key of a chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordKey {
    Space,
    Escape,
    Delete,
    ForwardDelete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Letter(char),
}

/// Modifier bits of a chord (Swift `EditorChord.Modifiers`).
pub mod m {
    pub const CONTROL: u8 = 1;
    pub const OPTION: u8 = 2;
    pub const SHIFT: u8 = 4;
    pub const COMMAND: u8 = 8;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: ChordKey,
    pub modifiers: u8,
}

const fn c(key: ChordKey, modifiers: u8) -> Chord {
    Chord { key, modifiers }
}

impl Chord {
    /// This platform's way (Swift `EditorChord.display`): see [`Chord::display_for`].
    pub fn display(self) -> String {
        self.display_for(crate::actions::KeyLabels::CURRENT)
    }

    /// Mac order and symbols: control, option, shift, command, then the key. On Windows the
    /// editor's Command keys are Ctrl keys: `Ctrl+Shift+S` in the language's key names.
    pub fn display_for(self, labels: crate::actions::KeyLabels) -> String {
        if labels == crate::actions::KeyLabels::Windows {
            use crate::actions::modifiers as hot;
            let mut bits = 0;
            for (bit, windows) in [(m::CONTROL | m::COMMAND, hot::CONTROL), (m::OPTION, hot::OPTION), (m::SHIFT, hot::SHIFT)] {
                if self.modifiers & bit != 0 {
                    bits |= windows;
                }
            }
            return crate::actions::windows_shortcut(bits, &self.key_text());
        }
        let mut s = String::new();
        for (bit, symbol) in [(m::CONTROL, "\u{2303}"), (m::OPTION, "\u{2325}"), (m::SHIFT, "\u{21E7}"), (m::COMMAND, "\u{2318}")] {
            if self.modifiers & bit != 0 {
                s.push_str(symbol);
            }
        }
        s + &self.key_text()
    }

    /// The key alone, as the keys list writes it.
    fn key_text(self) -> String {
        match self.key {
            ChordKey::Space => tr("Space"),
            ChordKey::Escape => tr("Esc"),
            ChordKey::Delete => "\u{232B}".into(),
            ChordKey::ForwardDelete => "\u{2326}".into(),
            ChordKey::Left => "\u{2190}".into(),
            ChordKey::Right => "\u{2192}".into(),
            ChordKey::Up => "\u{2191}".into(),
            ChordKey::Down => "\u{2193}".into(),
            ChordKey::Home => tr("Home"),
            ChordKey::End => tr("End"),
            ChordKey::Letter(l) => l.to_uppercase().to_string(),
        }
    }

    /// The keys in words for screen readers (Swift `EditorChord.spoken`).
    pub fn spoken(self) -> String {
        let mut words = Vec::new();
        for (bit, word) in [(m::CONTROL, tr("Control")), (m::OPTION, tr("Option")), (m::SHIFT, tr("Shift")), (m::COMMAND, tr("Command"))] {
            if self.modifiers & bit != 0 {
                words.push(word);
            }
        }
        words.push(match self.key {
            ChordKey::Space => tr("Space"),
            ChordKey::Escape => tr("Escape"),
            ChordKey::Delete => tr_ctx("Delete", "key name"),
            ChordKey::ForwardDelete => tr("Forward Delete"),
            ChordKey::Left => tr("Left Arrow"),
            ChordKey::Right => tr("Right Arrow"),
            ChordKey::Up => tr("Up Arrow"),
            ChordKey::Down => tr("Down Arrow"),
            ChordKey::Home => tr("Home"),
            ChordKey::End => tr("End"),
            ChordKey::Letter(l) => l.to_uppercase().to_string(),
        });
        words.join(" ")
    }
}

/// Where a key is heard (Swift `EditorPlace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Window,
    Timeline,
    ZoomLane,
    ZoomTarget,
    App,
}

/// Settings' groups of editor commands (Swift `EditorCommand.Group`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Playback,
    Clips,
    Zooms,
    File,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Playback, Group::Clips, Group::Zooms, Group::File];

    pub fn title(self) -> String {
        match self {
            Group::Playback => tr("Video editor: playback"),
            Group::Clips => tr("Video editor: clips"),
            Group::Zooms => tr("Video editor: zooms"),
            Group::File => tr("Video editor: project and export"),
        }
    }
}

/// One editor command (Swift `EditorCommand`), by its raw value.
#[derive(Clone, Copy, Debug)]
pub struct Shortcut {
    pub command: &'static str,
    pub keys: &'static [Chord],
    pub place: Place,
    pub shift_enlarges: bool,
}

use ChordKey::*;
use Place::*;

const fn s(command: &'static str, keys: &'static [Chord], place: Place, shift_enlarges: bool) -> Shortcut {
    Shortcut { command, keys, place, shift_enlarges }
}

/// Every key the video editor answers, in Swift's order.
pub const ALL: &[Shortcut] = &[
    s("playPause", &[c(Space, 0)], Window, false),
    s("step", &[c(Left, 0), c(Right, 0)], Timeline, true),
    s("jump", &[c(Home, 0), c(End, 0)], Timeline, false),
    s("fullScreen", &[c(Letter('f'), m::CONTROL | m::COMMAND)], Window, false),
    s("escape", &[c(Escape, 0)], Window, false),
    s("split", &[c(Letter('b'), m::COMMAND)], Window, false),
    s("delete", &[c(Delete, 0), c(ForwardDelete, 0)], Window, false),
    s("trimStart", &[c(Left, m::OPTION), c(Right, m::OPTION)], Timeline, true),
    s("trimEnd", &[c(Left, m::OPTION | m::COMMAND), c(Right, m::OPTION | m::COMMAND)], Timeline, true),
    s("addZoom", &[c(Letter('z'), 0)], Window, false),
    s("duplicateZoom", &[c(Letter('d'), m::COMMAND)], Window, false),
    s("pickZoom", &[c(Left, 0), c(Right, 0)], ZoomLane, false),
    s("moveZoom", &[c(Left, m::OPTION), c(Right, m::OPTION)], ZoomLane, true),
    s("resizeZoom", &[c(Left, m::OPTION | m::COMMAND), c(Right, m::OPTION | m::COMMAND)], ZoomLane, true),
    s("moveTarget", &[c(Left, 0), c(Right, 0), c(Up, 0), c(Down, 0)], ZoomTarget, true),
    s("undo", &[c(Letter('z'), m::COMMAND)], Window, false),
    s("redo", &[c(Letter('z'), m::SHIFT | m::COMMAND)], Window, false),
    s("save", &[c(Letter('s'), m::COMMAND)], Window, false),
    s("saveAs", &[c(Letter('s'), m::SHIFT | m::COMMAND)], Window, false),
    s("openVideo", &[c(Letter('o'), m::COMMAND)], App, false),
    s("export", &[c(Letter('e'), m::COMMAND)], Window, false),
    s("exportFrame", &[c(Letter('e'), m::SHIFT | m::COMMAND)], Window, false),
];

impl Shortcut {
    pub fn group(&self) -> Group {
        match self.command {
            "playPause" | "step" | "jump" | "fullScreen" | "escape" => Group::Playback,
            "split" | "delete" | "trimStart" | "trimEnd" => Group::Clips,
            "addZoom" | "duplicateZoom" | "pickZoom" | "moveZoom" | "resizeZoom" | "moveTarget" => Group::Zooms,
            _ => Group::File,
        }
    }

    pub fn title(&self) -> String {
        match self.command {
            "playPause" => tr("Play or Pause"),
            "step" => tr("Step One Frame"),
            "jump" => tr("Go to Start or End"),
            "fullScreen" => tr("Full Screen Preview"),
            "escape" => tr("Exit Full Screen or Deselect"),
            "split" => tr("Split at Playhead"),
            "delete" => tr("Delete Clip or Zoom"),
            "trimStart" => tr("Trim Clip Start"),
            "trimEnd" => tr("Trim Clip End"),
            "addZoom" => tr("Add Zoom at Playhead"),
            "duplicateZoom" => tr("Duplicate Zoom"),
            "pickZoom" => tr("Select Previous or Next Zoom"),
            "moveZoom" => tr("Move Zoom"),
            "resizeZoom" => tr("Move Zoom End"),
            "moveTarget" => tr("Move Zoom Target"),
            "undo" => tr("Undo"),
            "redo" => tr("Redo"),
            "save" => tr("Save"),
            "saveAs" => tr("Save As"),
            "openVideo" => tr("Open Video"),
            "export" => tr("Export"),
            _ => tr("Export Current Frame as Image"),
        }
    }

    /// Where the keys work and what Shift adds (Swift `EditorShortcut.note`).
    pub fn note(&self) -> Option<String> {
        let place = match self.place {
            Timeline => Some(tr("With the timeline focused.")),
            ZoomLane => Some(tr("With the zoom lane focused.")),
            ZoomTarget => Some(tr("With a manual zoom's target frame focused.")),
            Window | App => None,
        };
        let step = match self.place {
            ZoomLane => tr("0.1 s a press, a second with Shift."),
            ZoomTarget => tr("1% of the picture a press, 10% with Shift."),
            _ => tr("A frame a press, a second with Shift."),
        };
        let detail = (self.command == "escape").then(|| tr("Also closes Animation Settings."));
        let parts: Vec<String> = [place, self.shift_enlarges.then_some(step), detail].into_iter().flatten().collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}
