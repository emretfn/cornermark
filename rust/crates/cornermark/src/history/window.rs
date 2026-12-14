//! The History window (Swift `HistoryWindowController`): a title row with the type filters and the
//! count, the captures in day groups as a grid of tiles, and an action bar. A click selects a tile
//! (⌘ adds or removes one, ⇧ extends), a double click opens it, Delete deletes the selection, and
//! a right click offers the same actions as the bar.

use std::cell::Cell;
use std::collections::HashSet;

use cornermark_core::capture_store::CaptureRecord;
use cornermark_core::document::Uuid;
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, ImageWell, Role, Segments, Separator, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::tr;
use rune::{App, AppHandle, AppSpec, Cx, El, Key, KeyEvent, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, row, text};

use super::model::{self, Calendar, HistoryFilter, LocalCalendar, Section, Utc};
use super::{History, Opened};
use crate::dispatch::Outcome;
use crate::language;

/// The window's key: headless tools reach it with `--window history`.
pub const KEY: &str = "history";

/// The window's sizes in points (Swift `HistoryWindowController`, `HistoryItemView`).
pub mod metrics {
    use cornermark_design::{space, text};

    pub const WINDOW: (f32, f32) = (920.0, 640.0);
    /// Wide enough for the eight filters and the count beside them.
    pub const MIN_SIZE: (f32, f32) = (720.0, 420.0);
    /// The row under the transparent title bar, on the window buttons' centre line.
    pub const TITLE_ROW_HEIGHT: f32 = 52.0;
    /// Where the filters start, clear of the window buttons (the zoom button's edge + 16).
    pub const TITLE_LEADING: f32 = if cfg!(target_os = "macos") { 84.0 } else { space::S16 };
    pub const BAR_HEIGHT: f32 = 48.0;
    pub const ITEM: (f32, f32) = (204.0, 172.0);
    /// Room around the well for the selection ring.
    pub const INSET: f32 = space::S8;
    pub const RING_GAP: f32 = 3.0;
    /// Gap, a label line, a small gap, a readout line, bottom padding.
    pub const FOOTER_HEIGHT: f32 = space::S8 + text::LABEL.line_height + space::S2 + text::READOUT.line_height + space::S8;
    pub const LINE_SPACING: f32 = space::S6;
    /// The wells start s16 in; each item already holds s8 for its ring.
    pub const SIDE: f32 = space::S16 - INSET;
    pub const SECTION_TOP: f32 = space::S4;
    pub const SECTION_BOTTOM: f32 = space::S16;
    pub const HEADER_HEIGHT: f32 = 34.0;
}

use metrics::*;

/// What the bar and the menu do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Copy,
    Edit,
    Restore,
    Reveal,
    MakeGif,
    Delete,
}

impl Action {
    pub const BAR: [Action; 6] = [Action::Copy, Action::Edit, Action::Restore, Action::Reveal, Action::MakeGif, Action::Delete];

    /// The accessibility identifier's last part (Swift `history.<id>`).
    pub fn id(self) -> &'static str {
        match self {
            Action::Copy => "copy",
            Action::Edit => "edit",
            Action::Restore => "restore",
            Action::Reveal => "reveal",
            Action::MakeGif => "gif",
            Action::Delete => "delete",
        }
    }

    pub fn title(self) -> String {
        match self {
            Action::Copy => tr("Copy"),
            Action::Edit => tr("Edit"),
            Action::Restore => tr("Show Overlay"),
            Action::Reveal if crate::actions::KeyLabels::windows_wording() => tr("Show in Explorer"),
            Action::Reveal => tr("Reveal in Finder"),
            Action::MakeGif => tr("Convert to GIF"),
            Action::Delete => tr("Delete"),
        }
    }

    fn from_id(id: &str) -> Option<Action> {
        Action::BAR.into_iter().find(|a| a.id() == id)
    }
}

pub fn title() -> String {
    tr("Capture History")
}

