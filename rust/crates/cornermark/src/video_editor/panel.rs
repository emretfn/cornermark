//! The Background settings (Swift video `BackgroundPanel`): no fill, the built-in gradients and
//! wallpapers, plain colours and an added picture, then the frame: ratio, padding, shadow and
//! corners. Every change goes through [`VideoEditorWindow::edit`], so it can be undone and the
//! preview draws it at once.

use std::sync::OnceLock;

use cornermark_core::document::Rgba;
use cornermark_core::geometry::Rect;
use cornermark_core::project::{VideoAspect, VideoBackground, VideoFill};
use cornermark_core::video_export::{ExportPlan, ExportSettings, VideoCanvas};
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, Role, Select, SelectItem, Separator, Slider, Theme, radius, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use cornermark_render::{BUILTIN_BACKGROUNDS, Image};
use rune::{Cx, El, Pixels, Tx, col, el, row, text};

use super::window::{MENU_LAYER, VideoEditorWindow};
use crate::capture::overlay::readout_number;
use crate::editor::panel::gradient_title;

/// The column's width (Swift `InspectorView.width`).
pub const WIDTH: f32 = 300.0;
const INNER: f32 = WIDTH - 2.0 * space::S16;
const COLUMNS: usize = 5;
const TILE: f32 = (INNER - (COLUMNS as f32 - 1.0) * space::S8) / COLUMNS as f32;
const LABEL_COLUMN: f32 = 64.0;
const READOUT_WIDTH: f32 = 36.0;
/// The gradients shown before Show more: two rows (Swift `firstGradients`).
const FIRST_GRADIENTS: usize = 2 * COLUMNS;
/// Swift `BackgroundPanel.colors`.
pub const COLORS: [(&str, Rgba); 3] = [
    ("White", Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }),
    ("Silver", Rgba { r: 0.86, g: 0.87, b: 0.89, a: 1.0 }),
    ("Graphite", Rgba { r: 0.17, g: 0.18, b: 0.2, a: 1.0 }),
];

fn color_title(name: &str) -> String {
    match name {
        "White" => tr("White"),
        "Silver" => tr("Silver"),
        _ => tr("Graphite"),
    }
}

/// A swatch drawn by the backdrop painter itself, so it is exactly what the video shows.
fn swatch(fill: VideoFill) -> Image {
    let side = (TILE * 2.0) as u32;
    let canvas = VideoCanvas {
        width: f64::from(side),
        height: f64::from(side),
        frame: Rect::new(0.0, 0.0, 1.0, 1.0),
        corner_radius: 0.0,
        shadow: 0.0,
        fill,
    };
    cornermark_render::video::backdrop(&canvas, side, side, None).unwrap_or_else(|| Image::filled(1, 1, [0, 0, 0, 0]))
}

/// The gradient swatches, then the wallpaper ones, as Rune buffers made once.
fn swatches() -> &'static (Vec<Image>, Vec<Image>) {
    static CACHE: OnceLock<(Vec<Image>, Vec<Image>)> = OnceLock::new();
    CACHE.get_or_init(|| {
        let gradients = (0..BUILTIN_BACKGROUNDS.len()).map(|i| swatch(VideoFill::Gradient(i as i64))).collect();
        let wallpapers = VideoBackground::WALLPAPERS.iter().map(|&i| swatch(VideoFill::Wallpaper(i))).collect();
        (gradients, wallpapers)
    })
}

fn pixels(image: &Image) -> Pixels {
    let p = Pixels::new();
    p.set(image.width(), image.height(), image.rgba().to_vec());
    p
}

