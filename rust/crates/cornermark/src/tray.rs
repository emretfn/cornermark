//! The menu bar or tray item. Its click opens the menu panel; macOS has no menu on it (the Swift
//! status item toggles the panel on either button), Windows adds a right-click menu that quits,
//! as tray utilities there do (`docs/windows-deviations.md`).

use cornermark_l10n::{tr, tr_args};
use rune::{TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::identity::{self, Identity};
use crate::menu::model::UpdateState;
use crate::recording::{Phase, Status};

/// The menu item that quits, as the Swift app's panel calls it.
pub(crate) const QUIT: &str = "quit";

/// The right-click menu, in the current language: none on macOS, Quit Cornermark on Windows.
/// Built again when it opens and when the language changes.
pub fn menu() -> Vec<TrayItem> {
    if cfg!(target_os = "macos") { Vec::new() } else { vec![TrayItem::action(QUIT, tr("Quit Cornermark"))] }
}

/// What a click on the item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    TogglePanel,
    Quit,
    Nothing,
}

/// The click a tray event is. On macOS a secondary click arrives as `MenuOpened` (the item has
/// no menu) and toggles the panel, as Swift's status button does on either mouse button.
pub fn click(event: &TrayEvent) -> Click {
    match event {
        TrayEvent::Activate { .. } => Click::TogglePanel,
        TrayEvent::MenuOpened if cfg!(target_os = "macos") => Click::TogglePanel,
        TrayEvent::Menu(id) if id == QUIT => Click::Quit,
        _ => Click::Nothing,
    }
}

/// Text beside the icon: `DEV` in the development build, so it is never taken for the release
/// (Swift `AppVariant.statusBadge`). Updates and recording add theirs in later milestones.
pub fn title(id: Identity) -> &'static str {
    if id == identity::DEV { "DEV" } else { "" }
}

/// The text beside the icon: the development badge, then the length of a recording under way
/// (filming or paused), or Cleaning up voice… while a finished MP4's microphone is cleaned, else
/// the update label when there is one (Swift `statusTitle`). Empty when there is nothing to say.
pub fn status_title(id: Identity, update: &UpdateState, recording: Option<&Status>) -> String {
    let middle = match recording {
        Some(r) if r.phase.is_running() => r.time_text(),
        Some(r) if r.phase == Phase::CleaningVoice => r.spoken(),
        _ => update.status_label().unwrap_or_default(),
    };
    [title(id).to_owned(), middle].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// What VoiceOver and Narrator say for the item: its name with a running recording's status,
/// else whether an update waits (Swift `applyStatusLabel`).
pub fn accessibility_label(id: Identity, update: &UpdateState, recording: Option<&Status>) -> String {
    match recording {
        Some(r) if r.phase.is_running() || r.phase == Phase::CleaningVoice => {
            tr_args("{name}, {status}", &[("name", id.name.into()), ("status", r.spoken().into())])
        }
        _ if update.status_label().is_none() => id.name.to_owned(),
        _ => tr_args("{name}, update available", &[("name", id.name.into())]),
    }
}

/// Which icon the item shows (Swift `applyStatusLabel`): the viewfinder, the record mark while
/// filming, the pause mark while paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusIcon {
    Viewfinder,
    Recording,
    Paused,
}

pub fn status_icon(recording: Option<&Status>) -> StatusIcon {
    match recording.map(|r| r.phase) {
        Some(Phase::Recording) => StatusIcon::Recording,
        Some(Phase::Paused) => StatusIcon::Paused,
        _ => StatusIcon::Viewfinder,
    }
}

/// The recording status the live item shows now (the shell keeps it while a recording runs).
static RECORDING: std::sync::Mutex<Option<Status>> = std::sync::Mutex::new(None);
static UPDATE: std::sync::Mutex<Option<UpdateState>> = std::sync::Mutex::new(None);
static ICON: std::sync::Mutex<Option<StatusIcon>> = std::sync::Mutex::new(None);

/// Shows `update` on the live item. Windows draws no text beside tray icons, so there the label
/// rides in the tooltip (`docs/windows-deviations.md`).
pub(crate) fn show_update(update: &UpdateState) {
    *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(update.clone());
    refresh();
}

/// Shows a recording's status on the live item: the time beside the icon, four times a second
/// while it runs (Swift `controls.onStatus`).
pub(crate) fn show_recording(status: Status) {
    *RECORDING.lock().unwrap_or_else(|e| e.into_inner()) = (status.phase != Phase::Idle).then_some(status);
    refresh();
}

