//! The panel drawn from its model with the design system (Swift `MenuPanelViews.swift`). Every
//! part is keyed by its Swift accessibility identifier ([`PanelItem::identifier`]).

use cornermark_design::look::ButtonVariant;
use cornermark_design::{
    Button, ComponentSize, Elevation, IconButton, ImageWell, Role, Separator, Theme, glyph, radius, size, space, text,
};
use cornermark_l10n::{tr, tr_args};
use rune::{Align, Cx, Direction, El, Spring, col, el, row};

use super::MenuPanel;
use super::model::{COLUMNS, MenuPanelModel, PanelItem, Pin, RECENT_LIMIT, Recent, Row, Section, Tile, UpdateBanner};
use crate::language;

/// The panel's sizes in points (Swift `MenuMetrics`). Every width is the inner width divided
/// exactly, so tiles and thumbnails land on whole points.
pub mod metrics {
    use cornermark_design::{radius, size, space};

    use super::{COLUMNS, RECENT_LIMIT};

    pub const WIDTH: f32 = 300.0;
    /// `radius::LG` (12) minus this is `radius::SM` (6): the rows' corners follow the panel's.
    pub const PADDING: f32 = space::S6;
    pub const INNER_WIDTH: f32 = WIDTH - 2.0 * PADDING;
    pub const BANNER_HEIGHT: f32 = 48.0;
    pub const TILE_HEIGHT: f32 = 64.0;
    pub const TILE_GAP: f32 = space::S6;
    pub const TILE_WIDTH: f32 = (INNER_WIDTH - (COLUMNS as f32 - 1.0) * TILE_GAP) / COLUMNS as f32;
    pub const HEADER_HEIGHT: f32 = 24.0;
    pub const CAPTION_HEIGHT: f32 = 22.0;
    pub const THUMB_HEIGHT: f32 = 58.0;
    pub const THUMB_GAP: f32 = space::S6;
    pub const THUMB_WIDTH: f32 = (INNER_WIDTH - (RECENT_LIMIT as f32 - 1.0) * THUMB_GAP) / RECENT_LIMIT as f32;
    pub const ROW_HEIGHT: f32 = size::CONTROL;
    pub const AFTER_BANNER: f32 = space::S6;
    pub const SEPARATOR_INSET: f32 = space::S4;
    pub const RADIUS: f32 = radius::SM;
    pub const ROW_INSET: f32 = space::S8;
    pub const ROW_GAP: f32 = space::S8;
    /// Room around the panel for its shadow; only the panel itself takes the pointer.
    pub const SHADOW_MARGIN: f32 = 12.0;
}

use metrics::*;

/// The panel's size for `model` (Swift `MenuPanelView.build`'s result).
pub fn panel_size(model: &MenuPanelModel) -> (f32, f32) {
    let mut y = PADDING;
    let mut previous: Option<&Section> = None;
    for section in &model.sections {
        if let Some(p) = previous {
            y += if matches!(p, Section::Update(_)) { AFTER_BANNER } else { 2.0 * SEPARATOR_INSET + 1.0 };
        }
        y += section_height(section);
        previous = Some(section);
    }
    (WIDTH, y + PADDING)
}

fn section_height(section: &Section) -> f32 {
    match section {
        Section::Update(_) => BANNER_HEIGHT,
        Section::Captures(tiles) => {
            let rows = tiles.len().div_ceil(COLUMNS) as f32;
            rows * TILE_HEIGHT + (rows - 1.0).max(0.0) * TILE_GAP
        }
        Section::Recent { .. } => HEADER_HEIGHT + space::S2 + THUMB_HEIGHT,
        Section::Rows(rows) | Section::Footer(rows) => rows.len() as f32 * ROW_HEIGHT,
        Section::Pins { pins, bulk, .. } => CAPTION_HEIGHT + (pins.len() + bulk.len()) as f32 * ROW_HEIGHT,
    }
}

/// The overlay's size for `model`: the panel and its shadow margin.
pub fn overlay_size(model: &MenuPanelModel) -> (f32, f32) {
    let (w, h) = panel_size(model);
    (w + 2.0 * SHADOW_MARGIN, h + 2.0 * SHADOW_MARGIN)
}

/// The overlay's view: the panel with room for its shadow.
pub fn view(s: &MenuPanel, cx: &mut Cx<MenuPanel>) -> El {
    let t = Theme::from_cx(cx);
    el().w_full().h_full().padding(SHADOW_MARGIN).dir(language::direction()).child(panel(s, t))
}

fn panel(s: &MenuPanel, t: Theme) -> El {
    let (w, h) = panel_size(&s.model);
    let rtl = language::direction() == Direction::Rtl;
    let mut body = col()
        .key("menu.panel")
        .role("group")
        .label(crate::identity::current().name)
        .size(w, h)
        .padding(PADDING)
        .fill(t.c(Role::BgRaised))
        .radius(radius::LG)
        .continuous_corners()
        .border(1.0, t.c(Role::Separator))
        .hit()
        .motion(Spring::NONE)
        .instant_changes();
    body = Elevation::RAISED.apply(body);
    let focus = s.focus.current();
    let mut previous: Option<&Section> = None;
    for section in &s.model.sections {
        if let Some(p) = previous {
            if matches!(p, Section::Update(_)) {
                body = body.child(el().h(AFTER_BANNER));
            } else {
                body = body.child(el().w_full().py(SEPARATOR_INSET).child(Separator::horizontal().build(t)));
            }
        }
        body = body.child(section_view(section, t, focus, rtl, s.thumbnail));
        previous = Some(section);
    }
    body
}