/// The settings column.
pub fn panel(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme) -> El {
    let background = &s.project.edits.background;
    // Without a fill the frame settings do nothing (Swift `frameNote`).
    let framed = background.fill != VideoFill::None;
    let note = match (framed, background.aspect) {
        (true, _) => String::new(),
        (false, VideoAspect::Auto) => tr("Pick a background to frame the video."),
        (false, _) => tr("Black bars fill the rest of the video."),
    };
    let mut fills = col()
        .w(INNER)
        .gap(space::S12)
        .child(text(tr("Background")).font(type_::LABEL).color(t.c(Role::TextPrimary)))
        .child(none_tile(s, t));
    let shown = if s.gradients_expanded { BUILTIN_BACKGROUNDS.len() } else { FIRST_GRADIENTS };
    let gradient_tiles: Vec<El> = (0..shown)
        .map(|i| {
            let fill = VideoFill::Gradient(i as i64);
            tile(
                t,
                &format!("video.background.gradient.{i}"),
                tr_args("{name} gradient", &[("name", gradient_title(BUILTIN_BACKGROUNDS[i].0).into())]),
                background.fill == fill,
                el().pixels(&pixels(&swatches().0[i])),
                fill,
            )
        })
        .collect();
    let more = Button::new(if s.gradients_expanded { tr("Show less") } else { tr("Show more") })
        .variant(ButtonVariant::Ghost)
        .size(ComponentSize::Small)
        .build(t)
        .key("video.background.more")
        .label(if s.gradients_expanded { tr("Show fewer gradients") } else { tr("Show more gradients") })
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.gradients_expanded = !s.gradients_expanded;
            tx.instant();
        });
    fills = fills
        .child(row().w(INNER).items_center().child(caption(t, tr("Gradients"))).child(el().grow(1.0)).child(more))
        .child(grid(gradient_tiles));
    let wallpaper_tiles: Vec<El> = VideoBackground::WALLPAPERS
        .iter()
        .enumerate()
        .map(|(n, &i)| {
            let fill = VideoFill::Wallpaper(i);
            tile(
                t,
                &format!("video.background.wallpaper.{i}"),
                tr_args("{name} wallpaper", &[("name", gradient_title(BUILTIN_BACKGROUNDS[i as usize].0).into())]),
                background.fill == fill,
                el().pixels(&pixels(&swatches().1[n])),
                fill,
            )
        })
        .collect();
    fills = fills.child(caption(t, tr("Wallpapers"))).child(grid(wallpaper_tiles));
    let mut colour_tiles: Vec<El> = COLORS
        .iter()
        .map(|&(name, c)| {
            let fill = VideoFill::Solid(c);
            let colour = cornermark_design::Srgb { r: c.r, g: c.g, b: c.b, a: c.a }.to_rune();
            tile(t, &format!("video.background.color.{name}"), color_title(name), background.fill == fill, el().fill(colour), fill)
        })
        .collect();
    let custom = match background.fill {
        VideoFill::Solid(c) if !COLORS.iter().any(|&(_, k)| k == c) => Some(c),
        _ => None,
    };
    let well = custom.unwrap_or(Rgba { r: 0.5, g: 0.5, b: 0.5, a: 1.0 });
    colour_tiles.push(
        tile(
            t,
            "video.background.color.custom",
            tr("Custom colour"),
            custom.is_some(),
            el().fill(cornermark_design::Srgb { r: well.r, g: well.g, b: well.b, a: 1.0 }.to_rune()),
            VideoFill::Solid(well),
        )
        .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            if let Some(c) = (s.services.pick_color)(well) {
                s.edit(|e| e.background.fill = VideoFill::Solid(c), None);
            }
            tx.instant();
        }),
    );
    let has_image = background.image.is_some();
    colour_tiles.push(
        tile(
            t,
            if has_image { "video.background.image" } else { "video.background.add" },
            if has_image { tr("Your image") } else { tr("Add image") },
            background.fill == VideoFill::Image,
            el().fill(t.c(Role::BgControl)).center().child(cornermark_design::glyph::glyph(
                "photo",
                cornermark_design::size::ICON,
                t.c(Role::TextSecondary),
            )),
            VideoFill::Image,
        )
        .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            if has_image {
                s.edit(|e| e.background.fill = VideoFill::Image, None);
            } else if let Some(path) = (s.services.open_image)() {
                s.use_background_image(&path);
            }
            tx.instant();
        }),
    );
    fills = fills.child(caption(t, tr("Colour"))).child(grid(colour_tiles));

    let frame = col()
        .w(INNER)
        .gap(space::S4)
        .child(text(tr("Frame")).font(type_::LABEL).color(t.c(Role::TextPrimary)))
        .child(aspect_row(s, cx, t))
        .child(custom_aspect_row(s, t))
        .child(if note.is_empty() {
            el().key("video.background.note")
        } else {
            text(note).font(type_::CAPTION).color(t.c(Role::TextSecondary)).wrap().key("video.background.note")
        })
        .child(slider_row(t, &tr("Padding"), "padding", background.padding, VideoBackground::PADDING_RANGE.1, "", |b, v| b.padding = v))
        .child(slider_row(t, &tr("Shadow"), "shadow", background.shadow, VideoBackground::SHADOW_RANGE.1, "%", |b, v| b.shadow = v))
        .child(slider_row(t, &tr("Corners"), "corners", background.corner_radius, VideoBackground::CORNER_RANGE.1, "", |b, v| {
            b.corner_radius = v
        }));
    // A picked zoom takes the column over (Swift `InspectorView.show(zoom:)`).
    let content = match s.picked_zoom() {
        Some(zoom) => col().w(WIDTH).padding(space::S16).child(super::zooms::panel(s, zoom, t, INNER, LABEL_COLUMN, READOUT_WIDTH)),
        None => col()
            .w(WIDTH)
            .padding(space::S16)
            .gap(space::S16)
            .child(fills)
            .child(Separator::horizontal().build(t).w(INNER))
            .child(frame)
            .child(Separator::horizontal().build(t).w(INNER))
            .child(super::motion_blur::section(s, t, INNER, LABEL_COLUMN, READOUT_WIDTH)),
    };
    col()
        .key("video.settings")
        .w(WIDTH)
        .h_full()
        .fill(t.c(Role::BgSurface))
        .child(col().key("video.settings.scroll").w(WIDTH).grow(1.0).scroll(rune::ScrollSpec::default()).child(content))
}

