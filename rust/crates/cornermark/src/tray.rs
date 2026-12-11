//! The menu bar or tray item: an icon and a menu that quits.

use cornermark_l10n::tr;
use rune::{TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::identity::Identity;

/// The menu item that quits, as the Swift app's menu calls it.
pub(crate) const QUIT: &str = "quit";

/// The menu, in the current language. Built again when it opens and when the language changes.
pub fn menu() -> Vec<TrayItem> {
    vec![TrayItem::action(QUIT, tr("Quit Cornermark"))]
}

/// Whether a tray event asks the app to quit.
pub fn wants_quit(event: &TrayEvent) -> bool {
    matches!(event, TrayEvent::Menu(id) if id == QUIT)
}

pub(crate) fn spec(id: Identity) -> TraySpec {
    TraySpec::new(id.bundle_id, id.name, icon()).tooltip(id.name).menu(menu())
}

/// A viewfinder: four corner brackets, black on transparent, 36 px for 18 pt. A template on
/// macOS (the menu bar tints it), as the Swift app's `viewfinder` symbol is.
fn icon() -> TrayIcon {
    let (n, arm, w) = (36u32, 11u32, 3u32);
    let mut px = vec![0u8; (n * n * 4) as usize];
    let inset = 4u32;
    for y in 0..n {
        for x in 0..n {
            let (cx, cy) = (x.min(n - 1 - x), y.min(n - 1 - y));
            let (cx, cy) = (cx.wrapping_sub(inset), cy.wrapping_sub(inset));
            let on = (cx < w && cy < arm) || (cy < w && cx < arm);
            if on {
                let i = ((y * n + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
    TrayIcon::rgba(n, n, px).point_size(18.0, 18.0).template(cfg!(target_os = "macos"))
}