/// The window's state.
pub struct HistoryWindow {
    pub history: History,
    pub filter: HistoryFilter,
    pub sections: Vec<Section>,
    /// The selected captures.
    pub selected: HashSet<Uuid>,
    /// Where a ⇧-click extends from.
    anchor: Option<Uuid>,
    /// Every action run and what came of it, newest last.
    pub performed: Vec<(Action, Uuid, Outcome)>,
    /// Day groups and dates in UTC instead of the system's zone (tests).
    pub utc: bool,
    /// Bumped as thumbnails arrive, so the grid draws them.
    pub thumbnails_revision: u64,
    /// Tiles per grid line at the last layout, for the arrow keys.
    columns: Cell<usize>,
    handle: Option<AppHandle<HistoryWindow>>,
    /// [`cornermark_l10n::revision`] the view last saw.
    pub language_revision: u64,
}

impl HistoryWindow {
    pub fn new(history: History) -> HistoryWindow {
        let mut w = HistoryWindow {
            history,
            filter: HistoryFilter::All,
            sections: Vec::new(),
            selected: HashSet::new(),
            anchor: None,
            performed: Vec::new(),
            utc: false,
            thumbnails_revision: 0,
            columns: Cell::new(1),
            handle: None,
            language_revision: cornermark_l10n::revision(),
        };
        w.reload();
        w
    }

    fn calendar(&self) -> Box<dyn Calendar> {
        if self.utc { Box::new(Utc) } else { Box::new(LocalCalendar) }
    }

    /// Reads the history again under the filter; the selection keeps what is still listed.
    pub fn reload(&mut self) {
        let records = self.history.list(&self.filter.capture_filter());
        self.sections = model::sections(&records, self.history.now(), self.calendar().as_ref());
        let listed: HashSet<Uuid> = records.iter().map(|r| r.id).collect();
        self.selected.retain(|id| listed.contains(id));
        if self.anchor.is_some_and(|a| !listed.contains(&a)) {
            self.anchor = None;
        }
    }

    pub fn set_filter(&mut self, filter: HistoryFilter) {
        self.filter = filter;
        self.reload();
    }

    /// Every listed capture, in grid order.
    pub fn records(&self) -> Vec<CaptureRecord> {
        self.sections.iter().flat_map(|s| s.records.iter().cloned()).collect()
    }

    /// The selected captures, in grid order.
    pub fn selected_records(&self) -> Vec<CaptureRecord> {
        self.records().into_iter().filter(|r| self.selected.contains(&r.id)).collect()
    }

    pub fn select(&mut self, ids: &[Uuid]) {
        self.selected = ids.iter().copied().collect();
        self.anchor = ids.last().copied();
    }

    /// A click on a tile: ⌘ toggles it, ⇧ selects from the anchor to it, else it alone.
    pub fn click(&mut self, id: Uuid, mods: rune::Mods) {
        let toggle = if cfg!(target_os = "macos") { mods.cmd } else { mods.ctrl };
        if toggle {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
        } else if mods.shift
            && let Some(anchor) = self.anchor
        {
            let ids: Vec<Uuid> = self.records().iter().map(|r| r.id).collect();
            if let (Some(a), Some(b)) = (ids.iter().position(|i| *i == anchor), ids.iter().position(|i| *i == id)) {
                self.selected = ids[a.min(b)..=a.max(b)].iter().copied().collect();
            }
        } else {
            self.select(&[id]);
        }
    }

    /// Whether `action` would do anything for the selection (Swift `updateButtons`): every
    /// action needs a selection, Edit a picture or a recording for editing, Convert to GIF a plain
    /// video.
    pub fn enabled(&self, action: Action) -> bool {
        let selected = self.selected_records();
        match action {
            Action::Edit => selected.iter().any(|r| !r.is_recording() || r.opens_video_editor()),
            Action::MakeGif => selected.iter().any(CaptureRecord::makes_gif),
            _ => !selected.is_empty(),
        }
    }

