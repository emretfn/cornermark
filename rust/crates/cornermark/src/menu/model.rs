//! What the panel shows, decided in one place (Swift `MenuPanelModel.swift`): which sections
//! exist, what each row is called, whether it is enabled. The view only draws it.

use cornermark_core::document::Uuid;
use cornermark_l10n::{tr, tr_args};

use crate::actions::{self, ActionId, Shortcuts};

/// Everything in the panel that can be pressed. The identity is also the command the press runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PanelItem {
    /// Any row of the action table, which includes the Update button and the All control.
    Action(ActionId),
    Recent(Uuid),
    TogglePinLock(Uuid),
    ClosePin(Uuid),
    UnlockAllPins,
    CloseAllPins,
}

impl PanelItem {
    /// The Swift accessibility identifier; the view keys each part by it.
    pub fn identifier(self) -> String {
        match self {
            PanelItem::Action(id) => format!("menu.action.{}", id.raw()),
            PanelItem::Recent(id) => format!("menu.recent.{id}"),
            PanelItem::TogglePinLock(id) => format!("menu.pin.lock.{id}"),
            PanelItem::ClosePin(id) => format!("menu.pin.close.{id}"),
            PanelItem::UnlockAllPins => "menu.pins.unlockAll".to_owned(),
            PanelItem::CloseAllPins => "menu.pins.closeAll".to_owned(),
        }
    }
}

/// The updater's state as the panel sees it (Swift `UpdateState`; [`crate::updates::UpdateState`]
/// is the updater's own).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking {
        manual: bool,
    },
    Available {
        version: String,
    },
    Installing {
        version: String,
    },
}

impl UpdateState {
    /// The panel shows an update row in place of the Check for updates row.
    pub fn shows_banner(&self) -> bool {
        matches!(self, UpdateState::Available { .. } | UpdateState::Installing { .. })
    }

    /// The short text beside the menu bar icon, none when there is nothing to point out.
    pub fn status_label(&self) -> Option<String> {
        match self {
            UpdateState::Available { .. } => Some(tr("Update")),
            UpdateState::Installing { .. } => Some(tr("Updating\u{2026}")),
            UpdateState::Idle | UpdateState::Checking { .. } => None,
        }
    }

    /// The panel row's title.
    pub fn menu_title(&self) -> String {
        match self {
            UpdateState::Idle => tr("Check for Updates\u{2026}"),
            UpdateState::Checking { .. } => tr("Checking for Updates\u{2026}"),
            UpdateState::Available { version } => tr_args("Install Cornermark {version}\u{2026}", &[("version", version.as_str().into())]),
            UpdateState::Installing { version } => {
                tr_args("Installing Cornermark {version}\u{2026}", &[("version", version.as_str().into())])
            }
        }
    }

    /// Whether the panel row can be chosen.
    pub fn menu_enabled(&self) -> bool {
        matches!(self, UpdateState::Idle | UpdateState::Available { .. })
    }
}

/// Where a recording is (Swift `RecordingController.Phase`; recording is milestone 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordingPhase {
    #[default]
    Idle,
    CountingDown(u32),
    Recording,
    Paused,
    Stopping,
    CleaningVoice,
}

impl RecordingPhase {
    /// Filming or paused.
    pub fn is_running(self) -> bool {
        matches!(self, RecordingPhase::Recording | RecordingPhase::Paused)
    }
}

/// A pinned screenshot (Swift `PinSummary`; pins are C7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinSummary {
    pub id: Uuid,
    pub title: String,
    pub is_locked: bool,
}

/// A capture in the history (the parts of Swift `CaptureRecord` the panel reads; history is C8).
#[derive(Clone, Debug, PartialEq)]
pub struct RecentCapture {
    pub id: Uuid,
    /// Seconds since 1970.
    pub created_at: f64,
    /// The kind's title, such as "Area" (Swift `CaptureKind.title`).
    pub kind_title: String,
    pub is_recording: bool,
}

/// What the panel is made from (Swift `MenuPanelModel.make`'s arguments).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelInputs {
    pub shortcuts: Shortcuts,
    pub update: UpdateState,
    pub overlays_hidden: bool,
    pub can_restore_overlay: bool,
    pub pins: Vec<PinSummary>,
    pub recording: RecordingPhase,
    /// None when no camera shows, else whether it fills the recording.
    pub camera_full_screen: Option<bool>,
    pub microphone_silent: bool,
    pub recent: Vec<RecentCapture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateBanner {
    pub symbol: &'static str,
    pub title: String,
    pub detail: String,
    /// None while installing, when there is nothing left to press.
    pub button: Option<PanelItem>,
    pub button_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub item: PanelItem,
    pub symbol: &'static str,
    pub title: String,
    /// None when the user switched the shortcut off.
    pub shortcut: Option<String>,
    pub accessibility_label: String,
    /// Off while it would do nothing, like Stop while a finished recording is saved.
    pub is_enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub item: PanelItem,
    pub capture: RecentCapture,
    pub accessibility_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub item: PanelItem,
    pub symbol: &'static str,
    pub title: String,
    pub is_enabled: bool,
    /// Throws work away, so it is drawn in the danger colour.
    pub is_destructive: bool,
}

