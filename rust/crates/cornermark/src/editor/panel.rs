//! The Background tool's panel (Swift `BackgroundPanel`, `BackgroundThumbnails`, `TileChrome`):
//! a column on the trailing side with the fill grid (none, solid colour, image, the twenty
//! built-in gradients), the frame controls (padding, corners, ratio, alignment, shadow, auto
//! balance) and the saved presets.

use std::sync::OnceLock;

use cornermark_core::document::{BackgroundAlignment, BackgroundFill, BackgroundStyle, Document, Rgba};
use cornermark_core::geometry::Size;
use cornermark_design::look::ButtonVariant;
use cornermark_design::{
    Button, Checkbox, ComponentSize, IconButton, Role, Select, SelectItem, Separator, Slider, TextInput, Theme, radius, space,
    text as type_,
};
use cornermark_l10n::{tr, tr_ctx};
use cornermark_render::{Assets, BUILTIN_BACKGROUNDS, Image, render};
use rune::{Cx, El, Pixels, Tx, col, el, row, text};

use super::prefs::BackgroundPreset;
use super::window::{EditorWindow, MENU_LAYER};
use crate::capture::overlay::readout_number;

/// The panel's width (Swift `BackgroundPanel.width`).
pub const WIDTH: f32 = 284.0;
/// Every control ends on this right edge: the width less s16 each side.
const INNER: f32 = WIDTH - 2.0 * space::S16;
const LABEL_COLUMN: f32 = 64.0;
const CONTROL_WIDTH: f32 = INNER - LABEL_COLUMN;
const READOUT_WIDTH: f32 = 28.0;
const COLUMNS: usize = 5;
/// A fill tile's side (Swift `TileChrome.side`).
pub const TILE: f32 = 44.0;
const RING: f32 = 2.0;
const GAP: f32 = 1.0;

/// Swift's Ratio menu: Auto, then fixed width / height ratios.
pub fn aspects() -> Vec<(String, Option<f64>)> {
    let mut out = vec![(tr("Auto"), None)];
    for (t, r) in
        [("1:1", 1.0), ("4:3", 4.0 / 3.0), ("3:2", 1.5), ("16:9", 16.0 / 9.0), ("16:10", 1.6), ("3:4", 0.75), ("9:16", 9.0 / 16.0)]
    {
        out.push((t.to_owned(), Some(r)));
    }
    out
}

/// Swift `BackgroundAlignment.title`.
pub fn alignment_title(a: BackgroundAlignment) -> String {
    match a {
        BackgroundAlignment::Center => tr("Center"),
        BackgroundAlignment::Top => tr("Top"),
        BackgroundAlignment::Bottom => tr("Bottom"),
        BackgroundAlignment::Left => tr("Left"),
        BackgroundAlignment::Right => tr("Right"),
    }
}

/// A built-in gradient's name in the interface language (Swift `BackgroundNames.title`).
pub fn gradient_title(name: &str) -> String {
    match name {
        "Sunset" => tr("Sunset"),
        "Ocean" => tr("Ocean"),
        "Aurora" => tr("Aurora"),
        "Peach" => tr("Peach"),
        "Lavender" => tr("Lavender"),
        "Mint" => tr("Mint"),
        "Midnight" => tr("Midnight"),
        "Candy" => tr("Candy"),
        "Citrus" => tr("Citrus"),
        "Graphite" => tr("Graphite"),
        "Dusk" => tr("Dusk"),
        "Forest" => tr("Forest"),
        "Rose Gold" => tr("Rose Gold"),
        "Sky" => tr("Sky"),
        "Ember" => tr("Ember"),
        "Lagoon" => tr("Lagoon"),
        "Cotton" => tr("Cotton"),
        "Slate" => tr("Slate"),
        "Mocha" => tr("Mocha"),
        "Mono" => tr_ctx("Mono", "gradient name"),
        other => other.to_owned(),
    }
}