    /// Whether the menu item for `action` is on (Swift `validateMenuItem`, which differs from the
    /// bar: Edit needs a picture, the others never switch off).
    pub fn menu_enabled(&self, action: Action) -> bool {
        let selected = self.selected_records();
        match action {
            Action::Edit => selected.iter().any(|r| !r.is_recording()),
            Action::MakeGif => selected.iter().any(CaptureRecord::makes_gif),
            _ => true,
        }
    }

    /// Runs `action` on the selection (Swift `perform`): Copy takes the first capture only, Edit
    /// what can be edited, Convert to GIF the plain videos, the rest every selected capture.
    pub fn perform(&mut self, action: Action, tx: &mut Tx) {
        let mut targets = self.selected_records();
        match action {
            Action::Copy => targets.truncate(1),
            Action::Edit => targets.retain(|r| !r.is_recording() || r.opens_video_editor()),
            Action::MakeGif => targets.retain(CaptureRecord::makes_gif),
            _ => {}
        }
        for record in &targets {
            self.run(action, record, tx);
        }
        if action == Action::Delete && !targets.is_empty() {
            self.reload();
        }
    }

    /// Opens one capture, as a double click does.
    pub fn open(&mut self, id: Uuid, tx: &mut Tx) {
        if let Some(record) = self.records().into_iter().find(|r| r.id == id) {
            self.run(Action::Edit, &record, tx);
        }
    }

    fn run(&mut self, action: Action, record: &CaptureRecord, tx: &mut Tx) {
        let h = &self.history;
        let outcome = match action {
            Action::Copy => h.copy(record),
            Action::Edit => match h.edit(record) {
                Opened::Done(outcome) => outcome,
                Opened::Play(file) => {
                    if let Err(e) = tx.open_path(&file) {
                        eprintln!("cornermark: could not play {}: {e:?}", file.display());
                    }
                    Outcome::Done
                }
            },
            Action::Restore => h.restore(record),
            Action::Reveal => {
                if let Some(path) = h.reveal_target(record)
                    && let Err(e) = tx.reveal_path(&path)
                {
                    eprintln!("cornermark: could not reveal {}: {e:?}", path.display());
                }
                Outcome::Done
            }
            Action::MakeGif => h.make_gif(record),
            Action::Delete => {
                h.delete(record);
                Outcome::Done
            }
        };
        if let Outcome::NotAvailableYet(feature) = outcome {
            eprintln!("cornermark: history {}: not available yet ({})", action.id(), feature.name());
        }
        self.performed.push((action, record.id, outcome));
    }

    /// Arrows move the selection through the grid, Delete deletes it, ⌘A selects every capture.
    pub fn key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        match &e.key {
            Key::Backspace | Key::Delete => {
                self.perform(Action::Delete, tx);
                true
            }
            Key::Command('a') => {
                let ids: Vec<Uuid> = self.records().iter().map(|r| r.id).collect();
                self.selected = ids.iter().copied().collect();
                true
            }
            Key::Enter => {
                if let Some(id) = self.anchor.filter(|a| self.selected.contains(a)) {
                    self.open(id, tx);
                }
                true
            }
            Key::Left | Key::Right | Key::Up | Key::Down => {
                let rtl = cornermark_l10n::is_right_to_left();
                let columns = self.columns.get().max(1) as isize;
                let step = match e.key {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Up => -columns,
                    _ => columns,
                };
                let step = if rtl && matches!(e.key, Key::Left | Key::Right) { -step } else { step };
                self.step(step);
                true
            }
            _ => false,
        }
    }

    fn step(&mut self, by: isize) {
        let ids: Vec<Uuid> = self.records().iter().map(|r| r.id).collect();
        if ids.is_empty() {
            return;
        }
        let at = self.anchor.and_then(|a| ids.iter().position(|i| *i == a));
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, ids.len() as isize - 1) as usize,
            None => 0,
        };
        self.select(&[ids[next]]);
    }
}

thread_local! {
    /// What the next window made on this thread reads from ([`AppSpec`] takes a plain `fn`).
    static HISTORY: std::cell::RefCell<Option<History>> = const { std::cell::RefCell::new(None) };
}

