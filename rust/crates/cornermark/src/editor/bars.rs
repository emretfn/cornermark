//! The property bar under the toolbar (Swift `PropertyBar`) and the crop frame drawn over the
//! canvas (Swift `CanvasView+Crop.drawCrop`).
//!
//! The bar builds one control per [`PropertyKind`] of the style tool ([`Tool::properties`]):
//! colour (palette chips, custom colour, favourites), width or size, arrow style, text look
//! (E2), blur mode and pixel block (E3), then the style presets menu.

use cornermark_core::document::{ArrowStyle, BlurMode, Rgba, TextStylePreset};
use cornermark_core::geometry::Rect;
use cornermark_design::look::ButtonVariant;
use cornermark_design::{
    Button, ComponentSize, IconButton, Role, Segments, Select, SelectItem, Slider, Srgb, TextInput, Theme, radius, size, space,
    text as type_,
};
use cornermark_l10n::tr;
use rune::{Cx, El, Tx, el, row, text};

use super::crop::{self, CropAspect};
use super::model::Gesture;
use super::prefs::is_close;
use super::tools::{PropertyKind, SWATCHES, Tool, ToolStyle};
use super::window::{EditorWindow, MENU_LAYER};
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

/// Swift `ArrowStyle.title`.
pub fn arrow_style_title(s: ArrowStyle) -> String {
    match s {
        ArrowStyle::Classic => tr("Classic"),
        ArrowStyle::Tapered => tr("Tapered"),
        ArrowStyle::Outline => tr("Outline"),
        ArrowStyle::Curved => tr("Curved"),
    }
}

/// Swift `TextStylePreset.title`.
pub fn text_style_title(s: TextStylePreset) -> String {
    match s {
        TextStylePreset::Plain => tr("Plain"),
        TextStylePreset::Bold => tr("Bold"),
        TextStylePreset::Outlined => tr("Outlined"),
        TextStylePreset::Pill => tr("Pill"),
        TextStylePreset::Banner => tr("Banner"),
        TextStylePreset::Shadowed => tr("Shadowed"),
        TextStylePreset::Mono => cornermark_l10n::tr_ctx("Mono", "text style"),
    }
}

/// Widths and sizes reach further on a big picture (Swift `widthScale`).
fn width_scale(s: &EditorWindow) -> f64 {
    let doc = s.model.document();
    (doc.pixel_size.width.max(doc.pixel_size.height) / 1400.0).round().max(1.0)
}

pub fn property_bar(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme) -> El {
    let mut bar = row().key("editor.propertyBar").w_full().h(HEIGHT).px(space::S16).gap(space::S12).center_y().fill(t.c(Role::BgSurface));
    let tool = s.model.tool();
    if tool == Tool::Crop {
        return crop_controls(s, t, bar);
    }
    if tool == Tool::Background {
        return bar.child(caption(t, tr("Pick a background, padding and corner radius in the panel on the right.")).key("prop.hint"));
    }
    let style_tool = s.model.style_tool();
    let controls: Vec<El> = style_tool.properties().iter().filter_map(|p| control(s, cx, t, *p)).collect();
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
    bar.child(divider(t)).child(presets(s, cx, t))
}