/// The swatch of built-in gradient `index`, drawn by the renderer itself so it is exactly what
/// the background looks like (Swift `BackgroundThumbnails`): a transparent 2×2 picture inside
/// padding, twice the tile's side in pixels.
pub fn thumbnail(index: usize) -> Image {
    static CACHE: OnceLock<Vec<Image>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let assets = Assets::new();
            assets.insert("clear", Image::filled(2, 2, [0, 0, 0, 0]));
            let pixels = f64::from(TILE) * 2.0;
            (0..BUILTIN_BACKGROUNDS.len())
                .map(|i| {
                    let mut doc = Document::new("clear", Size::new(2.0, 2.0), 1.0);
                    doc.background = Some(BackgroundStyle {
                        fill: BackgroundFill::Builtin { index: i as i64 },
                        padding: (pixels - 2.0) / 2.0,
                        aspect_ratio: Some(1.0),
                        corner_radius: 0.0,
                        shadow: false,
                        ..BackgroundStyle::default()
                    });
                    render(&doc, &assets)
                })
                .collect()
        })
        .get(index)
        .cloned()
        .unwrap_or_else(|| Image::filled(1, 1, [0, 0, 0, 0]))
}

/// The shown thumbnails, one Rune buffer each, made on first use.
#[derive(Default)]
pub struct Thumbnails(std::cell::OnceCell<Vec<Pixels>>);

impl Thumbnails {
    fn get(&self) -> &[Pixels] {
        self.0.get_or_init(|| {
            (0..BUILTIN_BACKGROUNDS.len())
                .map(|i| {
                    let image = thumbnail(i);
                    let p = Pixels::new();
                    p.set(image.width(), image.height(), image.rgba().to_vec());
                    p
                })
                .collect()
        })
    }
}

impl std::fmt::Debug for Thumbnails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Thumbnails")
    }
}

/// Decodes a picture file's bytes: PNG, or JPEG (Swift accepts anything ImageIO reads).
pub fn decode_image(bytes: &[u8]) -> Option<Image> {
    if let Ok(image) = Image::decode_png(bytes) {
        return Some(image);
    }
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(Image::new(decoded.width(), decoded.height(), decoded.into_raw()))
}

impl EditorWindow {
    /// The background style the panel edits.
    pub fn background(&self) -> Option<&BackgroundStyle> {
        self.model.document().background.as_ref()
    }

    /// Changes the background (Swift `BackgroundPanel.edit`); a run of one `key` is one undo step.
    pub fn edit_background(&mut self, edit: impl FnOnce(&mut BackgroundStyle), key: Option<&str>) {
        self.model.edit_background(edit, key);
        self.refresh();
    }

    pub fn remove_background(&mut self) {
        self.model.perform(&cornermark_core::document::EditCommand::SetBackground(None), None);
        self.refresh();
    }

    /// Asks for a picture and makes it the background (Swift `chooseImage`).
    pub fn choose_background_image(&mut self) {
        if let Some(path) = (self.services.open_image)() {
            self.use_background_image(&path);
        }
    }

    /// Makes the picture at `path` the background (Swift `useBackgroundImage`). False when it
    /// can't be read.
    pub fn use_background_image(&mut self, path: &std::path::Path) -> bool {
        let Some(image) = std::fs::read(path).ok().and_then(|b| decode_image(&b)) else { return false };
        let id = super::model::new_id().to_string();
        self.assets.insert(id.clone(), image);
        self.edit_background(|s| s.fill = BackgroundFill::Image { asset: id }, None);
        true
    }

    /// Opens the colour picker on the solid colour (Swift's `SolidWell`).
    pub fn pick_solid_color(&mut self) {
        let current = match self.background().map(|b| &b.fill) {
            Some(BackgroundFill::Solid(c)) => *c,
            // NSColorWell starts on `.systemGray`.
            _ => Rgba::opaque(142.0 / 255.0, 142.0 / 255.0, 147.0 / 255.0),
        };
        if let Some(color) = (self.services.pick_color)(current) {
            self.edit_background(|s| s.fill = BackgroundFill::Solid(color), Some("solid"));
        }
    }

