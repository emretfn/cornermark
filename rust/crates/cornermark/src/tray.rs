//! The menu bar or tray item. Its click opens the menu panel; macOS has no menu on it (the Swift
//! status item toggles the panel on either button), Windows adds a right-click menu that quits,
//! as tray utilities there do (`docs/windows-deviations.md`).

use cornermark_l10n::{tr, tr_args};
use rune::{TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::identity::{self, Identity};
use crate::menu::model::UpdateState;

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

/// The text beside the icon: the development badge, then the update label when there is one
/// (Swift `statusTitle`; the recording timer is R2's). Empty when there is nothing to say.
pub fn status_title(id: Identity, update: &UpdateState) -> String {
    [title(id).to_owned(), update.status_label().unwrap_or_default()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// What VoiceOver and Narrator say for the item: its name, and whether an update waits.
pub fn accessibility_label(id: Identity, update: &UpdateState) -> String {
    if update.status_label().is_none() { id.name.to_owned() } else { tr_args("{name}, update available", &[("name", id.name.into())]) }
}

/// Shows `update` on the live item. Windows draws no text beside tray icons, so there the label
/// rides in the tooltip (`docs/windows-deviations.md`).
pub(crate) fn show_update(update: &UpdateState) {
    let id = identity::current();
    if let Ok(guard) = crate::panel::TRAY.lock()
        && let Some(t) = guard.as_ref()
    {
        t.set_title(status_title(id, update));
        let label = accessibility_label(id, update);
        t.set_accessibility_label(label.clone());
        if !cfg!(target_os = "macos") {
            t.set_tooltip(label);
        }
    }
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
