//! `Select`: a field that picks one item of a list, with its own menu instead of the system's.
//!
//! The menu's behaviour is [`SelectState`], a plain state machine the screen keeps in its state:
//! keys (Swift `Select.keyDown` and `handleMenuKey`), opening and closing, the highlight and
//! type-to-jump. Where the menu goes is [`place_menu`] (Swift `Select.place`).

use rune::{Anim, Curve, Cx, Easing, El, Key, KeyEvent, Transition, Tx, Vec2, col, el, row, text};

use super::Interaction;
use crate::glyph::glyph;
use crate::look::{self, InteractionState};
use crate::{Role, Theme, motion, radius, size, space, text as type_};

/// One row of a [`Select`]'s menu.
#[derive(Clone, Debug, PartialEq)]
pub enum SelectItem {
    Item { title: String, swatch: Option<crate::Srgb>, enabled: bool },
    Separator,
}

impl SelectItem {
    pub fn new(title: impl Into<String>) -> SelectItem {
        SelectItem::Item { title: title.into(), swatch: None, enabled: true }
    }

    /// An item with a colour sample before its title (Ratio, Color).
    pub fn swatch(title: impl Into<String>, color: crate::Srgb) -> SelectItem {
        SelectItem::Item { title: title.into(), swatch: Some(color), enabled: true }
    }

    /// An item that shows but can't be picked.
    pub fn disabled(self) -> SelectItem {
        match self {
            SelectItem::Item { title, swatch, .. } => SelectItem::Item { title, swatch, enabled: false },
            s => s,
        }
    }

    fn title(&self) -> Option<&str> {
        match self {
            SelectItem::Item { title, .. } => Some(title),
            SelectItem::Separator => None,
        }
    }

    fn pickable(&self) -> bool {
        matches!(self, SelectItem::Item { enabled: true, .. })
    }
}

const ROW: f32 = size::CONTROL;
const SEPARATOR_ROW: f32 = space::S4 * 2.0 + 1.0;
const PADDING: f32 = space::S6;
const SWATCH: f32 = size::ICON_SMALL;
/// The gap between the field and its menu.
const GAP: f32 = space::S4;

/// A key the select acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectKey {
    Up,
    Down,
    /// Home or Page Up.
    Home,
    /// End or Page Down.
    End,
    /// Return or keypad Enter.
    Return,
    Space,
    Escape,
    Tab,
    /// Typed characters.
    Text(String),
    /// Any key with Command (Ctrl off macOS).
    Command,
    Other,
}

impl SelectKey {
    pub fn from_event(e: &KeyEvent) -> SelectKey {
        if e.mods.cmd {
            return SelectKey::Command;
        }
        match &e.key {
            Key::Up => SelectKey::Up,
            Key::Down => SelectKey::Down,
            Key::Home | Key::PageUp => SelectKey::Home,
            Key::End | Key::PageDown => SelectKey::End,
            Key::Enter => SelectKey::Return,
            Key::Escape => SelectKey::Escape,
            Key::Tab => SelectKey::Tab,
            Key::Text(t) if t == " " => SelectKey::Space,
            Key::Text(t) => SelectKey::Text(t.clone()),
            Key::Command(_) => SelectKey::Command,
            _ => SelectKey::Other,
        }
    }
}

/// What a key or click did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectOutcome {
    /// The key was not the select's: let it go on (a Command shortcut, or a key while closed).
    Ignored,
    /// The select took the key.
    Handled,
    /// The item at this index was picked; the menu is closed.
    Picked(usize),
}

/// How the menu was opened, which decides whether it animates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenedBy {
    /// A click: a short fade and growth from the field (fade only under Reduce Motion).
    #[default]
    Pointer,
    /// Keys or assistive technology: at once, since they are the fast path.
    Keys,
}

/// A select's menu: open or not, the highlighted row, and what was typed to jump to an item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectState {
    open: Option<OpenedBy>,
    highlighted: Option<usize>,
    typed: String,
    typed_at: f64,
    /// When the press that opened the menu went down, while it is held.
    pressed_at: Option<f64>,
}

