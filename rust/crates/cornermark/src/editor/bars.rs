//! The property bar under the toolbar (Swift `PropertyBar`) and the crop frame drawn over the
//! canvas (Swift `CanvasView+Crop.drawCrop`).
//!
//! **Seam for E2.** The bar builds one control per [`PropertyKind`] of the style tool
//! ([`Tool::properties`]); E3 builds Mode (blur) and Block (pixelate). [`control`] returns `None`
//! for the kinds a later ticket builds (colour, width, size, arrow and text style), and the
//! presets menu that follows them in Swift is not built yet.

use cornermark_core::document::BlurMode;
use cornermark_core::geometry::Rect;
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, Role, Segments, Slider, Theme, radius, size, space, text as type_};
use cornermark_l10n::tr;
use rune::{El, Tx, el, row, text};

use super::crop::{self, CropAspect};
use super::model::Gesture;
use super::tools::{PropertyKind, Tool};
use super::window::EditorWindow;
use crate::capture::overlay::{readout_number, readout_size};

/// The bar's height (Swift: control height + s12).
pub const HEIGHT: f32 = size::CONTROL + space::S12;

fn caption(t: Theme, words: String) -> El {
    text(words).font(type_::CAPTION).color(t.c(Role::TextSecondary)).truncate()
}

fn divider(t: Theme) -> El {
    el().w(1.0).h(space::S16).fill(t.c(Role::Separator))
}

/// Swift `BlurMode.title`.
pub fn blur_mode_title(m: BlurMode) -> String {
    match m {
        BlurMode::Smooth => tr("Smooth"),
        BlurMode::Secure => tr("Secure"),
    }
}

pub fn property_bar(s: &EditorWindow, t: Theme) -> El {
    let mut bar = row().key("editor.propertyBar").w_full().h(HEIGHT).px(space::S16).gap(space::S12).center_y().fill(t.c(Role::BgSurface));
    let tool = s.model.tool();
    if tool == Tool::Crop {
        return crop_controls(s, t, bar);
    }
    if tool == Tool::Background {
        return bar.child(caption(t, tr("Pick a background, padding and corner radius in the panel on the right.")).key("prop.hint"));
    }
    let style_tool = s.model.style_tool();
    let controls: Vec<El> = style_tool.properties().iter().filter_map(|p| control(s, t, *p)).collect();
    if controls.is_empty() {
        let hint = if tool == Tool::Select {
            tr("Click to select. Drag to move, drag a handle to resize, double-click text to edit, Delete removes.")
        } else {
            tool.hint().unwrap_or_default()
        };
        return bar.child(caption(t, hint).key("prop.hint"));
    }
    for (i, c) in controls.into_iter().enumerate() {
        if i > 0 {
            bar = bar.child(divider(t));
        }
        bar = bar.child(c);
    }
    bar
}

/// The control for one style property, or `None` when this port does not build it yet.
pub fn control(s: &EditorWindow, t: Theme, kind: PropertyKind) -> Option<El> {
    let style = s.model.active_style();
    match kind {
        PropertyKind::BlurMode => {
            let titles: Vec<String> = BlurMode::ALL.iter().map(|m| blur_mode_title(*m)).collect();
            let labels: Vec<&str> = titles.iter().map(String::as_str).collect();
            let selected = BlurMode::ALL.iter().position(|m| *m == style.blur_mode).unwrap_or(0);
            let seg =
                Segments::labels(&labels).size(ComponentSize::Small).selected(selected).build(t, |s: &mut EditorWindow, i, tx: &mut Tx| {
                    let mode = BlurMode::ALL[i];
                    s.edit_style(|st| st.blur_mode = mode, "blurMode");
                    s.model.end_coalescing();
                    tx.instant();
                });
            Some(row().gap(space::S8).center_y().child(caption(t, tr("Mode"))).child(seg.key("prop.blurMode")))
        }
        PropertyKind::PixelBlock => {
            let doc = s.model.document();
            let scale = (doc.pixel_size.width.max(doc.pixel_size.height) / 1400.0).round().max(1.0);
            let value = style.pixel_block as f64;
            let shown = readout_number(style.pixel_block);
            let slider = Slider::new(tr("Block"), value, 3.0, 64.0 * scale).value_text(shown.clone()).build(
                t,
                |s: &mut EditorWindow, v: f64, tx: &mut Tx| {
                    s.edit_style(|st| st.pixel_block = v.round() as i64, "pixelBlock");
                    tx.instant();
                },
            );
            Some(
                row()
                    .gap(space::S8)
                    .center_y()
                    .child(caption(t, tr("Block")))
                    .child(slider.key("prop.pixelBlock"))
                    .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).a11y_hidden()),
            )
        }
        _ => None,
    }
}