fn caption(t: Theme, label: String) -> El {
    text(label).font(type_::CAPTION).color(t.c(Role::TextSecondary))
}

fn grid(tiles: Vec<El>) -> El {
    let mut grid = col().gap(space::S8);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let mut line = row().gap(space::S8);
        for tile in tiles.by_ref().take(COLUMNS) {
            line = line.child(tile);
        }
        grid = grid.child(line);
    }
    grid
}

/// A fill tile; pressing it picks `fill` (a tile with its own press replaces that).
fn tile(t: Theme, key: &str, tip: String, current: bool, picture: El, fill: VideoFill) -> El {
    const RING: f32 = 2.0;
    let inset = if current { RING + 1.0 } else { 0.0 };
    let r = radius::MD - inset;
    let side = TILE - 2.0 * inset;
    let mut out = el()
        .key(key)
        .size(TILE, TILE)
        .center()
        .role("button")
        .label(tip.clone())
        .help(tip)
        .focusable(true)
        .child(
            el().size(side, side)
                .radius(r)
                .clip_rounded(r)
                .child(picture.size(side, side))
                .child(el().absolute(0.0, 0.0).w_full().h_full().radius(r).border(1.0, t.c(Role::ImageOutline))),
        )
        .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.edit(|e| e.background.fill = fill, None);
            tx.instant();
        });
    if current {
        out = out.child(el().absolute(0.0, 0.0).w_full().h_full().radius(radius::MD).border(RING, t.c(Role::AccentMark)));
    }
    out
}

fn none_tile(s: &VideoEditorWindow, t: Theme) -> El {
    let current = s.project.edits.background.fill == VideoFill::None;
    let mut b = el()
        .key("video.background.none")
        .w(INNER)
        .h(cornermark_design::size::CONTROL)
        .radius(radius::MD)
        .fill(t.c(Role::BgControl))
        .center()
        .role("button")
        .label(tr("None"))
        .help(tr("No background: the recording fills the video"))
        .child(text(tr("None")).font(type_::LABEL).color(t.c(Role::TextPrimary)))
        .on_press(|s: &mut VideoEditorWindow, tx: &mut Tx| {
            s.edit(|e| e.background.fill = VideoFill::None, None);
            tx.instant();
        });
    if current {
        b = b.border(2.0, t.c(Role::AccentMark));
    }
    b
}

/// The ratio presets, then Custom (Swift `aspectRow`).
fn aspect_row(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme) -> El {
    let aspect = s.project.edits.background.aspect;
    let mut items: Vec<SelectItem> = VideoAspect::PRESETS
        .iter()
        .map(|a| match a {
            VideoAspect::Auto => SelectItem::new(tr("Auto")),
            VideoAspect::Ratio { width, height } => SelectItem::new(format!("{}:{}", readout_number(*width), readout_number(*height))),
            VideoAspect::Custom { .. } => SelectItem::new(tr("Custom")),
        })
        .collect();
    items.push(SelectItem::new(tr("Custom")));
    let selected = VideoAspect::PRESETS.iter().position(|a| *a == aspect).or(Some(VideoAspect::PRESETS.len()));
    let state = s.menus.get("video.background.aspect").cloned().unwrap_or_default();
    let field = Select::new("video.background.aspect", tr("Ratio"), items, selected.unwrap_or(0))
        .width(INNER - LABEL_COLUMN)
        .state(&state)
        .place_in(cx)
        .in_layer(MENU_LAYER)
        .build(
            t,
            |s: &mut VideoEditorWindow| s.menus.entry("video.background.aspect".to_owned()).or_default(),
            |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
                s.pick_aspect(i);
                tx.instant();
            },
        )
        .help(tr("The finished video's shape"));
    row()
        .h(cornermark_design::size::CONTROL)
        .items_center()
        .child(label_column(t, &tr("Ratio")))
        .child(field.key("video.background.aspect"))
}

