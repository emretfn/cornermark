//! The contextual bar under the toolbar (Swift `PropertyBar`): the controls the tool lists in
//! [`ToolSpec::properties`](super::tools::ToolSpec), for the selected annotation's tool or the
//! active one, so a new tool shows the right controls without the bar knowing it. Every edit goes
//! through [`EditorModel::edit_style`](super::model::EditorModel::edit_style).
//!
//! Crop and Background put their own controls here (E3): [`property_bar`] leaves those tools to
//! [`crop_or_background`].

use cornermark_core::document::{ArrowStyle, BlurMode, Rgba, TextStylePreset};
use cornermark_design::{Role, Segments, Select, SelectItem, Slider, Srgb, Theme, size, space, text as type_};
use cornermark_l10n::tr;
use rune::{Cx, El, Tx, el, row, text};

use super::tools::{PropertyKind, SWATCHES, Tool, ToolStyle};
use super::window::EditorWindow;
use crate::capture::overlay::readout_number;

/// The bar's height (Swift `DS.Size.control + DS.Space.s12`).
pub const HEIGHT: f32 = size::CONTROL + space::S12;
/// The window layer the Look menu opens in, above the canvas.
pub const MENU_LAYER: &str = "editor.menus";
const TEXT_STYLE_KEY: &str = "prop.textStyle";

/// Swift `RGBA.isClose(to:)`.
pub fn is_close(a: Rgba, b: Rgba) -> bool {
    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 0.02
}