fn crop_controls(s: &EditorWindow, t: Theme, bar: El) -> El {
    let titles: Vec<String> = CropAspect::ALL.iter().map(|a| a.title()).collect();
    let labels: Vec<&str> = titles.iter().map(String::as_str).collect();
    let current = s.model.crop_draft().map_or(CropAspect::Free, |d| d.aspect);
    let selected = CropAspect::ALL.iter().position(|a| *a == current).unwrap_or(0);
    let aspect =
        Segments::labels(&labels).size(ComponentSize::Small).selected(selected).build(t, |s: &mut EditorWindow, i, tx: &mut Tx| {
            s.model.set_crop_aspect(CropAspect::ALL[i]);
            tx.instant();
        });
    let button = |key: &'static str, title: String, variant: ButtonVariant, action: fn(&mut EditorWindow)| {
        Button::new(title).variant(variant).size(ComponentSize::Small).build(t).key(key).on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                action(s);
                s.refresh();
                tx.instant();
            },
        )
    };
    bar.child(aspect.key("crop.aspect"))
        .child(el().grow(1.0))
        .child(caption(t, tr("Return applies, Esc cancels")).key("crop.hint"))
        .child(el().w(space::S4))
        .child(
            row()
                .gap(space::S4)
                .center_y()
                .child(button("crop.reset", tr("Reset"), ButtonVariant::Ghost, |s| s.model.reset_crop()))
                .child(button("crop.cancel", tr("Cancel"), ButtonVariant::Ghost, |s| s.model.cancel_crop()).mr(space::S4))
                .child(button("crop.apply", tr("Apply"), ButtonVariant::Primary, |s| s.model.apply_crop())),
        )
}

fn at(r: [f32; 4]) -> El {
    el().size(r[2].max(0.0), r[3].max(0.0)).pin(Some(r[0]), Some(r[1]), None, None)
}

const BRACKET_ARM: f32 = 18.0;
const EDGE_BAR: f32 = 14.0;
const MARK_WIDTH: f32 = 3.0;
const MARK_HALO: f32 = 5.0;