/// The control for one style property.
pub fn control(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme, kind: PropertyKind) -> Option<El> {
    let style = s.model.active_style();
    match kind {
        PropertyKind::Color => Some(colors(s, t, style.color)),
        PropertyKind::Width => {
            let label = if s.model.style_tool() == Tool::Counter { tr("Size") } else { tr("Width") };
            let max = 60.0 * width_scale(s);
            Some(slider(t, label, "prop.width", style.width, 1.0, max, |st, v| st.width = v.round(), "width"))
        }
        PropertyKind::FontSize => {
            let max = 160.0 * width_scale(s);
            Some(slider(t, tr("Size"), "prop.fontSize", style.font_size, 8.0, max, |st, v| st.font_size = v.round(), "fontSize"))
        }
        PropertyKind::ArrowStyle => {
            let titles: Vec<String> = ArrowStyle::ALL.iter().map(|a| arrow_style_title(*a)).collect();
            let labels: Vec<&str> = titles.iter().map(String::as_str).collect();
            let selected = ArrowStyle::ALL.iter().position(|a| *a == style.arrow_style).unwrap_or(0);
            let seg =
                Segments::labels(&labels).size(ComponentSize::Small).selected(selected).build(t, |s: &mut EditorWindow, i, tx: &mut Tx| {
                    let a = ArrowStyle::ALL[i];
                    s.edit_style(|st| st.arrow_style = a, "arrowStyle");
                    s.model.end_coalescing();
                    tx.instant();
                });
            Some(row().gap(space::S8).center_y().child(caption(t, tr("Style"))).child(seg.key("prop.arrowStyle")))
        }
        PropertyKind::TextStyle => {
            const KEY: &str = "prop.textStyle";
            let items: Vec<SelectItem> = TextStylePreset::ALL.iter().map(|p| SelectItem::new(text_style_title(*p))).collect();
            let selected = TextStylePreset::ALL.iter().position(|p| *p == style.text_style).unwrap_or(0);
            let state = s.menus.get(KEY).cloned().unwrap_or_default();
            let popup = Select::new(KEY, tr("Look"), items, selected).width(120.0).state(&state).place_in(cx).in_layer(MENU_LAYER).build(
                t,
                |s: &mut EditorWindow| s.menus.entry(KEY.to_owned()).or_default(),
                |s: &mut EditorWindow, i, tx: &mut Tx| {
                    s.edit_style(|st| st.text_style = TextStylePreset::ALL[i], "textStyle");
                    s.model.end_coalescing();
                    tx.instant();
                },
            );
            Some(row().gap(space::S8).center_y().child(caption(t, tr("Look"))).child(popup))
        }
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
            let slider = Slider::new(tr("Block"), value, 3.0, 64.0 * scale).value_text(shown.clone()).build_ending(
                t,
                |s: &mut EditorWindow, v: f64, tx: &mut Tx| {
                    s.edit_style(|st| st.pixel_block = v.round() as i64, "pixelBlock");
                    tx.instant();
                },
                |s: &mut EditorWindow, _: &mut Tx| s.model.end_coalescing(),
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
    }
}

fn srgb(c: Rgba) -> Srgb {
    Srgb { r: c.r, g: c.g, b: c.b, a: c.a }
}

/// A round colour chip, ringed when it is the colour in use (Swift `SwatchButton`).
fn chip(t: Theme, key: String, color: Rgba, on: bool) -> El {
    let side = size::CONTROL_SMALL;
    let hex = format!("#{:02X}{:02X}{:02X}", (color.r * 255.0) as u8, (color.g * 255.0) as u8, (color.b * 255.0) as u8);
    let dot = el().size(side - 6.0, side - 6.0).radius((side - 6.0) / 2.0).fill(srgb(color).to_rune()).border(1.0, t.c(Role::ImageOutline));
    let mut b = el().key(key).size(side, side).center().radius(side / 2.0).role("button").label(hex.clone()).help(hex).child(dot);
    if on {
        b = b.border(2.0, t.c(Role::AccentMark));
    }
    b.focusable(true)
}

/// The palette (Swift `colorControls`): eight chips, the custom colour, Save to palette, and the
/// favourites (right click removes one), with the screen eyedropper after the custom colour.
fn colors(s: &EditorWindow, t: Theme, current: Rgba) -> El {
    let mut chips = row().key("prop.colors").gap(space::S2).center_y();
    let favorites = s.services.prefs.favorite_colors();
    for (i, hex) in SWATCHES.iter().enumerate() {
        let color = Rgba::from_hex(*hex, 1.0);
        chips = chips.child(chip(t, format!("prop.chip.{i}"), color, is_close(current, color)).on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                s.edit_style(|st| st.color = color, "color");
                s.model.end_coalescing();
                tx.instant();
            },
        ));
    }
    let custom = !SWATCHES.iter().map(|h| Rgba::from_hex(*h, 1.0)).chain(favorites.iter().copied()).any(|c| is_close(current, c));
    chips = chips.child(chip(t, "prop.colorWell".into(), current, custom).label(tr("Custom colour")).help(tr("Custom colour")).on_press(
        move |s: &mut EditorWindow, tx: &mut Tx| {
            if let Some(color) = (s.services.pick_color)(current) {
                s.edit_style(|st| st.color = color, "color");
                s.model.end_coalescing();
            }
            tx.instant();
        },
    ));
    let eyedropper = IconButton::new("eyedropper", tr("Pick a colour from the screen"))
        .size(ComponentSize::Small)
        .build(t)
        .key("prop.eyedropper")
        .on_press(|s: &mut EditorWindow, tx: &mut Tx| {
            s.sample_screen();
            tx.instant();
        });
    chips = chips.child(eyedropper);
    let star =
        IconButton::new("star", tr("Save this colour to your palette")).size(ComponentSize::Small).build(t).key("prop.favorite").on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                s.services.prefs.add_favorite_color(current);
                tx.instant();
            },
        );
    chips = chips.child(star);
    for (i, color) in favorites.into_iter().enumerate() {
        chips = chips.child(
            chip(t, format!("prop.favoriteChip.{i}"), color, is_close(current, color))
                .on_press(move |s: &mut EditorWindow, tx: &mut Tx| {
                    s.edit_style(|st| st.color = color, "color");
                    s.model.end_coalescing();
                    tx.instant();
                })
                // Swift's chip menu has one item, Remove from palette; a right click does it here.
                .on_secondary_press(move |s: &mut EditorWindow, _, tx: &mut Tx| {
                    s.services.prefs.remove_favorite_color(color);
                    tx.instant();
                }),
        );
    }
    chips
}