fn section_view(section: &Section, t: Theme, focus: Option<PanelItem>, rtl: bool, thumbnail: super::Thumbnails) -> El {
    match section {
        Section::Update(banner) => banner_view(banner, t, focus),
        Section::Captures(tiles) => {
            let mut grid = col().gap(TILE_GAP);
            for line in tiles.chunks(COLUMNS) {
                let mut r = row().gap(TILE_GAP);
                for tile in line {
                    r = r.child(ringed(tile_view(tile, t), t, focus == Some(tile.item)));
                }
                grid = grid.child(r);
            }
            grid
        }
        Section::Recent { header, all, items } => {
            let all_button = Button::new(tr("All"))
                .variant(ButtonVariant::Ghost)
                .size(ComponentSize::Small)
                .build(t)
                .key(all.identifier())
                .label(tr("All captures"))
                .on_press(press(*all));
            let head = row().w_full().h(HEADER_HEIGHT).center_y().child(caption(t, header).grow(1.0)).child(ringed(
                all_button,
                t,
                focus == Some(*all),
            ));
            let mut thumbs = row().gap(THUMB_GAP).mt(space::S2);
            for recent in items {
                thumbs = thumbs.child(ringed(thumb_view(recent, thumbnail(recent.capture.id), t), t, focus == Some(recent.item)));
            }
            col().w_full().child(head).child(thumbs)
        }
        Section::Rows(rows) | Section::Footer(rows) => rows_view(rows, t, focus, rtl),
        Section::Pins { header, pins, bulk } => {
            let mut c = col().w_full().child(el().w_full().h(CAPTION_HEIGHT).center_y().child(caption(t, header)));
            for pin in pins {
                c = c.child(pin_view(pin, t, focus));
            }
            c.child(rows_view(bulk, t, focus, rtl))
        }
    }
}

/// Runs `item` when pressed.
fn press(item: PanelItem) -> impl Fn(&mut MenuPanel) + 'static {
    move |s: &mut MenuPanel| s.activate(item)
}

/// `part` with the keyboard focus ring around it when `focused`: 2 pt just outside its edge,
/// following its corners (Swift `MenuFocusRingView`).
fn ringed(part: El, t: Theme, focused: bool) -> El {
    if !focused {
        return part;
    }
    part.box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: t.c(Role::AccentMark), inset: false })
}

fn caption(t: Theme, content: &str) -> El {
    cornermark_design::label(t, content, text::CAPTION_STRONG, Role::TextSecondary).px(ROW_INSET)
}

fn pressable(base: El, item: PanelItem, label: String, enabled: bool) -> El {
    let e = base.key(item.identifier()).role("button").label(label).motion(Spring::NONE).instant_changes();
    if enabled { e.on_press(press(item)) } else { e.disabled(true) }
}

fn tile_view(tile: &Tile, t: Theme) -> El {
    let enabled = tile.is_enabled;
    let ink = if enabled { Role::TextPrimary } else { Role::TextDisabled };
    let mut e = pressable(col(), tile.item, tile.accessibility_label.clone(), enabled)
        .radius(RADIUS)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .size(TILE_WIDTH, TILE_HEIGHT)
        .pt(9.0)
        .px(space::S4);
    if enabled {
        e = e.hover_fill(t.c(Role::BgControlHover)).press_fill(t.c(Role::BgControlActive));
    }
    let line = |content: &str, style, role| {
        rune::text(content.to_owned())
            .font(style)
            .color(t.c(role))
            .truncate()
            .w(TILE_WIDTH - 2.0 * space::S4)
            .align(Align::Center)
            .a11y_hidden()
    };
    let mut c = col()
        .w_full()
        .child(el().w_full().h(size::ICON_LARGE).center().child(glyph::glyph(tile.symbol, size::ICON_LARGE, t.c(ink))))
        .child(line(&tile.title, text::CAPTION, ink).mt(5.0));
    if let Some(shortcut) = &tile.shortcut {
        // Key symbols are icons (`key_label`), left to right in every language.
        let role = if enabled { Role::TextSecondary } else { Role::TextDisabled };
        let keys = cornermark_design::key_label(t, shortcut, text::READOUT, role);
        c = c.child(row().w_full().h(text::READOUT.line_height).mt(2.0).justify_center().center_y().child(keys));
    }
    e.child(c)
}

fn rows_view(rows: &[Row], t: Theme, focus: Option<PanelItem>, rtl: bool) -> El {
    let mut c = col().w_full();
    for r in rows {
        c = c.child(ringed(row_view(r, t, rtl), t, focus == Some(r.item)));
    }
    c
}

