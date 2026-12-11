//! The gallery: every component, in each state that changes its look (the Swift `HarnessDesign`
//! specimen's scenarios). Run it with `cargo run -p cornermark-design -- --snap out.png --scale 2`
//! (add `--theme dark`, `--prefer increase-contrast` or `--prefer reduce-motion`); tests snapshot
//! it headless in light, dark, Arabic and Increase Contrast.

use cornermark_l10n::{tr, tr_ctx};
use rune::{App, AppSpec, Cx, Direction, El, TextEdit, Tx, col, el, row};

use crate::glyph;
use crate::look::{ButtonVariant, IconTone, InteractionState, Selection, SurfaceStyle, Tone};
use crate::{
    Badge, Button, Checkbox, ComponentSize, IconButton, ImageWell, KeyCaps, OpenedBy, PositionGrid, Role, SegmentStyle, Segments, Select,
    SelectItem, SelectState, Separator, SidebarItem, Slider, SliderStyle, Surface, TextInput, Theme, Tracking, label, radius, space, text,
};

/// The gallery's size in points.
pub const SIZE: (f32, f32) = (1200.0, 900.0);

/// What the gallery's live controls change.
pub struct Gallery {
    pub width: TextEdit,
    pub name: TextEdit,
    pub shadow: bool,
    pub tool: usize,
    pub style: usize,
    pub thickness: f64,
    pub padding: f64,
    pub quality: f64,
    pub quality_pick: usize,
    pub ratio: usize,
    pub ratio_menu: SelectState,
    /// The specimens' menus, which stay closed.
    pub spare_menu: SelectState,
    pub position: usize,
    pub section: usize,
}

impl Default for Gallery {
    fn default() -> Gallery {
        Gallery {
            width: TextEdit::new("1280"),
            name: TextEdit::new(""),
            shadow: true,
            tool: 1,
            style: 0,
            thickness: 0.4,
            padding: 48.0,
            quality: 1.0,
            quality_pick: 1,
            ratio: 2,
            ratio_menu: {
                let mut m = SelectState::default();
                m.open(&ratios(), 2, OpenedBy::Keys);
                m.hover(&ratios(), 3);
                m
            },
            spare_menu: SelectState::default(),
            position: 6,
            section: 0,
        }
    }
}

/// The gallery as an app (windowed when run, headless under `--snap`).
pub fn app() -> App<Gallery> {
    crate::register_fonts();
    App::new(AppSpec { families: crate::FAMILIES, ..AppSpec::new("Cornermark Design", SIZE, Gallery::default, view) })
}

fn direction() -> Direction {
    if cornermark_l10n::is_right_to_left() { Direction::Rtl } else { Direction::Ltr }
}

pub fn view(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let t = Theme::from_cx(cx);
    row()
        .w_full()
        .h_full()
        .padding(space::S24)
        .gap(space::S32)
        .fill(t.c(Role::BgWindow))
        .dir(direction())
        .child(
            col()
                .gap(space::S16)
                .child(buttons(t))
                .child(icon_buttons(t))
                .child(segments(s, t))
                .child(sliders(s, t))
                .child(checks_and_inputs(s, t)),
        )
        .child(col().gap(space::S16).child(navigation(s, t)).child(small_parts(t)).child(surfaces(t)).child(select(s, t, cx)))
}

fn heading(t: Theme, title: &str) -> El {
    label(t, title.to_owned(), text::CAPTION_STRONG, Role::TextSecondary)
}

fn section(t: Theme, title: &str, body: El) -> El {
    col().gap(space::S8).child(heading(t, title)).child(body)
}

fn noop(_: &mut Gallery, _: usize, _: &mut Tx) {}