fn init() -> HistoryWindow {
    let history = HISTORY.with(|h| h.borrow().clone()).expect("history::window::app sets the history first");
    HistoryWindow::new(history)
}

fn on_key(s: &mut HistoryWindow, e: &KeyEvent, tx: &mut Tx) -> bool {
    s.key(e, tx)
}

/// The window as an app of its own (headless tests, `--window history`), over `history`.
pub fn app(history: History) -> App<HistoryWindow> {
    cornermark_design::register_fonts();
    HISTORY.with(|h| *h.borrow_mut() = Some(history));
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        min_size: Some(MIN_SIZE),
        on_key: Some(on_key),
        ..AppSpec::new("Capture History", WINDOW, init, view)
    })
    .chrome(rune::Chrome { full_size_content: true, traffic_lights: None, drag_regions: true });
    let handle = app.handle();
    app.handle().update(move |s, tx| {
        s.handle = Some(handle);
        tx.set_title(title());
    });
    follow_language(&app.handle());
    app
}

/// The window for the running app: created hidden, opened from the menu panel or a link.
pub fn spec(history: History) -> rune::WindowSpec<HistoryWindow> {
    rune::WindowSpec::from_app(KEY, app(history).windowless())
}

/// Writes every string again in the new language; the filter, the selection and the scroll stay.
pub fn follow_language(handle: &AppHandle<HistoryWindow>) {
    let handle = handle.clone();
    cornermark_l10n::on_change(move |_| {
        let revision = cornermark_l10n::revision();
        handle.update(move |s, tx| {
            s.language_revision = revision;
            s.reload();
            tx.set_title(title());
        });
    })
    .forever();
}

/// Tiles per line and the gap between them for a grid `width` wide: as many as fit, spread to
/// both edges.
pub fn grid_columns(width: f32) -> (usize, f32) {
    let room = (width - 2.0 * SIDE).max(ITEM.0);
    let columns = ((room / ITEM.0).floor() as usize).max(1);
    let gap = if columns > 1 { (room - columns as f32 * ITEM.0) / (columns - 1) as f32 } else { 0.0 };
    (columns, gap)
}

pub fn view(s: &HistoryWindow, cx: &mut Cx<HistoryWindow>) -> El {
    let t = Theme::from_cx(cx);
    let (width, _) = cx.window_size();
    let count = s.sections.iter().map(|sec| sec.records.len()).sum::<usize>();
    let mut content = col().key("history.grid").w_full().grow(1.0).min_h(0.0).fill(t.c(Role::BgWindow));
    if count == 0 {
        content =
            content.center().child(text(tr("No captures yet")).font(type_::HEADING).color(t.c(Role::TextSecondary)).key("history.empty"));
    } else {
        let (columns, gap) = grid_columns(width);
        s.columns.set(columns);
        let mut grid = col().w_full().on_background_press(|s: &mut HistoryWindow| {
            s.selected.clear();
        });
        for (index, section) in s.sections.iter().enumerate() {
            grid = grid.child(section_view(s, index, section, columns, gap, t));
        }
        content = content.child(col().key("history.scroll").w_full().h_full().scroll(ScrollSpec::default()).child(grid));
    }
    col()
        .key("history.window")
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(title_row(s, count, t))
        .child(Separator::horizontal().build(t))
        .child(content)
        .child(bar(s, t))
}