/// The crop frame over the canvas, in the canvas element's points (Swift `drawCrop`): the scrim
/// outside the box, the thirds while it is being shaped, the frame with its halo, viewfinder
/// marks at the corners and edge midpoints, and the size chip.
pub fn crop_chrome(s: &EditorWindow, t: Theme) -> Vec<El> {
    let Some(draft) = s.model.crop_draft() else { return vec![] };
    let z = s.zoom() as f32;
    let r = crop::display_rect(draft, &s.display.plan);
    let (pw, ph) = (s.display.plan.canvas_size.width as f32 * z, s.display.plan.canvas_size.height as f32 * z);
    let b = [r.min_x() as f32 * z, r.min_y() as f32 * z, r.width() as f32 * z, r.height() as f32 * z];
    let (x0, y0, x1, y1) = (b[0], b[1], b[0] + b[2], b[1] + b[3]);
    let scrim = t.c(Role::BgScrim);
    let mut out = vec![
        at([0.0, 0.0, pw, y0]).fill(scrim),
        at([0.0, y1, pw, ph - y1]).fill(scrim),
        at([0.0, y0, x0, b[3]]).fill(scrim),
        at([x1, y0, pw - x1, b[3]]).fill(scrim),
    ];
    let line = |r: [f32; 4], c: rune::Color| at(r).fill(c);
    // The thirds only help while the box is being shaped.
    if matches!(s.model.gesture(), Gesture::Cropping(_)) {
        let c = t.c(Role::SelectionStroke).alpha(0.35);
        for i in 1..=2 {
            let f = i as f32 / 3.0;
            out.push(line([x0 + b[2] * f - 0.5, y0, 1.0, b[3]], c).key(format!("crop.third.v{i}")));
            out.push(line([x0, y0 + b[3] * f - 0.5, b[2], 1.0], c).key(format!("crop.third.h{i}")));
        }
    }
    // The frame: a wider halo under a hairline, so it reads on white.
    out.push(at([x0 - 1.25, y0 - 1.25, b[2] + 2.5, b[3] + 2.5]).border(2.5, t.c(Role::SelectionHalo)));
    out.push(at([x0 - 0.5, y0 - 0.5, b[2] + 1.0, b[3] + 1.0]).border(1.0, t.c(Role::SelectionStroke)).key("crop.frame"));
    // Marks: an L at each corner and a bar at each edge midpoint, centred on the frame line.
    let bar = EDGE_BAR.min(b[2].min(b[3]) / 4.0);
    let (arm_x, arm_y) = (BRACKET_ARM.min(b[2] / 4.0), BRACKET_ARM.min(b[3] / 4.0));
    let mut segments: Vec<[f32; 4]> = vec![]; // x, y, length, vertical (0/1)
    for (cx, dx) in [(x0, 1.0f32), (x1, -1.0)] {
        for (cy, dy) in [(y0, 1.0f32), (y1, -1.0)] {
            segments.push([cx.min(cx + dx * arm_x), cy, arm_x, 0.0]);
            segments.push([cx, cy.min(cy + dy * arm_y), arm_y, 1.0]);
        }
    }
    for y in [y0, y1] {
        segments.push([(x0 + x1) / 2.0 - bar / 2.0, y, bar, 0.0]);
    }
    for x in [x0, x1] {
        segments.push([x, (y0 + y1) / 2.0 - bar / 2.0, bar, 1.0]);
    }
    for (role, w) in [(Role::SelectionHalo, MARK_HALO), (Role::SelectionStroke, MARK_WIDTH)] {
        for s in &segments {
            // Miter joins: each arm runs half a line past the corner.
            let r = if s[3] == 0.0 { [s[0] - w / 2.0, s[1] - w / 2.0, s[2] + w, w] } else { [s[0] - w / 2.0, s[1] - w / 2.0, w, s[2] + w] };
            out.push(line(r, t.c(role)));
        }
    }
    out.push(readout_chip(draft.rect, b, [pw, ph], t));
    out
}

/// The size chip: inside the box's top-left corner when there is room clear of the marks, else
/// under the box, or over it when under would leave the canvas (Swift `drawCropReadout`).
fn readout_chip(rect: Rect, b: [f32; 4], page: [f32; 2], t: Theme) -> El {
    let label = readout_size(rect.width().round(), rect.height().round());
    let (tw, th) = rune::text::measure(&label, &[], type_::READOUT, None);
    let (cw, ch) = (tw + 2.0 * space::S8, th + 2.0 * space::S2);
    let room = 2.0 * space::S16;
    let (x, y) = if b[2] >= cw + room && b[3] >= ch + room {
        let inset = space::S8 + MARK_WIDTH / 2.0;
        (b[0] + inset, b[1] + inset)
    } else {
        let (x, mut y) = (b[0] + b[2] / 2.0 - cw / 2.0, b[1] + b[3] + space::S8);
        if y + ch > page[1] {
            let above = y - (b[3] + ch + 2.0 * space::S8);
            if above >= 0.0 {
                y = above;
            }
        }
        (x, y)
    };
    at([x, y, cw, ch])
        .key("crop.readout")
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .center()
        .child(text(label).font(type_::READOUT).color(t.c(Role::SelectionStroke)))
}