fn buttons(t: Theme) -> El {
    let mut grid = col().gap(space::S8);
    for variant in ButtonVariant::ALL {
        let mut line = row().gap(space::S8).center_y();
        for state in InteractionState::ALL {
            line = line.child(Button::new(tr("Copy")).variant(variant).state(state).build(t));
        }
        grid = grid.child(line);
    }
    let sizes = row()
        .gap(space::S8)
        .center_y()
        .child(Button::new(tr("Cancel")).size(ComponentSize::Small).build(t))
        .child(Button::new(tr_ctx("Capture", "button")).symbol("camera.viewfinder").build(t))
        .child(Button::new(tr("Record MP4")).variant(ButtonVariant::Primary).size(ComponentSize::Large).shortcut("↩").build(t))
        .child(
            Button::new(tr("Undo"))
                .variant(ButtonVariant::Ghost)
                .symbol(glyph::directional("arrow.uturn.backward", cornermark_l10n::is_right_to_left()))
                .build(t),
        );
    section(t, "Button", grid.child(sizes))
}

fn icon_buttons(t: Theme) -> El {
    let mut line = row().gap(space::S8).center_y();
    for state in InteractionState::ALL {
        line = line.child(IconButton::new("rectangle.dashed", tr("Area")).state(state).build(t));
    }
    for selection in [Selection::Accent, Selection::Neutral, Selection::Inverse] {
        line = line.child(IconButton::new("cursorarrow", tr("Select")).selected(true).selection(selection).build(t));
    }
    line = line
        .child(IconButton::new("play.fill", tr("Play")).tone(IconTone::Round).size(ComponentSize::Large).build(t))
        .child(IconButton::new("crop", tr("Crop")).size(ComponentSize::Small).build(t));
    // Toggles keep their tile; on shows a check over the corner, off a slash where the symbol has none.
    let toggles = row()
        .gap(space::S12)
        .center_y()
        .child(
            IconButton::new("mic.fill", tr("Microphone"))
                .selection(Selection::Tile)
                .selected(true)
                .marks_selection(Role::BgWindow)
                .build(t),
        )
        .child(IconButton::new("keyboard", tr("Keystrokes")).selection(Selection::Tile).selected(false).slashes_glyph(true).build(t))
        .child(IconButton::new("speaker.wave.2", tr("Audio")).selection(Selection::Tile).state(InteractionState::Disabled).build(t));
    // Overlay buttons are always dark, over a screenshot.
    let mut overlay = row().gap(space::S8).padding(space::S8).radius(radius::MD).fill(rune::oklch(0.55, 0.12, 250.0));
    for state in [InteractionState::Normal, InteractionState::Hover, InteractionState::Disabled] {
        overlay = overlay.child(IconButton::new("xmark", tr("Cancel")).tone(IconTone::Overlay).state(state).build(t));
    }
    section(t, "IconButton", col().gap(space::S8).child(line).child(row().gap(space::S16).center_y().child(toggles).child(overlay)))
}

fn segments(s: &Gallery, t: Theme) -> El {
    let tools =
        ["cursorarrow", "arrow.up.right", "line.diagonal", "rectangle", "textformat", "1.circle", "pencil.tip", "crop", "photo.artframe"];
    let names =
        [tr("Select"), tr("Arrow"), tr("Line"), tr("Rectangle"), tr("Text"), tr("Highlighter"), tr("Pencil"), tr("Crop"), tr("Background")];
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let tool_row = Segments::symbols(&tools, &names)
        .dividers(&[0, 2, 5, 6])
        .selected(s.tool)
        .segment_state(3, InteractionState::Hover)
        .segment_state(4, InteractionState::Pressed)
        .segment_state(8, InteractionState::Disabled)
        .build(t, |g: &mut Gallery, i, _| g.tool = i);
    let flips = [tr("Rotate 90° clockwise"), tr("Flip horizontally"), tr("Flip vertically")];
    let flips: Vec<&str> = flips.iter().map(String::as_str).collect();
    let momentary = Segments::symbols(
        &[
            "rotate.right",
            "arrow.left.and.right.righttriangle.left.righttriangle.right",
            "arrow.up.and.down.righttriangle.up.righttriangle.down",
        ],
        &flips,
    )
    .tracking(Tracking::Momentary)
    .quiet(true)
    .build(t, noop);
    let styles = [tr("Classic"), tr("Tapered")];
    let styles: Vec<&str> = styles.iter().map(String::as_str).collect();
    let labelled =
        Segments::labels(&styles).selected(s.style).segment_state(1, InteractionState::Hover).build(t, |g: &mut Gallery, i, _| g.style = i);
    let quality = [tr("Low"), tr("Medium##quality"), tr("High")];
    let quality: Vec<&str> = quality.iter().map(String::as_str).collect();
    let track = Segments::labels(&quality)
        .style(SegmentStyle::Track)
        .fill_width(240.0, &[])
        .selected(s.quality_pick)
        .build(t, |g: &mut Gallery, i, _| g.quality_pick = i);
    let off = Segments::labels(&quality).style(SegmentStyle::Track).fill_width(240.0, &[]).selected(2).disabled(true).build(t, noop);
    let undo = [tr("Undo"), tr("Redo")];
    let undo: Vec<&str> = undo.iter().map(String::as_str).collect();
    let small = Segments::symbols(&["arrow.uturn.backward", "arrow.uturn.forward"], &undo)
        .tracking(Tracking::Momentary)
        .size(ComponentSize::Small)
        .segment_state(1, InteractionState::Disabled)
        .build(t, noop);
    section(
        t,
        "Segments",
        col()
            .gap(space::S8)
            .child(tool_row)
            .child(row().gap(space::S16).center_y().child(momentary).child(labelled).child(small))
            .child(row().gap(space::S16).center_y().child(track).child(off)),
    )
}