fn srgb(c: Rgba) -> Srgb {
    Srgb { r: c.r, g: c.g, b: c.b, a: c.a }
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

/// Swift `BlurMode.title`.
pub fn blur_mode_title(m: BlurMode) -> String {
    match m {
        BlurMode::Smooth => tr("Smooth"),
        BlurMode::Secure => tr("Secure"),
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
    let size = s.model.document().pixel_size;
    (size.width.max(size.height) / 1400.0).round().max(1.0)
}

/// The bar for the window's current tool and selection.
pub fn property_bar(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme) -> El {
    let mut bar =
        row().key("editor.propertyBar").w_full().h(HEIGHT).items_center().px(space::S16).gap(space::S12).fill(t.c(Role::BgSurface));
    let tool = s.model.tool();
    if matches!(tool, Tool::Crop | Tool::Background) {
        return bar.child(crop_or_background(s, t));
    }
    let props = s.model.style_tool().spec().properties;
    if props.is_empty() {
        let hint = if tool == Tool::Select {
            tr("Click to select. Drag to move, drag a handle to resize, double-click text to edit, Delete removes.")
        } else {
            tool.spec().hint.map(|h| h.text()).unwrap_or_default()
        };
        return bar.child(caption(t, hint).key("prop.hint"));
    }
    let style = s.model.active_style();
    for (i, p) in props.iter().enumerate() {
        if i > 0 {
            bar = bar.child(divider(t));
        }
        bar = bar.child(control(s, cx, t, *p, &style));
    }
    bar
}

/// Crop's and Background's controls: E3 builds them.
fn crop_or_background(_s: &EditorWindow, _t: Theme) -> El {
    el()
}

fn caption(t: Theme, content: String) -> El {
    text(content).font(type_::CAPTION).color(t.c(Role::TextSecondary))
}

fn divider(t: Theme) -> El {
    el().w(1.0).h(space::S16).fill(t.c(Role::Separator))
}

fn control(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme, p: PropertyKind, style: &ToolStyle) -> El {
    let k = width_scale(s);
    match p {
        PropertyKind::Color => colors(t, style.color),
        PropertyKind::Width => {
            let label = if s.model.style_tool() == Tool::Counter { tr("Size") } else { tr("Width") };
            slider(t, label, "prop.width", style.width, 1.0, 60.0 * k, |st, v| st.width = v.round(), "width")
        }
        PropertyKind::FontSize => {
            slider(t, tr("Size"), "prop.fontSize", style.font_size, 8.0, 160.0 * k, |st, v| st.font_size = v.round(), "fontSize")
        }
        PropertyKind::PixelBlock => slider(
            t,
            tr("Block"),
            "prop.pixelBlock",
            style.pixel_block as f64,
            3.0,
            64.0 * k,
            |st, v| st.pixel_block = v.round() as i64,
            "pixelBlock",
        ),
        PropertyKind::ArrowStyle => {
            let titles: Vec<String> = ArrowStyle::ALL.iter().map(|a| arrow_style_title(*a)).collect();
            let picked = ArrowStyle::ALL.iter().position(|a| *a == style.arrow_style).unwrap_or(0);
            segmented(t, tr("Style"), "prop.arrowStyle", &titles, picked, |st, i| st.arrow_style = ArrowStyle::ALL[i], "arrowStyle")
        }
        PropertyKind::BlurMode => {
            let titles: Vec<String> = BlurMode::ALL.iter().map(|m| blur_mode_title(*m)).collect();
            let picked = BlurMode::ALL.iter().position(|m| *m == style.blur_mode).unwrap_or(0);
            segmented(t, tr("Mode"), "prop.blurMode", &titles, picked, |st, i| st.blur_mode = BlurMode::ALL[i], "blurMode")
        }
        PropertyKind::TextStyle => {
            let items: Vec<SelectItem> = TextStylePreset::ALL.iter().map(|p| SelectItem::new(text_style_title(*p))).collect();
            let picked = TextStylePreset::ALL.iter().position(|p| *p == style.text_style).unwrap_or(0);
            let popup = Select::new(TEXT_STYLE_KEY, tr("Look"), items, picked)
                .width(120.0)
                .state(&s.text_style_menu)
                .place_in(cx)
                .in_layer(MENU_LAYER)
                .build(
                    t,
                    |s: &mut EditorWindow| &mut s.text_style_menu,
                    |s: &mut EditorWindow, i, tx: &mut Tx| {
                        s.edit_style(|st| st.text_style = TextStylePreset::ALL[i], "textStyle");
                        s.model.end_coalescing();
                        tx.instant();
                    },
                );
            row().gap(space::S8).items_center().child(caption(t, tr("Look"))).child(popup)
        }
    }
}

/// The palette's chips (Swift `colorControls`, without the custom well, eyedropper and favourites).
fn colors(t: Theme, current: Rgba) -> El {
    let mut chips = row().key("prop.colors").gap(space::S2).items_center();
    for (i, hex) in SWATCHES.iter().enumerate() {
        let color = Rgba::from_hex(*hex, 1.0);
        let on = is_close(current, color);
        let chip = size::CONTROL_SMALL;
        let mut b = el()
            .key(format!("prop.chip.{i}"))
            .size(chip, chip)
            .center()
            .radius(chip / 2.0)
            .role("button")
            .label(format!("#{hex:06X}"))
            .help(format!("#{hex:06X}"))
            .checked(on)
            .child(
                el().size(chip - 6.0, chip - 6.0)
                    .radius((chip - 6.0) / 2.0)
                    .fill(srgb(color).to_rune())
                    .border(1.0, t.c(Role::ImageOutline)),
            );
        if on {
            b = b.border(2.0, t.c(Role::AccentMark));
        }
        chips = chips.child(b.focusable(true).on_press(move |s: &mut EditorWindow, tx: &mut Tx| {
            s.edit_style(|st| st.color = color, "color");
            s.model.end_coalescing();
            tx.instant();
        }));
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
    let s = Slider::new(label.clone(), value, min, max).width(110.0).value_text(shown.clone()).build(
        t,
        move |s: &mut EditorWindow, v: f64, tx: &mut Tx| {
            s.edit_style(|st| set(st, v), coalescing);
            tx.instant();
        },
    );
    row()
        .gap(space::S8)
        .items_center()
        .child(caption(t, label))
        .child(s.key(key))
        .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(34.0).key(format!("{key}.value")))
}

fn segmented(
    t: Theme,
    label: String,
    key: &'static str,
    titles: &[String],
    picked: usize,
    set: fn(&mut ToolStyle, usize),
    coalescing: &'static str,
) -> El {
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let seg = Segments::labels(&refs).size(cornermark_design::ComponentSize::Small).selected(picked).build(
        t,
        move |s: &mut EditorWindow, i, tx: &mut Tx| {
            s.edit_style(|st| set(st, i), coalescing);
            s.model.end_coalescing();
            tx.instant();
        },
    );
    row().gap(space::S8).items_center().child(caption(t, label)).child(seg.key(key))
}
