//! The app's one view. Never opened in a real run (the app is windowless until the menu panel
//! arrives in milestone 2); headless runs render it, which is how tests see the app's state.

use rune::{Color, Cx, El, TextStyle, col, text};

use crate::{Shell, identity};

/// The view's size in points.
pub(crate) const SIZE: (f32, f32) = (360.0, 120.0);

pub(crate) fn view(s: &Shell, _: &mut Cx<Shell>) -> El {
    let link = s.last_link.clone().unwrap_or_else(|| "No link yet".to_owned());
    col()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(8.0)
        .fill(Color::WHITE)
        .child(text(identity::current().name).key("name").font(TextStyle::new(17.0, 600.0)).color(Color::BLACK))
        .child(text(link).key("last-link").font(TextStyle::new(13.0, 400.0)).color(Color::BLACK))
}