fn row_view(r: &Row, t: Theme, rtl: bool) -> El {
    let danger = r.is_destructive && r.is_enabled;
    let (icon, ink) = match (r.is_enabled, danger) {
        (false, _) => (Role::TextDisabled, Role::TextDisabled),
        (true, true) => (Role::DangerText, Role::DangerText),
        (true, false) => (Role::TextSecondary, Role::TextPrimary),
    };
    let mut e = pressable(row(), r.item, r.accessibility_label(), r.is_enabled)
        .size(INNER_WIDTH, ROW_HEIGHT)
        .radius(RADIUS)
        .continuous_corners()
        .px(ROW_INSET)
        .center_y()
        .gap(ROW_GAP);
    if r.is_enabled {
        e = e.hover_fill(t.c(Role::BgControl)).press_fill(t.c(Role::BgControlHover));
    }
    e.child(glyph::glyph(&glyph::directional(r.symbol, rtl), size::ICON, t.c(icon)))
        .child(rune::text(r.title.clone()).font(text::BODY).color(t.c(ink)).truncate().grow(1.0).a11y_hidden())
}

fn thumb_view(recent: &Recent, thumbnail: Option<crate::history::Thumbnail>, t: Theme) -> El {
    // The well is empty while the thumbnail decodes, as Swift's is.
    let picture = thumbnail.map(|th| {
        let f = crate::quick_access::model::fit(th.size, [0.0, 0.0, f64::from(THUMB_WIDTH), f64::from(THUMB_HEIGHT)]);
        el().size(f[2] as f32, f[3] as f32).pixels(&th.pixels)
    });
    let well = ImageWell::new(picture).radius(RADIUS).build(t).w_full().h_full();
    pressable(el(), recent.item, recent.accessibility_label.clone(), true)
        .size(THUMB_WIDTH, THUMB_HEIGHT)
        .radius(RADIUS)
        .continuous_corners()
        .child(well)
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(RADIUS)
                .continuous_corners()
                .border(2.0, rune::Color::TRANSPARENT)
                .hover_border(t.c(Role::BorderStrong))
                .press_border(t.c(Role::TextSecondary))
                .a11y_hidden(),
        )
}

fn banner_view(banner: &UpdateBanner, t: Theme, focus: Option<PanelItem>) -> El {
    let mut b = row()
        .w_full()
        .h(BANNER_HEIGHT)
        .center_y()
        .px(space::S12)
        .gap(space::S8)
        .radius(RADIUS)
        .continuous_corners()
        .fill(t.c(Role::AccentWash))
        .role("group")
        .label(format!("{}, {}", banner.title, banner.detail))
        .child(glyph::glyph(banner.symbol, size::ICON_XLARGE, t.c(Role::TextPrimary)))
        .child(
            col()
                .grow(1.0)
                .child(rune::text(banner.title.clone()).font(text::BODY_STRONG).color(t.c(Role::TextPrimary)).truncate().a11y_hidden())
                .child(rune::text(banner.detail.clone()).font(text::CAPTION).color(t.c(Role::TextPrimary)).truncate().a11y_hidden()),
        );
    if let Some(item) = banner.button {
        let button = Button::new(tr("Update"))
            .variant(ButtonVariant::Primary)
            .size(ComponentSize::Small)
            .build(t)
            .key(item.identifier())
            .label(banner.button_label.clone())
            .on_press(press(item));
        b = b.child(ringed(button, t, focus == Some(item)));
    }
    b
}

fn pin_view(pin: &Pin, t: Theme, focus: Option<PanelItem>) -> El {
    let (lock_symbol, lock_label) = if pin.is_locked {
        ("lock.fill", tr_args("Unlock {pin}", &[("pin", pin.title.as_str().into())]))
    } else {
        ("lock.open", tr_args("Lock {pin}", &[("pin", pin.title.as_str().into())]))
    };
    let lock = IconButton::new(lock_symbol, if pin.is_locked { tr("Unlock") } else { tr("Lock") })
        .build(t)
        .key(pin.lock().identifier())
        .label(lock_label)
        .on_press(press(pin.lock()));
    let close = IconButton::new("xmark", tr("Close"))
        .build(t)
        .key(pin.close().identifier())
        .label(tr_args("Close {pin}", &[("pin", pin.title.as_str().into())]))
        .on_press(press(pin.close()));
    row()
        .w_full()
        .h(ROW_HEIGHT)
        .center_y()
        .pl(ROW_INSET)
        .pr(space::S4)
        .role("group")
        .label(pin.title.clone())
        .child(glyph::glyph("pin", size::ICON, t.c(Role::TextSecondary)))
        .child(
            rune::text(pin.title.clone())
                .font(text::BODY)
                .color(t.c(Role::TextPrimary))
                .truncate()
                .grow(1.0)
                .ml(ROW_GAP)
                .mr(space::S4)
                .a11y_hidden(),
        )
        .child(ringed(lock, t, focus == Some(pin.lock())))
        .child(ringed(close, t, focus == Some(pin.close())).ml(space::S2))
}

/// Whether `panel` is right to left; kept for callers that turn arrow keys.
pub(crate) fn is_rtl() -> bool {
    language::direction() == Direction::Rtl
}