    /// Saves the background under the typed name and clears the field (Swift
    /// `saveBackgroundPreset`).
    pub fn save_background_preset(&mut self) {
        let name = self.preset_name.text.clone();
        if self.services.prefs.save_background_preset(&name, self.model.document().background.as_ref()) {
            self.preset_name = rune::TextEdit::default();
        }
    }

    /// Applies a preset; an image it names that this picture lacks becomes the first gradient
    /// (Swift `applyBackgroundPreset`).
    pub fn apply_background_preset(&mut self, preset: &BackgroundPreset) {
        let mut style = preset.style.clone();
        if let BackgroundFill::Image { asset } = &style.fill
            && !self.assets.contains(asset)
        {
            style.fill = BackgroundFill::Builtin { index: 0 };
        }
        self.model.perform(&cornermark_core::document::EditCommand::SetBackground(Some(style)), None);
        self.refresh();
    }
}

/// The panel, the full height between the bars.
pub fn panel(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme) -> El {
    let mut sections = col().w(WIDTH);
    let parts = [(tr("Background"), fill_grid(s, t)), (tr("Frame"), frame_controls(s, cx, t)), (tr("Presets"), presets(s, t))];
    for (i, (title, body)) in parts.into_iter().enumerate() {
        if i > 0 {
            sections = sections.child(Separator::horizontal().build(t).w(WIDTH));
        }
        sections = sections.child(
            col()
                .w(WIDTH)
                .padding(space::S16)
                .gap(space::S12)
                .child(text(title).font(type_::LABEL).color(t.c(Role::TextPrimary)))
                .child(body),
        );
    }
    row()
        .key("editor.backgroundPanel")
        .w(WIDTH)
        .h_full()
        .fill(t.c(Role::BgSurface))
        .child(el().w(1.0).h_full().fill(t.c(Role::Separator)))
        .child(col().key("bg.scroll").grow(1.0).h_full().scroll(rune::ScrollSpec::default()).child(sections))
}

/// A fill tile: the picture inset inside an accent ring when current (Swift `TileChrome.draw`).
fn tile(t: Theme, key: &str, tip: String, current: bool, picture: El) -> El {
    let inset = if current { RING + GAP } else { 0.0 };
    let r = radius::MD - inset;
    let side = TILE - 2.0 * inset;
    let mut out = el().key(key).size(TILE, TILE).center().role("button").label(tip.clone()).help(tip).focusable(true).child(
        el().size(side, side)
            .radius(r)
            .continuous_corners()
            .clip_rounded(r)
            .child(picture.size(side, side))
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(r).continuous_corners().border(1.0, t.c(Role::ImageOutline))),
    );
    if current {
        out = out
            .child(el().absolute(0.0, 0.0).w_full().h_full().radius(radius::MD).continuous_corners().border(RING, t.c(Role::AccentMark)));
    }
    out
}