fn sliders(s: &Gallery, t: Theme) -> El {
    let track = |v: f64| Slider::new(tr("Size"), v, 0.0, 1.0).width(120.0);
    let tracks = row()
        .gap(space::S16)
        .center_y()
        .child(track(0.0).build(t, |g: &mut Gallery, v, _| g.thickness = v))
        .child(track(s.thickness).build(t, |g: &mut Gallery, v, _| g.thickness = v))
        .child(track(1.0).build(t, |g: &mut Gallery, v, _| g.thickness = v))
        .child(track(0.4).disabled(true).build(t, |g: &mut Gallery, v, _| g.thickness = v));
    let padding = Slider::new(tr("Padding"), s.padding, 0.0, 200.0)
        .style(SliderStyle::Field)
        .width(200.0)
        .detents(&[64.0, 128.0])
        .value_text(format!("{}", s.padding as i64))
        .build(t, |g: &mut Gallery, v, _| g.padding = v.round());
    let pressed = Slider::new(tr("Padding"), 190.0, 0.0, 200.0)
        .style(SliderStyle::Field)
        .width(160.0)
        .value_text("190")
        .state(InteractionState::Pressed)
        .build(t, |g: &mut Gallery, v, _| g.padding = v.round());
    let quality = Slider::new(tr("Quality"), s.quality, 0.0, 2.0)
        .style(SliderStyle::Field)
        .width(160.0)
        .steps(3)
        .value_text(tr("High"))
        .disabled(true)
        .build(t, |g: &mut Gallery, v, _| g.quality = v);
    section(
        t,
        "Slider",
        col().gap(space::S8).child(tracks).child(row().gap(space::S16).center_y().child(padding).child(pressed).child(quality)),
    )
}

fn checks_and_inputs(s: &Gallery, t: Theme) -> El {
    let mut boxes = col().gap(space::S4);
    for on in [false, true] {
        let mut line = row().gap(space::S16);
        for state in InteractionState::ALL {
            line = line.child(Checkbox::new(tr("Shadow"), on).size(ComponentSize::Small).state(state).build(t));
        }
        boxes = boxes.child(line);
    }
    boxes = boxes.child(Checkbox::new(tr("Shadow"), s.shadow).build(t).on_press(|g: &mut Gallery| g.shadow = !g.shadow));
    let empty = TextEdit::new("");
    let inputs = row()
        .gap(space::S8)
        .child(el().w(140.0).child(TextInput::new(&s.name, tr("Width")).build(t, |g: &mut Gallery| &mut g.name)))
        .child(el().w(96.0).child(TextInput::new(&s.width, tr("Width")).monospaced(true).build(t, |g: &mut Gallery| &mut g.width)))
        .child(
            el().w(72.0).child(
                TextInput::new(&s.width, tr("Width"))
                    .monospaced(true)
                    .centered(true)
                    .size(ComponentSize::Small)
                    .build(t, |g: &mut Gallery| &mut g.width),
            ),
        )
        .child(el().w(96.0).child(TextInput::new(&empty, tr("Height")).disabled(true).build(t, |g: &mut Gallery| &mut g.name)));
    section(t, "Checkbox · TextInput", col().gap(space::S8).child(boxes).child(inputs))
}

