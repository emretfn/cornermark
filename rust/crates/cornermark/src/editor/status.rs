//! The status bar along the editor's bottom (Swift `StatusBar`): the source, crop and output
//! sizes and the annotation count, then the zoom between its out and in buttons, and Fit.

use cornermark_design::{IconButton, Role, Theme, size, space, text as type_};
use cornermark_l10n::{tr, tr_args, tr_plural_args};
use rune::{El, Tx, row, text};

use super::window::EditorWindow;
use crate::capture::overlay::readout_size;

/// The bar's height (Swift: control height + s4).
pub const HEIGHT: f32 = size::CONTROL + space::S4;

/// The readout on the leading side (Swift `StatusBar.update`).
pub fn info(s: &EditorWindow) -> String {
    let doc = s.model.document();
    let out = cornermark_render::plan(doc, Some(&s.assets)).canvas_size;
    let mut parts = vec![tr_args("Source {size}", &[("size", readout_size(doc.pixel_size.width, doc.pixel_size.height).into())])];
    if let Some(c) = doc.crop {
        parts.push(tr_args("Crop {size}", &[("size", readout_size(c.width(), c.height()).into())]));
    }
    parts.push(tr_args("Output {size} px", &[("size", readout_size(out.width, out.height).into())]));
    let count = doc.annotations.len() as i64;
    parts.push(tr_plural_args("{count} annotation", "{count} annotations", count, &[("count", count.into())]));
    parts.join("   ·   ")
}

/// A zoom button: out, in or fit.
#[derive(Clone, Copy)]
enum Zoom {
    Out,
    In,
    Fit,
}

/// A zoom button's tooltip with this platform's keys: `(⌘−)` on macOS, `(Ctrl+-)` in the
/// language's key names on Windows.
fn help(zoom: Zoom) -> String {
    if crate::actions::KeyLabels::windows_wording() {
        let keys = |key| crate::actions::windows_shortcut(crate::actions::modifiers::CONTROL, key);
        return match zoom {
            Zoom::Out => tr_args("Zoom out ({shortcut})", &[("shortcut", keys("-").into())]),
            Zoom::In => tr_args("Zoom in ({shortcut})", &[("shortcut", keys("+").into())]),
            Zoom::Fit => tr_args("Fit to window ({shortcut})", &[("shortcut", keys("0").into())]),
        };
    }
    match zoom {
        Zoom::Out => tr("Zoom out (⌘−)"),
        Zoom::In => tr("Zoom in (⌘+)"),
        Zoom::Fit => tr("Fit to window (⌘0)"),
    }
}

pub fn status_bar(s: &EditorWindow, t: Theme) -> El {
    let button = |symbol: &'static str, tip: String, key: &'static str, act: fn(&mut EditorWindow)| {
        IconButton::new(symbol, tip).build(t).key(key).on_press(move |s: &mut EditorWindow, tx: &mut Tx| {
            act(s);
            tx.instant();
        })
    };
    let zoom = text(crate::video_editor::audio::percent(s.zoom())).font(type_::READOUT).color(t.c(Role::TextPrimary)).key("status.zoom");
    let controls = row()
        .gap(space::S4)
        .items_center()
        .child(button("minus", help(Zoom::Out), "status.zoomOut", |s| s.zoom_by(0.8)))
        .child(row().w(44.0).justify_center().child(zoom))
        .child(button("plus", help(Zoom::In), "status.zoomIn", |s| s.zoom_by(1.25)))
        .child(button("arrow.up.left.and.down.right.and.arrow.up.right.and.down.left", help(Zoom::Fit), "status.fit", EditorWindow::fit));
    row()
        .key("editor.status")
        .w_full()
        .h(HEIGHT)
        .items_center()
        .pl(space::S16)
        .pr(space::S12)
        .fill(t.c(Role::BgSurface))
        .child(text(info(s)).font(type_::READOUT).color(t.c(Role::TextSecondary)).truncate().key("status.info"))
        .child(rune::el().grow(1.0).min_w(space::S8))
        .child(controls)
}