fn fill_grid(s: &EditorWindow, t: Theme) -> El {
    let fill = s.background().map(|b| b.fill.clone());
    let control = || el().fill(t.c(Role::BgControl)).center();
    let mut tiles = vec![
        tile(
            t,
            "bg.none",
            tr("No background"),
            fill.is_none(),
            control().child(el().w(30.0).h(1.5).fill(t.c(Role::TextSecondary)).rotate(-std::f32::consts::FRAC_PI_4)),
        )
        .on_press(|s: &mut EditorWindow, tx: &mut Tx| {
            s.remove_background();
            tx.instant();
        }),
    ];
    let solid = match &fill {
        Some(BackgroundFill::Solid(c)) => *c,
        _ => Rgba::opaque(142.0 / 255.0, 142.0 / 255.0, 147.0 / 255.0),
    };
    let solid_color = cornermark_design::Srgb { r: solid.r, g: solid.g, b: solid.b, a: solid.a }.to_rune();
    tiles.push(tile(t, "bg.solid", tr("Solid colour"), matches!(fill, Some(BackgroundFill::Solid(_))), el().fill(solid_color)).on_press(
        |s: &mut EditorWindow, tx: &mut Tx| {
            s.pick_solid_color();
            tx.instant();
        },
    ));
    tiles.push(
        tile(
            t,
            "bg.image",
            tr("Image…"),
            matches!(fill, Some(BackgroundFill::Image { .. })),
            control().child(cornermark_design::glyph::glyph("photo", cornermark_design::size::ICON, t.c(Role::TextSecondary))),
        )
        .on_press(|s: &mut EditorWindow, tx: &mut Tx| {
            s.choose_background_image();
            tx.instant();
        }),
    );
    let thumbs = s.thumbnails.get().to_vec();
    for (i, (name, _, _)) in BUILTIN_BACKGROUNDS.iter().enumerate() {
        let current = matches!(fill, Some(BackgroundFill::Builtin { index }) if index == i as i64);
        tiles.push(tile(t, &format!("bg.fill.{i}"), gradient_title(name), current, el().pixels(&thumbs[i])).on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                s.edit_background(|b| b.fill = BackgroundFill::Builtin { index: i as i64 }, None);
                tx.instant();
            },
        ));
    }
    let mut grid = col().key("bg.fills").gap(space::S8);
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

fn label_column(t: Theme, label: &str) -> El {
    text(label.to_owned()).font(type_::CAPTION).color(t.c(Role::TextSecondary)).w(LABEL_COLUMN).truncate()
}

fn slider_row(t: Theme, label: &str, key: &'static str, value: f64, max: f64, set: fn(&mut BackgroundStyle, f64)) -> El {
    let shown = readout_number(value.round() as i64);
    let slider = Slider::new(label.to_owned(), value, 0.0, max)
        .value_text(shown.clone())
        .width(CONTROL_WIDTH - space::S8 - READOUT_WIDTH)
        .build_ending(
            t,
            move |s: &mut EditorWindow, v: f64, tx: &mut Tx| {
                s.edit_background(|b| set(b, v.round()), Some(key));
                tx.instant();
            },
            |s: &mut EditorWindow, _: &mut Tx| s.model.end_coalescing(),
        );
    row().h(cornermark_design::size::CONTROL).center_y().child(label_column(t, label)).child(
        row()
            .gap(space::S8)
            .center_y()
            .child(slider.key(format!("bg.{key}")))
            .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(READOUT_WIDTH).a11y_hidden()),
    )
}

fn check_row(t: Theme, label: &str, key: &'static str, on: bool, set: fn(&mut BackgroundStyle, bool)) -> El {
    row()
        .w(INNER)
        .h(cornermark_design::size::CONTROL)
        .center_y()
        .child(text(label.to_owned()).font(type_::CAPTION).color(t.c(Role::TextSecondary)).a11y_hidden())
        .child(el().grow(1.0))
        .child(Checkbox::new("", on).size(ComponentSize::Small).build(t).key(key).label(label.to_owned()).on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                s.edit_background(|b| set(b, !on), None);
                tx.instant();
            },
        ))
}

#[allow(clippy::too_many_arguments)]
fn popup(
    s: &EditorWindow,
    cx: &Cx<EditorWindow>,
    t: Theme,
    key: &'static str,
    label: &str,
    titles: Vec<String>,
    selected: usize,
    pick: impl Fn(&mut EditorWindow, usize) + Clone + 'static,
) -> El {
    let state = s.menus.get(key).cloned().unwrap_or_default();
    let field = Select::new(key, label.to_owned(), titles.into_iter().map(SelectItem::new).collect(), selected)
        .width(CONTROL_WIDTH)
        .state(&state)
        .place_in(cx)
        .in_layer(MENU_LAYER)
        .build(
            t,
            move |s: &mut EditorWindow| s.menus.entry(key.to_owned()).or_default(),
            move |s: &mut EditorWindow, i, tx: &mut Tx| {
                pick(s, i);
                tx.instant();
            },
        );
    row().h(cornermark_design::size::CONTROL).center_y().child(label_column(t, label)).child(field)
}