impl SelectState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn opened_by(&self) -> Option<OpenedBy> {
        self.open
    }

    /// The highlighted row while open.
    pub fn highlighted(&self) -> Option<usize> {
        self.highlighted.filter(|_| self.is_open())
    }

    /// Opens the menu with the picked item highlighted (or the first one that can be picked).
    pub fn open(&mut self, items: &[SelectItem], selected: usize, by: OpenedBy) {
        if items.is_empty() {
            return;
        }
        self.open = Some(by);
        self.typed.clear();
        self.highlighted = if items.get(selected).is_some_and(SelectItem::pickable) {
            Some(selected)
        } else {
            items.iter().position(SelectItem::pickable)
        };
    }

    /// Closes without picking.
    pub fn close(&mut self) {
        self.open = None;
        self.highlighted = None;
    }

    /// Highlights row `index` (the pointer is over it).
    pub fn hover(&mut self, items: &[SelectItem], index: usize) {
        if self.is_open() && items.get(index).is_some_and(SelectItem::pickable) {
            self.highlighted = Some(index);
        }
    }

    /// Picks row `index` if it can be picked, closing the menu.
    pub fn pick(&mut self, items: &[SelectItem], index: usize) -> SelectOutcome {
        if !items.get(index).is_some_and(SelectItem::pickable) {
            return SelectOutcome::Handled;
        }
        self.close();
        SelectOutcome::Picked(index)
    }

    /// What `key` does, `now` seconds into some clock (for type-to-jump, which forgets what was
    /// typed after a second). Closed, Space, Return and the arrows open the menu; open, the
    /// arrows, Home and End move the highlight, letters jump to the item they start, Return or
    /// Space picks, Escape and Tab close, and a Command shortcut closes and goes on.
    pub fn key(&mut self, items: &[SelectItem], selected: usize, key: SelectKey, now: f64) -> SelectOutcome {
        if !self.is_open() {
            return match key {
                SelectKey::Space | SelectKey::Return | SelectKey::Up | SelectKey::Down => {
                    self.open(items, selected, OpenedBy::Keys);
                    SelectOutcome::Handled
                }
                _ => SelectOutcome::Ignored,
            };
        }
        match key {
            SelectKey::Command => {
                self.close();
                SelectOutcome::Ignored
            }
            SelectKey::Down => self.step(items, 1),
            SelectKey::Up => self.step(items, -1),
            SelectKey::Home => self.end(items, false),
            SelectKey::End => self.end(items, true),
            SelectKey::Return | SelectKey::Space => match self.highlighted {
                Some(i) => self.pick(items, i),
                None => {
                    self.close();
                    SelectOutcome::Handled
                }
            },
            SelectKey::Escape | SelectKey::Tab => {
                self.close();
                SelectOutcome::Handled
            }
            SelectKey::Text(t) => {
                let letters: String = t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
                if letters.is_empty() {
                    return SelectOutcome::Handled;
                }
                if now - self.typed_at > 1.0 {
                    self.typed.clear();
                }
                self.typed_at = now;
                self.typed.push_str(&letters);
                let typed = self.typed.clone();
                if let Some(i) =
                    items.iter().position(|it| it.pickable() && it.title().is_some_and(|t| t.to_lowercase().starts_with(&typed)))
                {
                    self.highlighted = Some(i);
                }
                SelectOutcome::Handled
            }
            SelectKey::Other => SelectOutcome::Handled,
        }
    }

    fn step(&mut self, items: &[SelectItem], by: isize) -> SelectOutcome {
        let mut i = match self.highlighted {
            Some(h) => h as isize,
            None if by > 0 => -1,
            None => items.len() as isize,
        };
        loop {
            i += by;
            if i < 0 || i >= items.len() as isize {
                break;
            }
            if items[i as usize].pickable() {
                self.highlighted = Some(i as usize);
                break;
            }
        }
        SelectOutcome::Handled
    }

    fn end(&mut self, items: &[SelectItem], last: bool) -> SelectOutcome {
        let found = if last { items.iter().rposition(SelectItem::pickable) } else { items.iter().position(SelectItem::pickable) };
        if found.is_some() {
            self.highlighted = found;
        }
        SelectOutcome::Handled
    }
}