#[allow(clippy::too_many_arguments)]
fn slider(
    t: Theme,
    label: String,
    key: &'static str,
    value: f64,
    min: f64,
    max: f64,
    set: fn(&mut ToolStyle, f64),
    coalescing: &'static str,
) -> El {
    let shown = readout_number(value.round() as i64);
    let control = Slider::new(label.clone(), value, min, max).width(110.0).value_text(shown.clone()).build_ending(
        t,
        move |s: &mut EditorWindow, v: f64, tx: &mut Tx| {
            s.edit_style(|st| set(st, v), coalescing);
            tx.instant();
        },
        |s: &mut EditorWindow, _: &mut Tx| s.model.end_coalescing(),
    );
    row()
        .gap(space::S8)
        .center_y()
        .child(caption(t, label))
        .child(control.key(key))
        .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(34.0).key(format!("{key}.value")).a11y_hidden())
}

/// The style presets menu (Swift `presetsMenu`): the style tool's presets apply; Save Current
/// Style… asks for a name in the bar; Delete Preset lists them again to delete one (Swift: a
/// submenu).
fn presets(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme) -> El {
    const KEY: &str = "prop.presets";
    if let Some(name) = &s.style_preset_name {
        let field = TextInput::new(name, tr("Preset name"))
            .size(ComponentSize::Small)
            .build(t, |s: &mut EditorWindow| s.style_preset_name.get_or_insert_with(Default::default))
            .key("prop.presetName")
            .w(150.0);
        let save =
            Button::new(tr("Save")).variant(ButtonVariant::Secondary).size(ComponentSize::Small).build(t).key("prop.presetSave").on_press(
                |s: &mut EditorWindow, tx: &mut Tx| {
                    s.save_style_preset();
                    tx.instant();
                },
            );
        return row().gap(space::S8).center_y().child(field).child(save);
    }
    let tool = s.model.style_tool().name();
    let presets: Vec<_> = s.services.prefs.style_presets().into_iter().filter(|p| p.tool == tool).collect();
    let mut items = vec![SelectItem::new(tr("Presets"))];
    items.extend(presets.iter().map(|p| SelectItem::new(p.name.clone())));
    items.push(SelectItem::Separator);
    items.push(SelectItem::new(tr("Save Current Style…")));
    if !presets.is_empty() {
        items.push(SelectItem::Separator);
        items.push(SelectItem::new(tr("Delete Preset")).disabled());
        items.extend(presets.iter().map(|p| SelectItem::new(p.name.clone())));
    }
    let n = presets.len();
    let state = s.menus.get(KEY).cloned().unwrap_or_default();
    Select::new(KEY, tr("Presets"), items, 0).width(120.0).state(&state).place_in(cx).in_layer(MENU_LAYER).build(
        t,
        |s: &mut EditorWindow| s.menus.entry(KEY.to_owned()).or_default(),
        move |s: &mut EditorWindow, i, tx: &mut Tx| {
            let tool = s.model.style_tool().name();
            let presets: Vec<_> = s.services.prefs.style_presets().into_iter().filter(|p| p.tool == tool).collect();
            if (1..=n).contains(&i) {
                if let Some(p) = presets.get(i - 1) {
                    let style = p.style.clone();
                    s.edit_style(|st| *st = style, "preset");
                    s.model.end_coalescing();
                }
            } else if i == n + 2 {
                let mut name = rune::TextEdit::default();
                name.focused = true;
                s.style_preset_name = Some(name);
            } else if i > n + 4
                && let Some(p) = presets.get(i - n - 5)
            {
                s.services.prefs.delete_style_preset(p.id);
            }
            tx.instant();
        },
    )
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