fn frame_controls(s: &EditorWindow, cx: &Cx<EditorWindow>, t: Theme) -> El {
    let style = s.background().cloned().unwrap_or_default();
    let ratios = aspects();
    let ratio_index = ratios.iter().position(|(_, r)| *r == style.aspect_ratio).unwrap_or(0);
    let ratio_values: Vec<Option<f64>> = ratios.iter().map(|(_, r)| *r).collect();
    let aligns = BackgroundAlignment::ALL;
    let align_index = aligns.iter().position(|a| *a == style.alignment).unwrap_or(0);
    col()
        .gap(space::S4)
        .child(slider_row(t, &tr("Padding"), "padding", style.padding, 300.0, |b, v| b.padding = v))
        .child(slider_row(t, &tr("Corners"), "radius", style.corner_radius, 100.0, |b, v| b.corner_radius = v))
        .child(popup(s, cx, t, "bg.aspect", &tr("Ratio"), ratios.into_iter().map(|(t, _)| t).collect(), ratio_index, move |s, i| {
            let r = ratio_values[i];
            s.edit_background(|b| b.aspect_ratio = r, None);
        }))
        .child(popup(
            s,
            cx,
            t,
            "bg.alignment",
            &tr("Align"),
            aligns.iter().map(|a| alignment_title(*a)).collect(),
            align_index,
            move |s, i| {
                let a = BackgroundAlignment::ALL[i];
                s.edit_background(|b| b.alignment = a, None);
            },
        ))
        .child(check_row(t, &tr("Shadow"), "bg.shadow", style.shadow, |b, on| b.shadow = on))
        .child(check_row(t, &tr("Auto Balance"), "bg.autoBalance", style.auto_balance, |b, on| b.auto_balance = on))
}

fn presets(s: &EditorWindow, t: Theme) -> El {
    let save = Button::new(tr("Save")).variant(ButtonVariant::Secondary).size(ComponentSize::Small).build(t).key("bg.presetSave").on_press(
        |s: &mut EditorWindow, tx: &mut Tx| {
            s.save_background_preset();
            tx.instant();
        },
    );
    let field = TextInput::new(&s.preset_name, tr("Preset name"))
        .size(ComponentSize::Small)
        .build(t, |s: &mut EditorWindow| &mut s.preset_name)
        .key("bg.presetName")
        .on_submit(|s: &mut EditorWindow, tx: &mut Tx| {
            s.save_background_preset();
            tx.instant();
        });
    let mut list = col().key("bg.presets").gap(space::S4);
    let all = s.services.prefs.background_presets();
    if all.is_empty() {
        list = list.child(text(tr("No presets yet")).font(type_::CAPTION).color(t.c(Role::TextSecondary)));
    }
    for preset in all {
        let (apply_preset, id) = (preset.clone(), preset.id);
        let apply = Button::new(preset.name.clone())
            .variant(ButtonVariant::Ghost)
            .size(ComponentSize::Small)
            .build(t)
            .key(format!("bg.preset.apply.{}", preset.name))
            .on_press(move |s: &mut EditorWindow, tx: &mut Tx| {
                s.apply_background_preset(&apply_preset);
                tx.instant();
            });
        let delete = IconButton::new("xmark", tr("Delete preset")).build(t).key(format!("bg.preset.delete.{}", preset.name)).on_press(
            move |s: &mut EditorWindow, tx: &mut Tx| {
                s.services.prefs.delete_background_preset(id);
                tx.instant();
            },
        );
        list = list.child(row().w(INNER).center_y().child(apply).child(el().grow(1.0)).child(delete));
    }
    col().gap(space::S8).child(row().w(INNER).gap(space::S8).center_y().child(el().grow(1.0).child(field)).child(save)).child(list)
}