/// Where the menu goes, `[x, y, width, height]` in the same space as `trigger` and `visible`
/// (y down): under the field, leading edges aligned (right edges in a right-to-left language),
/// or above it where there is no room below; always inside `visible`, on whole points. The
/// second value says whether it went above. Swift `Select.place`, with y flipped.
pub fn place_menu(menu: [f32; 2], trigger: [f32; 4], visible: [f32; 4], rtl: bool) -> ([f32; 4], bool) {
    let [w, h] = menu;
    let [tx, ty, tw, th] = trigger;
    let [vx, vy, vw, vh] = visible;
    let (top, bottom) = (vy, vy + vh);
    let mut y = ty + th + GAP;
    let mut above = false;
    if y + h > bottom {
        let up = ty - GAP - h;
        if up >= top || ty - top > bottom - (ty + th) {
            y = up;
            above = true;
        }
    }
    y = y.min(bottom - h).max(top);
    let aligned = if rtl { tx + tw - w } else { tx };
    let x = aligned.min(vx + vw - w).max(vx);
    ([x.round(), y.round(), w, h], above)
}

/// A 28pt `bgControl` field: the picked item's title (and swatch) leading, `chevron.down`
/// trailing. Open, its menu hangs under it (or over it, see [`place_menu`]), at least as wide: opaque
/// `bgRaised`, a `separator` edge, `Radius.lg`, 28pt rows, the highlighted row `bgControl`, the
/// picked item in `bodyStrong` with a trailing check. Screen readers read a pop-up button with
/// its value, expanded while open; the rows are menu items. Give it a [`Select::key`] unique in
/// the window: the menu is placed from the field's laid-out frame.
pub struct Select {
    key: String,
    label: String,
    items: Vec<SelectItem>,
    selected: usize,
    state: SelectState,
    width: Option<f32>,
    placement: Option<([f32; 4], bool)>,
    /// The menu's frame in window points and the window's width, for a menu drawn in a layer.
    window_frame: Option<([f32; 4], f32, f32)>,
    layer: Option<&'static str>,
    interaction: Interaction,
}

/// Where the open menu's rows are, in the field's own points: what a press dragged from the
/// field lands on.
#[derive(Clone)]
struct RowGeometry {
    origin: [f32; 2],
    width: f32,
    rows: Vec<(f32, f32, bool)>,
}

impl RowGeometry {
    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let (lx, ly) = (x - self.origin[0], y - self.origin[1]);
        if lx < 0.0 || lx > self.width {
            return None;
        }
        self.rows.iter().position(|(top, h, pickable)| *pickable && ly >= *top && ly < top + h)
    }
}

/// The menu's height for `items`.
fn menu_height(items: &[SelectItem]) -> f32 {
    2.0 * PADDING + items.iter().map(|i| if matches!(i, SelectItem::Separator) { SEPARATOR_ROW } else { ROW }).sum::<f32>()
}

impl Select {
    /// `key` names the field in the window; `label` names it for screen readers (Ratio).
    pub fn new(key: impl Into<String>, label: impl Into<String>, items: Vec<SelectItem>, selected: usize) -> Select {
        Select {
            key: key.into(),
            label: label.into(),
            items,
            selected,
            state: SelectState::default(),
            width: None,
            placement: None,
            window_frame: None,
            layer: None,
            interaction: Interaction::default(),
        }
    }