/// Width × height for a Custom ratio (Swift `customAspectRow`): only the shape counts, held to
/// 1:4 … 4:1. Return or leaving a field takes the number.
fn custom_aspect_row(s: &VideoEditorWindow, t: Theme) -> El {
    if !matches!(s.project.edits.background.aspect, VideoAspect::Custom { .. }) {
        return el().key("video.background.aspect.custom");
    }
    let tip = tr("Only the shape counts: Export sets the size. Shapes run from 1:4 to 4:1.");
    let field = |side: usize, placeholder: String, key: &'static str, label: String| {
        let input = rune::text_input(&s.ratio_edits[side], type_::READOUT)
            .key(key)
            .single_line()
            .placeholder(placeholder, t.c(Role::TextSecondary))
            .color(t.c(Role::TextPrimary))
            .align(rune::Align::Center)
            .w_full()
            .label(label)
            .help(tip.clone())
            .on_edit(move |s: &mut VideoEditorWindow| &mut s.ratio_edits[side])
            .on_submit(|s: &mut VideoEditorWindow, tx: &mut Tx| {
                tx.instant();
                s.custom_aspect_typed();
            })
            .on_focus_change(|s: &mut VideoEditorWindow, focused, tx: &mut Tx| {
                if !focused {
                    tx.instant();
                    s.custom_aspect_typed();
                }
            });
        row()
            .grow(1.0)
            .min_w(0.0)
            .h(cornermark_design::size::CONTROL_SMALL)
            .center_y()
            .radius(radius::SM)
            .continuous_corners()
            .fill(t.c(Role::BgControl))
            .child(input)
    };
    let fields = row()
        .w(INNER - LABEL_COLUMN)
        .items_center()
        .child(field(0, tr("W"), "video.background.aspect.width", tr("Ratio width")))
        .child(text("\u{00D7}").font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(space::S16).align(rune::Align::Center).a11y_hidden())
        .child(field(1, tr("H"), "video.background.aspect.height", tr("Ratio height")));
    row().key("video.background.aspect.custom").h(cornermark_design::size::CONTROL).items_center().child(label_column(t, "")).child(fields)
}

impl VideoEditorWindow {
    /// The Ratio menu's item `index`: a preset, or past them Custom (Swift `aspectPicked`).
    pub fn pick_aspect(&mut self, index: usize) {
        if let Some(&a) = VideoAspect::PRESETS.get(index) {
            self.edit(|e| e.background.aspect = a, None);
        } else if !matches!(self.project.edits.background.aspect, VideoAspect::Custom { .. }) {
            // Custom starts from the video's size now, so picking it changes nothing until a
            // number is typed.
            let size = ExportPlan::new(&self.project, ExportSettings::default(), None);
            self.edit(|e| e.background.aspect = VideoAspect::custom(size.width, size.height), None);
        }
    }

    /// The ratio fields show the Custom ratio the video uses, unless one is being typed in.
    pub(super) fn sync_ratio_fields(&mut self) {
        let VideoAspect::Custom { width, height } = self.project.edits.background.aspect else { return };
        for (edit, side) in self.ratio_edits.iter_mut().zip([width, height]) {
            let shown = readout_number(side);
            if !edit.focused && edit.text != shown {
                *edit = rune::TextEdit::new(shown);
            }
        }
    }

    /// A ratio side was typed (Swift `customAspectTyped`). A number held to the limits, or one
    /// that did not parse, shows what the video uses.
    pub fn custom_aspect_typed(&mut self) {
        let VideoAspect::Custom { width, height } = self.project.edits.background.aspect else { return };
        let side = |edit: &rune::TextEdit, old: i64| {
            crate::capture::toolbar::parse(&edit.text).filter(|v| v.fract() == 0.0 && v.abs() < 1e9).map_or(old, |v| v as i64)
        };
        let typed = VideoAspect::custom(side(&self.ratio_edits[0], width), side(&self.ratio_edits[1], height));
        self.edit(|e| e.background.aspect = typed, None);
        if let VideoAspect::Custom { width, height } = self.project.edits.background.aspect {
            for (edit, side) in self.ratio_edits.iter_mut().zip([width, height]) {
                let focused = edit.focused;
                *edit = rune::TextEdit::new(readout_number(side));
                edit.focused = focused;
            }
        }
    }
}

fn label_column(t: Theme, label: &str) -> El {
    text(label.to_owned()).font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(LABEL_COLUMN).truncate()
}

fn slider_row(t: Theme, label: &str, key: &'static str, value: f64, max: f64, unit: &str, set: fn(&mut VideoBackground, f64)) -> El {
    let shown = format!("{}{unit}", readout_number(value.round() as i64));
    let slider = Slider::new(label.to_owned(), value, 0.0, max)
        .value_text(shown.clone())
        .width(INNER - LABEL_COLUMN - space::S8 - READOUT_WIDTH)
        .build(t, move |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
            s.edit(|e| set(&mut e.background, v.round()), Some(key));
            tx.instant();
        });
    row().h(cornermark_design::size::CONTROL).items_center().child(label_column(t, label)).child(
        row()
            .gap(space::S8)
            .items_center()
            .child(slider.key(format!("video.background.{key}")))
            .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(READOUT_WIDTH).a11y_hidden()),
    )
}