/// The filters and the count under the transparent title bar. The window buttons stay at the top
/// left in every language: the filters start after them, or in a right-to-left language the count
/// does, with the filters at the far right.
fn title_row(s: &HistoryWindow, count: usize, t: Theme) -> El {
    let titles: Vec<String> = HistoryFilter::ALL.iter().map(|f| f.title()).collect();
    let labels: Vec<&str> = titles.iter().map(String::as_str).collect();
    let filters = Segments::labels(&labels)
        .size(ComponentSize::Small)
        .selected(s.filter.index())
        .build(t, |s: &mut HistoryWindow, i, _| s.set_filter(HistoryFilter::from_index(i)))
        .key("history.filter")
        .label(tr("Filter"));
    let count = text(s.filter.count_text(count)).font(type_::CAPTION).color(t.c(Role::TextSecondary)).key("history.count");
    let (start, end) = if cornermark_l10n::is_right_to_left() { (space::S16, TITLE_LEADING) } else { (TITLE_LEADING, space::S16) };
    row()
        .key("history.titleRow")
        .w_full()
        .h(TITLE_ROW_HEIGHT)
        .center_y()
        .pl(start)
        .pr(end)
        .gap(space::S16)
        .fill(t.c(Role::BgSurface))
        .window_drag()
        .child(filters)
        .child(el().grow(1.0))
        .child(count)
}

fn section_view(s: &HistoryWindow, index: usize, section: &Section, columns: usize, gap: f32, t: Theme) -> El {
    let header = row()
        .key(format!("history.header.{index}"))
        .w_full()
        .h(HEADER_HEIGHT)
        .items_end()
        .pl(space::S16)
        .pb(space::S6)
        .child(text(section.title.clone()).font(type_::HEADING).color(t.c(Role::TextPrimary)).role("heading"));
    let mut lines = col().w_full().px(SIDE).pt(SECTION_TOP).pb(SECTION_BOTTOM).gap(LINE_SPACING);
    for chunk in section.records.chunks(columns) {
        let mut line = row().gap(gap);
        for record in chunk {
            line = line.child(item_view(s, record, t));
        }
        lines = lines.child(line);
    }
    col().w_full().child(header).child(lines)
}

/// One tile: the picture in a fixed well, a ring when selected (or hovered), a recording's length
/// on its picture, the title and the date under it.
fn item_view(s: &HistoryWindow, record: &CaptureRecord, t: Theme) -> El {
    let id = record.id;
    let well_w = ITEM.0 - 2.0 * INSET;
    let well_h = ITEM.1 - INSET - FOOTER_HEIGHT;
    let handle = s.handle.clone();
    let thumb = s.history.thumbnail(id, move || {
        if let Some(h) = handle {
            h.update(|w, _| w.thumbnails_revision += 1);
        }
    });
    let picture = thumb.map(|th| {
        let f = crate::quick_access::model::fit(th.size, [0.0, 0.0, f64::from(well_w), f64::from(well_h)]);
        el().size(f[2] as f32, f[3] as f32).pixels(&th.pixels)
    });
    let now = s.history.now();
    let date = model::time_text(record.created_unix(), now, s.calendar().as_ref(), s.utc);
    let selected = s.selected.contains(&id);
    let ring = |width: f32| {
        let out = RING_GAP + width;
        el().absolute(INSET - out, INSET - out).size(well_w + 2.0 * out, well_h + 2.0 * out).radius(radius::MD + out).continuous_corners()
    };
    let mut tile = el()
        .key(format!("history.item.{id}"))
        .size(ITEM.0, ITEM.1)
        .role("group")
        .label(model::tile_label(record, &date))
        .on_press(move |s: &mut HistoryWindow, tx: &mut Tx| s.click(id, tx.mods()))
        .on_double_press(move |s: &mut HistoryWindow, tx: &mut Tx| s.open(id, tx))
        .on_secondary_press(move |s: &mut HistoryWindow, p, tx: &mut Tx| {
            if !s.selected.contains(&id) {
                s.select(&[id]);
            }
            context_menu(s, p, tx);
        })
        .child(el().absolute(INSET, INSET).size(well_w, well_h).child(ImageWell::new(picture).build(t).w_full().h_full()));
    tile = if selected {
        tile.child(ring(2.0).border(2.0, t.c(Role::AccentMark)).key(format!("history.selected.{id}")).a11y_hidden())
    } else {
        tile.child(ring(1.0).border(1.0, rune::Color::TRANSPARENT).hover_border(t.c(Role::BorderStrong)).a11y_hidden())
    };
    if let Some(video) = &record.video {
        tile = tile.child(duration_badge(&model::duration_text(video.duration), model::video_symbol(video.format), well_w, well_h, t));
    }
    let lines = col()
        .absolute(INSET, INSET + well_h + space::S8)
        .w(well_w)
        .gap(space::S2)
        .child(
            text(model::tile_title(record))
                .font(type_::LABEL)
                .color(t.c(Role::TextPrimary))
                .truncate()
                .w_full()
                .a11y_hidden()
                .key(format!("history.title.{id}")),
        )
        .child(text(date).font(type_::READOUT).color(t.c(Role::TextSecondary)).truncate().w_full().a11y_hidden());
    tile.child(lines)
}