fn refresh() {
    let id = identity::current();
    let update = UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let recording = *RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(guard) = crate::panel::TRAY.lock()
        && let Some(t) = guard.as_ref()
    {
        t.set_title(status_title(id, &update, recording.as_ref()));
        let label = accessibility_label(id, &update, recording.as_ref());
        t.set_accessibility_label(label.clone());
        if !cfg!(target_os = "macos") {
            t.set_tooltip(label);
        }
        let icon = status_icon(recording.as_ref());
        let mut shown = ICON.lock().unwrap_or_else(|e| e.into_inner());
        if *shown != Some(icon) {
            *shown = Some(icon);
            if let Err(e) = t.set_icon(status_tray_icon(icon, cornermark_platform::tray_is_light())) {
                eprintln!("cornermark: tray icon: {e:?}");
            }
        }
    }
}

/// The tray icon for `icon`. The record mark is drawn in the danger colour and is not a template
/// (Swift tints `record.circle.fill` with `dangerText`); the others follow the menu bar.
pub(crate) fn status_tray_icon(icon: StatusIcon, light_tray: bool) -> TrayIcon {
    match icon {
        StatusIcon::Viewfinder => self::icon(light_tray),
        StatusIcon::Recording => {
            let (n, px) = record_rgba(light_tray);
            TrayIcon::rgba(n, n, px).point_size(18.0, 18.0).template(false)
        }
        StatusIcon::Paused => {
            let (n, px) = pause_rgba(light_tray);
            TrayIcon::rgba(n, n, px).point_size(18.0, 18.0).template(cfg!(target_os = "macos"))
        }
    }
}

/// A filled circle in the danger colour inside a ring (`record.circle.fill`), 36 px for 18 pt.
pub fn record_rgba(light_tray: bool) -> (u32, Vec<u8>) {
    let n = 36u32;
    let appearance = cornermark_design::Appearance { dark: !light_tray, ..Default::default() };
    let c = appearance.srgb(cornermark_design::Role::DangerText);
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let red = [byte(c.r), byte(c.g), byte(c.b), 255];
    let mut px = vec![0u8; (n * n * 4) as usize];
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let on = d <= 7.5 || (11.5..=14.0).contains(&d);
            if on {
                let i = ((y * n + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&red);
            }
        }
    }
    (n, px)
}

/// Two bars (`pause.fill`), 36 px for 18 pt, in the tray's ink.
pub fn pause_rgba(light_tray: bool) -> (u32, Vec<u8>) {
    let n = 36u32;
    let ink = if cfg!(target_os = "macos") || light_tray { [0, 0, 0, 255] } else { [255, 255, 255, 255] };
    let mut px = vec![0u8; (n * n * 4) as usize];
    for y in 8..28 {
        for x in (10..16).chain(20..26) {
            let i = ((y * n + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&ink);
        }
    }
    (n, px)
}

pub(crate) fn spec(id: Identity) -> TraySpec {
    TraySpec::new(id.bundle_id, id.name, icon(cornermark_platform::tray_is_light()))
        .tooltip(id.name)
        .menu(menu())
        .menu_on_primary_click(false)
}

/// The icon for a tray on a light (`true`) or dark taskbar.
pub(crate) fn icon(light_tray: bool) -> TrayIcon {
    let (n, px) = icon_rgba(light_tray);
    TrayIcon::rgba(n, n, px).point_size(18.0, 18.0).template(cfg!(target_os = "macos"))
}

/// A viewfinder: four corner brackets on transparent, 36 px for 18 pt, and its side in pixels.
/// Black on macOS, a template the menu bar tints, as the Swift app's `viewfinder` symbol is.
/// Windows draws tray icons as they are, so the ink follows the taskbar: white on a dark one,
/// black on a light one.
pub fn icon_rgba(light_tray: bool) -> (u32, Vec<u8>) {
    let (n, arm, w) = (36u32, 11u32, 3u32);
    let ink = if cfg!(target_os = "macos") || light_tray { [0, 0, 0, 255] } else { [255, 255, 255, 255] };
    let mut px = vec![0u8; (n * n * 4) as usize];
    let inset = 4u32;
    for y in 0..n {
        for x in 0..n {
            let (cx, cy) = (x.min(n - 1 - x), y.min(n - 1 - y));
            let (cx, cy) = (cx.wrapping_sub(inset), cy.wrapping_sub(inset));
            let on = (cx < w && cy < arm) || (cy < w && cx < arm);
            if on {
                let i = ((y * n + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&ink);
            }
        }
    }
    (n, px)
}