fn navigation(s: &Gallery, t: Theme) -> El {
    let items = [
        ("gearshape", tr("General")),
        ("command", tr("Shortcuts")),
        ("rectangle.stack", tr("Quick Access")),
        ("camera.viewfinder", tr("Capture##settings pane")),
    ];
    let mut bar = col()
        .w(200.0)
        .padding(space::S12)
        .gap(space::S2)
        .radius(radius::LG)
        .fill(t.c(Role::BgSurface))
        .border(1.0, t.c(Role::BorderSubtle));
    for (i, (symbol, title)) in items.into_iter().enumerate() {
        let mut item = SidebarItem::new(symbol, title).selected(i == s.section);
        if i == 2 {
            item = item.state(InteractionState::Hover);
        }
        bar = bar.child(item.build(t).on_press(move |g: &mut Gallery| g.section = i));
    }
    let places = [
        tr("Top left"),
        tr("Top center"),
        tr("Top right"),
        tr("Left"),
        tr("Center"),
        tr("Right"),
        tr("Bottom left"),
        tr("Bottom center"),
        tr("Bottom right"),
    ];
    let grid = PositionGrid::new(places.clone(), s.position)
        .cell_state(1, InteractionState::Hover)
        .build(t, |g: &mut Gallery, i, _| g.position = i);
    let off = PositionGrid::new(places, 2).disabled(true).build(t, noop);
    section(t, "SidebarItem · PositionGrid", row().gap(space::S16).child(bar).child(grid).child(off))
}

fn small_parts(t: Theme) -> El {
    let badges = row()
        .gap(space::S8)
        .child(Badge::new(tr("Copied"), "doc.on.doc", Tone::Neutral).build(t))
        .child(Badge::new(tr("Selected"), "checkmark", Tone::Accent).build(t))
        .child(Badge::new(tr("Delete"), "exclamationmark.octagon", Tone::Danger).build(t))
        .child(Badge::new(tr("No sound"), "exclamationmark.triangle", Tone::Warning).build(t))
        .child(Badge::new(tr("Allowed"), "checkmark.circle", Tone::Success).build(t));
    let keys = row()
        .gap(space::S16)
        .center_y()
        .child(KeyCaps::new(["⌥←", "⌥→"]).spoken(["Option Left", "Option Right"]).build(t))
        .child(KeyCaps::new(["⇧⌘E"]).build(t))
        .child(el().w(120.0).child(Separator::horizontal().build(t)))
        .child(el().h(24.0).child(Separator::vertical().build(t)))
        .child(label(t, "1,240 px", text::READOUT_LARGE, Role::TextPrimary));
    let labels = row()
        .gap(space::S16)
        .center_y()
        .child(label(t, tr("Scrolling capture"), text::CAPTION_STRONG, Role::TextPrimary))
        .child(label(t, tr("Scroll slower, or back up a little"), text::CAPTION, Role::WarningText));
    section(t, "Badge · KeyCaps · Separator · Label", col().gap(space::S8).child(badges).child(keys).child(labels))
}

fn surfaces(t: Theme) -> El {
    let mut band = row().gap(space::S24).padding(space::S24).radius(radius::XL).fill(t.c(Role::BgCanvas));
    for style in SurfaceStyle::ALL {
        let name = match style {
            SurfaceStyle::Hud => ".hud",
            SurfaceStyle::Raised => ".raised",
            SurfaceStyle::Floating => ".floating",
            SurfaceStyle::Panel => ".panel",
        };
        let inner = if style == SurfaceStyle::Hud { t.dark() } else { t };
        band = band.child(Surface::new(style).build(t).size(104.0, 64.0).padding(space::S12).child(label(
            inner,
            name,
            text::READOUT,
            Role::TextSecondary,
        )));
    }
    let picture = |w: f32, h: f32| el().size(w, h).fill(rune::oklch(0.55, 0.14, 300.0)).a11y_hidden();
    let wells = row()
        .gap(space::S16)
        .child(ImageWell::new(Some(picture(120.0, 45.0))).build(t).size(120.0, 80.0))
        .child(ImageWell::new(Some(picture(30.0, 80.0))).build(t).size(120.0, 80.0))
        .child(ImageWell::new(None).build(t).size(120.0, 80.0));
    section(t, "Surface · ImageWell", col().gap(space::S8).child(band).child(wells))
}