    /// The menu's state, kept by the screen.
    pub fn state(mut self, state: &SelectState) -> Self {
        self.state = state.clone();
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    /// Places the open menu inside the window from the field's frame in the last layout.
    pub fn place_in<S>(mut self, cx: &Cx<S>) -> Self {
        let (ww, wh) = cx.window_size();
        let menu = [self.width.unwrap_or(0.0), menu_height(&self.items)];
        let rtl = cornermark_l10n::is_right_to_left();
        // In window points, then made relative to the field, which the menu hangs from.
        let placed = cx.layout_with(&self.key, move |field| {
            let (r, above) = place_menu(menu, field, [0.0, 0.0, ww, wh], rtl);
            (([r[0] - field[0], r[1] - field[1], r[2], r[3]], above), r)
        });
        self.placement = placed.map(|(p, _)| p);
        self.window_frame = placed.map(|(_, r)| (r, ww, wh));
        self
    }

    /// Draws the open menu in the window's layer `target` (an `El::overlay_target` spanning the
    /// window from its top-left), above everything laid out after the field. Needs
    /// [`Self::place_in`]. A form whose rows follow the field needs it: a menu drawn in place
    /// would sit under the next rows.
    pub fn in_layer(mut self, target: &'static str) -> Self {
        self.layer = Some(target);
        self
    }

    /// Pins the field's look for the gallery and tests.
    pub fn pinned(mut self, state: InteractionState) -> Self {
        self.interaction.forced = Some(state);
        if state == InteractionState::Disabled {
            self.interaction.disabled = true;
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.interaction.disabled = disabled;
        self
    }

    fn offset(&self) -> ([f32; 2], bool) {
        match self.placement {
            Some((r, above)) => ([r[0], r[1]], above),
            None => ([0.0, size::CONTROL + GAP], false),
        }
    }

    fn row_geometry(&self) -> RowGeometry {
        let (origin, _) = self.offset();
        let mut top = PADDING;
        let rows = self
            .items
            .iter()
            .map(|i| {
                let h = if matches!(i, SelectItem::Separator) { SEPARATOR_ROW } else { ROW };
                let row = (top, h, i.pickable());
                top += h;
                row
            })
            .collect();
        RowGeometry { origin, width: self.width.unwrap_or(0.0), rows }
    }

    /// `state_of` names where the screen keeps this select's [`SelectState`]; `on_pick` gets the
    /// picked item's index.
    pub fn build<S: 'static>(
        self,
        t: Theme,
        state_of: impl Fn(&mut S) -> &mut SelectState + Clone + 'static,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let i = self.interaction;
        let open = self.state.is_open() && !i.is_disabled();
        // Open, the field shows pressed.
        let state = if open && i.forced.is_none() { InteractionState::Pressed } else { i.state() };
        let rest = look::select(state);
        let picked = self.items.get(self.selected).cloned();
        let title = picked.as_ref().and_then(|p| p.title().map(str::to_owned)).unwrap_or_default();

        let mut trigger = row()
            .key(self.key.clone())
            .h(size::CONTROL)
            .center_y()
            .px(space::S8)
            .gap(space::S6)
            .radius(radius::MD)
            .continuous_corners()
            .fill(t.c(rest.fill.unwrap_or(Role::BgControl)))
            .motion(rune::Spring::NONE)
            .role("combobox")
            .label(self.label.clone())
            .help(title.clone())
            .expanded(open);
        if let Some(w) = self.width {
            trigger = trigger.w(w);
        }
        if i.live() && !open {
            trigger = trigger.hover_fill(t.c(Role::BgControlHover));
        }
        if let Some(SelectItem::Item { swatch: Some(c), .. }) = &picked {
            trigger = trigger.child(el().size(SWATCH, SWATCH).radius(radius::XS / 2.0).fill(c.to_rune()).a11y_hidden());
        }
        trigger = trigger.child(text(title).font(type_::LABEL).color(t.c(rest.text)).grow(1.0).truncate().a11y_hidden()).child(glyph(
            "chevron.down",
            size::ICON_SMALL,
            t.c(if state == InteractionState::Disabled { Role::TextDisabled } else { Role::TextSecondary }),
        ));
        if i.is_disabled() {
            return trigger.disabled(true);
        }
        let items = std::rc::Rc::new(self.items.clone());
        let selected = self.selected;
        // The pointer: a press opens (or, open, closes) at once, as AppKit's mouse-down does; a
        // press that drags onto an item, or is held a moment, picks the item it lets go on.
        let geometry = self.row_geometry();
        let (drag_items, drag_state, drag_pick) = (items.clone(), state_of.clone(), on_pick.clone());
        trigger = trigger.on_drag(move |s: &mut S, d: &mut rune::Drag, tx: &mut Tx| {
            let st = drag_state(s);
            match d.phase {
                rune::Phase::Down => {
                    if st.is_open() {
                        st.close();
                        tx.instant();
                    } else {
                        st.open(&drag_items, selected, OpenedBy::Pointer);
                        st.pressed_at = Some(clock());
                        // Drag commits land at once unless asked: this one shows the entrance.
                        tx.animated();
                    }
                }
                rune::Phase::Move => {
                    if let Some(row) = geometry.row_at(d.x, d.y) {
                        st.hover(&drag_items, row);
                    }
                }
                rune::Phase::Up => {
                    let Some(at) = st.pressed_at.take() else { return };
                    let moved = (d.x - d.start_x).hypot(d.y - d.start_y) > space::S4;
                    let held = clock() - at > 0.35;
                    if d.cancelled() || !(moved || held) {
                        return;
                    }
                    if let Some(row) = geometry.row_at(d.x, d.y)
                        && let SelectOutcome::Picked(i) = st.pick(&drag_items, row)
                    {
                        tx.instant();
                        if i != selected {
                            drag_pick(s, i, tx);
                        }
                    }
                }
            }
        });
        // Assistive technology presses it: open or close at once.
        let (press_items, press_state) = (items.clone(), state_of.clone());
        trigger = trigger.focusable(true).on_press(move |s: &mut S, tx: &mut Tx| {
            if tx.press_point().is_some() {
                return;
            }
            let st = press_state(s);
            if st.is_open() {
                st.close();
            } else {
                st.open(&press_items, selected, OpenedBy::Keys);
            }
            tx.instant();
        });
        let (key_items, key_state, key_pick) = (items.clone(), state_of.clone(), on_pick.clone());
        trigger = trigger.on_key_preview(move |s: &mut S, e: &KeyEvent, tx: &mut Tx| {
            let now = clock();
            match key_state(s).key(&key_items, selected, SelectKey::from_event(e), now) {
                SelectOutcome::Ignored => false,
                SelectOutcome::Handled => {
                    tx.instant();
                    true
                }
                SelectOutcome::Picked(index) => {
                    tx.instant();
                    if index != selected {
                        key_pick(s, index, tx);
                    }
                    true
                }
            }
        });
        let (layer_target, window_frame) = (self.layer, self.window_frame);
        let mut out = col().child(trigger);
        if open {
            // Open, the menu sees every key first, wherever focus is.
            let (layer_items, layer_state, layer_pick) = (items.clone(), state_of.clone(), on_pick.clone());
            let menu = self.menu(t, &items, state_of, on_pick).key_layer(move |s: &mut S, e: &KeyEvent, tx: &mut Tx| {
                match layer_state(s).key(&layer_items, selected, SelectKey::from_event(e), clock()) {
                    SelectOutcome::Ignored => false,
                    SelectOutcome::Handled => {
                        tx.instant();
                        true
                    }
                    SelectOutcome::Picked(index) => {
                        tx.instant();
                        if index != selected {
                            layer_pick(s, index, tx);
                        }
                        true
                    }
                }
            });
            match (layer_target, window_frame) {
                (Some(target), Some((r, ww, wh))) => {
                    // The layer spans the window and mirrors in a right-to-left language, so
                    // the menu's inset is from the leading edge.
                    let x = if cornermark_l10n::is_right_to_left() { ww - r[0] - r[2] } else { r[0] };
                    let mut menu = menu.absolute(x, r[1]);
                    // Taller than the window (the 41 languages), it scrolls, as an AppKit menu does.
                    if r[3] > wh {
                        menu = menu.h(wh).scroll(rune::ScrollSpec::default());
                    }
                    out = out.portal(target, menu);
                }
                _ => out = out.child(menu),
            }
        }
        out
    }

    fn menu<S: 'static>(
        &self,
        t: Theme,
        items: &std::rc::Rc<Vec<SelectItem>>,
        state_of: impl Fn(&mut S) -> &mut SelectState + Clone + 'static,
        on_pick: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let highlighted = self.state.highlighted();
        let (offset, above) = self.offset();
        let mut menu = col()
            .key(format!("{}-menu", self.key))
            .absolute(offset[0], offset[1])
            .min_w(self.width.unwrap_or(0.0))
            .padding(PADDING)
            .radius(radius::LG)
            .continuous_corners()
            .fill(t.c(Role::BgRaised))
            .border(1.0, t.c(Role::Separator))
            .role("menu")
            .label(self.label.clone());
        // Opened by the pointer: 0.20 s ease-out, opacity and growth from 96% at the edge that
        // meets the field (Rune keeps only the fade under Reduce Motion). Opened by keys: the
        // commit is instant, so it shows at once. Closing is always at once.
        let [x1, y1, x2, y2] = motion::EASE_OUT;
        let ease = Curve::tween(motion::BASE, Easing::cubic(x1, y1, x2, y2));
        let grow = Transition::scale_anchor(motion::ENTER_SCALE, Vec2::new(0.5, if above { 1.0 } else { 0.0 }));
        menu = menu.transition(Transition::asymmetric(grow, Transition::none())).transition_motion(ease, Anim::INSTANT);
        // The system's window shadow under a menu panel.
        let black = |a: f32| rune::Color { r: 0.0, g: 0.0, b: 0.0, a };
        menu = menu
            .box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 1.0, spread: 0.0, color: black(0.12), inset: false })
            .box_shadow(rune::Shadow { x: 0.0, y: 8.0, blur: 24.0, spread: 0.0, color: black(0.22), inset: false });
        for (index, item) in items.iter().enumerate() {
            match item {
                SelectItem::Separator => {
                    menu = menu.child(
                        el().h(SEPARATOR_ROW).px(space::S8).center_y().a11y_hidden().child(el().h(1.0).w_full().fill(t.c(Role::Separator))),
                    );
                }
                SelectItem::Item { title, swatch, enabled } => {
                    let picked = index == self.selected;
                    let ink = t.c(if *enabled { Role::TextPrimary } else { Role::TextDisabled });
                    let mut r = row()
                        .h(ROW)
                        .center_y()
                        .px(space::S8)
                        .gap(space::S8)
                        .radius(radius::SM)
                        .continuous_corners()
                        .motion(rune::Spring::NONE)
                        .role("menuitemradio")
                        .checked(picked)
                        .a11y_selected(highlighted == Some(index))
                        .label(title.clone());
                    if highlighted == Some(index) && *enabled {
                        r = r.fill(t.c(Role::BgControl));
                    }
                    if let Some(c) = swatch {
                        r = r.child(el().size(SWATCH, SWATCH).radius(radius::XS / 2.0).fill(c.to_rune()).a11y_hidden());
                    }
                    r = r.child(
                        text(title.clone()).font(if picked { type_::BODY_STRONG } else { type_::BODY }).color(ink).grow(1.0).a11y_hidden(),
                    );
                    r = r.child(if picked {
                        glyph("checkmark", size::ICON_SMALL, t.c(Role::TextPrimary))
                    } else {
                        el().size(SWATCH, SWATCH)
                    });
                    if *enabled {
                        let (pick, st, its, hover_st, hover_its) =
                            (on_pick.clone(), state_of.clone(), items.clone(), state_of.clone(), items.clone());
                        let selected = self.selected;
                        r = r.on_hover(move |s: &mut S| hover_st(s).hover(&hover_its, index)).on_press(move |s: &mut S, tx: &mut Tx| {
                            tx.instant();
                            if let SelectOutcome::Picked(i) = st(s).pick(&its, index)
                                && i != selected
                            {
                                pick(s, i, tx);
                            }
                        });
                    } else {
                        r = r.disabled(true);
                    }
                    menu = menu.child(r);
                }
            }
        }
        // A press outside closes the menu and goes on to whatever it hit (a press on the field
        // is the field's own: it only closes).
        let (outside, trigger_w) = (state_of.clone(), self.width.unwrap_or(0.0));
        let field = [-offset[0], -offset[1], trigger_w, size::CONTROL];
        menu = menu.on_any_press(move |s: &mut S, _: rune::PointerButton, p: rune::PointerEvent, _: &mut Tx| {
            let inside = p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h;
            let on_field = p.x >= field[0] && p.x <= field[0] + field[2] && p.y >= field[1] && p.y <= field[1] + field[3];
            // No instant commit here: the press goes on to what it hit, which keeps its own
            // motion; the menu has no exit, so it goes at once either way.
            if !inside && !on_field {
                outside(s).close();
            }
        });
        let close = state_of;
        menu.on_escape(move |s: &mut S, tx: &mut Tx| {
            tx.instant();
            close(s).close();
        })
    }
}

/// Seconds on a process clock, for type-to-jump.
fn clock() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}
