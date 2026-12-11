//! The app's one view. Never opened in a real run (the app is windowless until the menu panel
//! arrives in milestone 2); headless runs render it, which is how tests see the app's state.

use cornermark_l10n::{self as l10n, tr, tr_args};
use rune::{Color, Cx, El, TextStyle, col, row, text};

use crate::{Shell, identity, language};

/// The view's size in points.
pub(crate) const SIZE: (f32, f32) = (360.0, 160.0);

pub(crate) fn view(s: &Shell, _: &mut Cx<Shell>) -> El {
    let small = || TextStyle::new(13.0, 400.0);
    // The link is what the system sent, shown as it is.
    let link = s.last_link.clone().unwrap_or_else(|| tr("None"));
    col()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(8.0)
        .fill(Color::WHITE)
        .dir(language::direction())
        .child(text(identity::current().name).key("name").font(TextStyle::new(17.0, 600.0)).color(Color::BLACK))
        .child(
            text(tr_args("Version {version}", &[("version", env!("CARGO_PKG_VERSION").into())]))
                .key("version")
                .font(small())
                .color(Color::BLACK),
        )
        .child(
            row()
                .gap(6.0)
                .child(text(tr("Language")).key("language-label").font(small()).color(Color::BLACK))
                .child(text(l10n::language().native_name()).key("language-name").font(small()).color(Color::BLACK)),
        )
        .child(text(link).key("last-link").font(small()).color(Color::BLACK))
        .children(s.last_link_report.clone().map(|r| text(r).key("link-report").font(small()).color(Color::BLACK)))
}