/// The ratio menu's items, as the video editor's Ratio select has them.
fn ratios() -> Vec<SelectItem> {
    vec![
        SelectItem::new(tr("Auto")),
        SelectItem::Separator,
        SelectItem::new("1:1"),
        SelectItem::new("4:3"),
        SelectItem::new("16:9"),
        SelectItem::Separator,
        SelectItem::new("9:16"),
    ]
}

fn select(s: &Gallery, t: Theme, cx: &Cx<Gallery>) -> El {
    let closed = |key: &str, state| {
        Select::new(key, tr("Ratio"), ratios(), 0).width(120.0).pinned(state).build(t, |g: &mut Gallery| &mut g.spare_menu, noop)
    };
    let open = Select::new("ratio", tr("Ratio"), ratios(), s.ratio).width(120.0).state(&s.ratio_menu).place_in(cx).build(
        t,
        |g: &mut Gallery| &mut g.ratio_menu,
        |g: &mut Gallery, i, _| g.ratio = i,
    );
    let swatches = Select::new(
        "background",
        tr("Background"),
        vec![SelectItem::swatch(tr("Background"), crate::Srgb { r: 0.2, g: 0.45, b: 0.85, a: 1.0 })],
        0,
    )
    .width(150.0)
    .build(t, |g: &mut Gallery| &mut g.spare_menu, noop);
    section(
        t,
        "Select",
        row()
            .gap(space::S16)
            .h(250.0)
            .child(
                col()
                    .gap(space::S8)
                    .child(closed("ratio-normal", InteractionState::Normal))
                    .child(closed("ratio-hover", InteractionState::Hover))
                    .child(closed("ratio-disabled", InteractionState::Disabled))
                    .child(swatches),
            )
            .child(open),
    )
}

/// The icon sheet's size in points.
pub const ICON_SHEET_SIZE: (f32, f32) = (1420.0, 1060.0);

/// Every icon by family, at 14 and 28 points with its name: the sheet the maintainer reviews
/// (`cargo run -p cornermark-design -- --icons --snap icons.png --scale 2 --theme light`).
pub fn icon_sheet() -> App<()> {
    crate::register_fonts();
    App::new(AppSpec { families: crate::FAMILIES, ..AppSpec::new("Cornermark Icons", ICON_SHEET_SIZE, || (), icon_sheet_view) })
}

fn icon_sheet_view(_: &(), cx: &mut Cx<()>) -> El {
    let t = Theme::from_cx(cx);
    let mut page = col().w_full().h_full().padding(space::S24).gap(space::S16).fill(t.c(Role::BgWindow));
    page = page.child(label(t, "İkonlar · 16 grid · 1.25 pt · currentColor", text::HEADING, Role::TextPrimary));
    for (family, title) in crate::glyph::FAMILIES {
        let mut cells = row().w_full().gap(space::S8).flex_wrap();
        for (_, name, i) in crate::glyph::catalog().filter(|(f, _, _)| *f == family) {
            cells = cells.child(
                col()
                    .w(132.0)
                    .gap(space::S4)
                    .child(
                        row()
                            .gap(space::S8)
                            .center_y()
                            .child(rune::icon(i, 14.0).color(t.c(Role::TextPrimary)))
                            .child(rune::icon(i, 28.0).color(t.c(Role::TextPrimary))),
                    )
                    .child(label(t, name.to_owned(), text::CAPTION, Role::TextSecondary).max_w(132.0)),
            );
        }
        page = page.child(col().gap(space::S8).child(label(t, title, text::CAPTION_STRONG, Role::TextSecondary)).child(cells));
    }
    page
}