/// A small HUD plate in the well's bottom corner on the language's starting side: a video or GIF
/// glyph and the length, dark in both appearances like the card's overlay buttons.
fn duration_badge(duration: &str, symbol: &'static str, well_w: f32, well_h: f32, t: Theme) -> El {
    let dark = t.dark();
    let height = type_::READOUT.line_height + space::S4;
    let width = space::S6 + size::ICON_SMALL + space::S4 + rune::text::measure(duration, &[], type_::READOUT, None).0.ceil() + space::S6;
    let x = if cornermark_l10n::is_right_to_left() { INSET + well_w - space::S6 - width } else { INSET + space::S6 };
    row()
        .absolute(x, INSET + well_h - space::S6 - height)
        .size(width, height)
        .px(space::S6)
        .gap(space::S4)
        .center_y()
        .radius(radius::XS)
        .fill(dark.c(Role::BgHud))
        .dir(language::direction())
        .a11y_hidden()
        .child(glyph::glyph(symbol, size::ICON_SMALL - 2.0, dark.c(Role::TextPrimary)))
        .child(text(duration.to_owned()).font(type_::READOUT).color(dark.c(Role::TextPrimary)))
}

/// The bar under the grid: Copy (the primary action), Edit, Show Overlay, Reveal, Convert to
/// GIF, and Delete at the far end.
fn bar(s: &HistoryWindow, t: Theme) -> El {
    let button = |action: Action, variant: ButtonVariant, symbol: Option<&str>| {
        let mut b = Button::new(action.title()).variant(variant).size(ComponentSize::Small).disabled(!s.enabled(action));
        if let Some(symbol) = symbol {
            b = b.symbol(symbol);
        }
        b.build(t).key(format!("history.{}", action.id())).on_press(move |s: &mut HistoryWindow, tx: &mut Tx| s.perform(action, tx))
    };
    let buttons = row()
        .w_full()
        .h_full()
        .center_y()
        .px(space::S12)
        .gap(space::S8)
        .child(button(Action::Copy, ButtonVariant::Primary, None))
        .child(button(Action::Edit, ButtonVariant::Ghost, None))
        .child(button(Action::Restore, ButtonVariant::Ghost, None))
        .child(button(Action::Reveal, ButtonVariant::Ghost, None))
        .child(button(Action::MakeGif, ButtonVariant::Ghost, None))
        .child(el().grow(1.0))
        .child(button(Action::Delete, ButtonVariant::DangerGhost, Some("trash")));
    col().key("history.bar").w_full().h(BAR_HEIGHT).fill(t.c(Role::BgSurface)).child(Separator::horizontal().build(t)).child(buttons)
}

/// The menu on a right click: the bar's actions for the selection (Swift `makeMenu`).
fn context_menu(s: &HistoryWindow, at: rune::PointerPress, tx: &mut Tx) {
    let item = |a: Action| PopupItem::new(a.id(), a.title()).enabled(s.menu_enabled(a));
    let menu = PopupMenu::new()
        .item(item(Action::Restore))
        .item(item(Action::Edit))
        .item(item(Action::Copy))
        .item(item(Action::Reveal))
        .item(item(Action::MakeGif))
        .separator()
        .item(item(Action::Delete));
    tx.popup_menu(menu, at, |s: &mut HistoryWindow, picked, tx| {
        if let Some(action) = picked.and_then(Action::from_id) {
            s.perform(action, tx);
        }
    });
}