impl Row {
    fn new(item: PanelItem, symbol: &'static str, title: String, is_enabled: bool) -> Row {
        Row { item, symbol, title, is_enabled, is_destructive: false }
    }

    /// The title without its ellipsis.
    pub fn accessibility_label(&self) -> String {
        self.title.replace('\u{2026}', "")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub id: Uuid,
    pub title: String,
    pub is_locked: bool,
}

impl Pin {
    pub fn lock(&self) -> PanelItem {
        PanelItem::TogglePinLock(self.id)
    }

    pub fn close(&self) -> PanelItem {
        PanelItem::ClosePin(self.id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Update(UpdateBanner),
    Captures(Vec<Tile>),
    Recent { header: String, all: PanelItem, items: Vec<Recent> },
    Rows(Vec<Row>),
    Pins { header: String, pins: Vec<Pin>, bulk: Vec<Row> },
    Footer(Vec<Row>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuPanelModel {
    pub sections: Vec<Section>,
}

/// Tiles per grid row.
pub const COLUMNS: usize = 3;
/// Recent captures shown.
pub const RECENT_LIMIT: usize = 3;

/// The footer in the order it is shown. An action with a menu group missing here still appears, after these.
const FOOTER_ORDER: [ActionId; 5] = [ActionId::History, ActionId::WhatsNew, ActionId::CheckForUpdates, ActionId::Settings, ActionId::Quit];

impl MenuPanelModel {
    /// The panel for `inputs`. `date_text` writes a capture's date (seconds since 1970).
    pub fn make(inputs: &PanelInputs, date_text: &dyn Fn(f64) -> String) -> MenuPanelModel {
        let mut sections = Vec::new();
        let labels = inputs.shortcuts.labels;

        if let Some(banner) = banner(&inputs.update) {
            sections.push(Section::Update(banner));
        }

        let tiles = actions::specs()
            .iter()
            .filter(|s| s.menu_group == Some(0))
            .map(|spec| {
                let key = inputs.shortcuts.hot_key(spec.id);
                let spoken = |action: String| match key {
                    Some(k) => {
                        tr_args("{action}, {shortcut}", &[("action", action.as_str().into()), ("shortcut", k.spoken_string(labels).into())])
                    }
                    None => action,
                };
                let shortcut = key.map(|k| k.display_string(labels));
                // While a recording runs, its tile stops it. While a finished one is saved, or its
                // voice cleaned, nothing can be stopped.
                if spec.id == ActionId::RecordScreen && inputs.recording != RecordingPhase::Idle {
                    return Tile {
                        item: PanelItem::Action(spec.id),
                        symbol: "stop.circle",
                        title: tr("Stop"),
                        shortcut,
                        accessibility_label: spoken(actions::spec(ActionId::StopRecording).title()),
                        is_enabled: !matches!(inputs.recording, RecordingPhase::Stopping | RecordingPhase::CleaningVoice),
                    };
                }
                Tile {
                    item: PanelItem::Action(spec.id),
                    symbol: spec.symbol,
                    title: spec.tile_title(),
                    shortcut,
                    accessibility_label: spoken(spec.title()),
                    is_enabled: true,
                }
            })
            .collect();
        sections.push(Section::Captures(tiles));

        // The bar never takes the keyboard, so pausing, restarting and deleting by keyboard happens here.
        if inputs.recording.is_running() {
            let pause = actions::spec(if inputs.recording == RecordingPhase::Paused {
                ActionId::ResumeRecording
            } else {
                ActionId::PauseRecording
            });
            let restart = actions::spec(ActionId::RestartRecording);
            let discard = actions::spec(ActionId::DiscardRecording);
            let mut rows = vec![
                Row::new(PanelItem::Action(pause.id), pause.symbol, pause.title(), true),
                Row::new(PanelItem::Action(restart.id), restart.symbol, tr("Discard and Restart"), true),
                Row { is_destructive: true, ..Row::new(PanelItem::Action(discard.id), discard.symbol, discard.title(), true) },
            ];
            // The camera's bubble never takes the keyboard either, so its click has a row here.
            if let Some(full) = inputs.camera_full_screen {
                rows.push(Row::new(
                    PanelItem::Action(ActionId::RecordingCamera),
                    if full { "arrow.down.right.and.arrow.up.left" } else { "arrow.up.left.and.arrow.down.right" },
                    if full { tr("Shrink Camera to Bubble") } else { tr("Fill with Camera") },
                    true,
                ));
            }
            // The bar's No sound badge says what, and this row says what to do.
            if inputs.microphone_silent {
                rows.push(Row::new(
                    PanelItem::Action(ActionId::Settings),
                    "mic.slash.fill",
                    tr("No sound from the microphone. Check that it is not muted."),
                    false,
                ));
            }
            sections.push(Section::Rows(rows));
        }

        let mut newest = inputs.recent.clone();
        // Newest first; equal dates keep their order, as Swift's stable sort does.
        newest.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
        newest.truncate(RECENT_LIMIT);
        let has_recent = !newest.is_empty();
        if has_recent {
            let items = newest
                .into_iter()
                .map(|capture| {
                    let args = [("kind", capture.kind_title.as_str().into()), ("date", date_text(capture.created_at).into())];
                    let label = if capture.is_recording {
                        tr_args("{kind} recording, {date}", &args)
                    } else {
                        tr_args("{kind} capture, {date}", &args)
                    };
                    Recent { item: PanelItem::Recent(capture.id), capture, accessibility_label: label }
                })
                .collect();
            sections.push(Section::Recent { header: tr("Recent"), all: PanelItem::Action(ActionId::History), items });
        }

        let overlay_rows = actions::specs()
            .iter()
            .filter(|s| s.menu_group == Some(1))
            .map(|spec| {
                let item = PanelItem::Action(spec.id);
                match spec.id {
                    ActionId::HideOverlays if inputs.overlays_hidden => Row::new(item, "eye", tr("Show Overlays"), true),
                    ActionId::RestoreOverlay => Row::new(item, spec.symbol, spec.title(), inputs.can_restore_overlay),
                    _ => Row::new(item, spec.symbol, spec.title(), true),
                }
            })
            .collect();
        sections.push(Section::Rows(overlay_rows));

        if !inputs.pins.is_empty() {
            let pins = inputs.pins.iter().map(|p| Pin { id: p.id, title: p.title.clone(), is_locked: p.is_locked }).collect();
            let bulk = if inputs.pins.len() > 1 {
                vec![
                    Row::new(PanelItem::UnlockAllPins, "lock.open", tr("Unlock all"), true),
                    Row::new(PanelItem::CloseAllPins, "xmark", tr("Close all"), true),
                ]
            } else {
                Vec::new()
            };
            sections.push(Section::Pins { header: tr("Pinned screenshots"), pins, bulk });
        }

        sections.push(Section::Footer(footer(&inputs.update, has_recent)));
        MenuPanelModel { sections }
    }

    /// The rows the keyboard walks, top to bottom. A row with several items is one the arrows also
    /// move across. Disabled rows are skipped, because Return on them would do nothing.
    pub fn focus_rows(&self) -> Vec<Vec<PanelItem>> {
        let mut rows = Vec::new();
        for section in &self.sections {
            match section {
                Section::Update(banner) => rows.extend(banner.button.map(|b| vec![b])),
                Section::Captures(tiles) => {
                    let ids: Vec<_> = tiles.iter().filter(|t| t.is_enabled).map(|t| t.item).collect();
                    rows.extend(ids.chunks(COLUMNS).map(<[_]>::to_vec));
                }
                Section::Recent { all, items, .. } => {
                    rows.push(vec![*all]);
                    rows.push(items.iter().map(|r| r.item).collect());
                }
                Section::Rows(list) | Section::Footer(list) => rows.extend(list.iter().filter(|r| r.is_enabled).map(|r| vec![r.item])),
                Section::Pins { pins, bulk, .. } => {
                    for pin in pins {
                        rows.push(vec![pin.lock()]);
                        rows.push(vec![pin.close()]);
                    }
                    rows.extend(bulk.iter().filter(|r| r.is_enabled).map(|r| vec![r.item]));
                }
            }
        }
        rows
    }
}

fn banner(update: &UpdateState) -> Option<UpdateBanner> {
    let (version, installing) = match update {
        UpdateState::Available { version } => (version, false),
        UpdateState::Installing { version } => (version, true),
        UpdateState::Idle | UpdateState::Checking { .. } => return None,
    };
    let v = || [("version", version.as_str().into())];
    Some(UpdateBanner {
        symbol: "arrow.down.circle",
        title: tr_args("Cornermark {version}", &v()),
        detail: if installing { tr("Installing\u{2026}") } else { tr("Ready to install") },
        button: (!installing).then_some(PanelItem::Action(ActionId::CheckForUpdates)),
        button_label: if installing { String::new() } else { tr_args("Update to Cornermark {version}", &v()) },
    })
}

fn footer(update: &UpdateState, has_recent: bool) -> Vec<Row> {
    let mut candidates: Vec<(usize, &actions::ActionSpec)> = actions::specs()
        .iter()
        .enumerate()
        .filter(|(_, spec)| match spec.menu_group {
            Some(g) if g >= 2 => match spec.id {
                // The All control above the recents opens the history; without recents the footer keeps the way in.
                ActionId::History => !has_recent,
                ActionId::CheckForUpdates => !update.shows_banner(),
                _ => true,
            },
            _ => false,
        })
        .collect();
    let rank = |id: ActionId| FOOTER_ORDER.iter().position(|f| *f == id).unwrap_or(FOOTER_ORDER.len());
    candidates.sort_by_key(|(offset, spec)| (rank(spec.id), *offset));
    candidates
        .into_iter()
        .map(|(_, spec)| match spec.id {
            ActionId::CheckForUpdates => Row::new(PanelItem::Action(spec.id), spec.symbol, update.menu_title(), update.menu_enabled()),
            _ => Row::new(PanelItem::Action(spec.id), spec.symbol, spec.title(), true),
        })
        .collect()
}
