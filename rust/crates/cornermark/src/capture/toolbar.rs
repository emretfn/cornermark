//! The all-in-one toolbar (Swift `SelectionToolbar` and `CaptureSession.updateToolbar`): the six
//! modes, the aspect lock, the exact width and height, and Capture. It floats under the
//! selection (above it, or inside it, where there is no room), or near the top of the pointer's
//! display before anything is selected. Its buttons send the machine `Input::Toolbar` actions.

use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{
    AspectLock, DisplayGeometry, Flow, Input, Intent, OverlayState, SelectionMachine, ToolbarAction, ToolbarMode,
};
use cornermark_design::look::{ButtonVariant, SurfaceStyle};
use cornermark_design::{
    Button, ComponentSize, IconButton, Role, Select, SelectItem, Separator, Surface, Theme, size, space, text as type_,
};
use cornermark_l10n::{tr, tr_ctx};
use rune::{Cx, El, TextEdit, Tx, el, row, text, text_input};

use super::overlay::{Pane, readout_number};

/// The pill's padding around its row.
const PAD: f64 = space::S4 as f64;
const ROW: f64 = size::CONTROL_LARGE as f64;
const FIELD: f64 = 48.0;
const ASPECT: f64 = 72.0;
/// A divider and the space either side of it.
const DIVIDER: f64 = space::S8 as f64 * 2.0 + 1.0;
const TIMES: f64 = space::S16 as f64;

/// The toolbar's modes, their glyphs and names, left to right.
fn modes() -> [(ToolbarMode, &'static str, String); 6] {
    [
        (ToolbarMode::Area, "rectangle.dashed", tr("Area")),
        (ToolbarMode::Window, "macwindow", tr("Window")),
        (ToolbarMode::Fullscreen, "display", tr("Fullscreen")),
        (ToolbarMode::Scrolling, "arrow.up.and.down.text.horizontal", tr("Scrolling")),
        (ToolbarMode::Timer, "timer", tr("Timer")),
        (ToolbarMode::Record, "record.circle", tr("Record")),
    ]
}

/// The name of an aspect lock in the menu (Swift `AspectLock.title`).
pub fn aspect_title(lock: AspectLock) -> String {
    match lock {
        AspectLock::Free => tr("Free"),
        AspectLock::Ratio(w, h) => format!("{w}:{h}"),
    }
}

/// The Capture button's width: its title and the large button's padding.
fn capture_width() -> f64 {
    let title = tr_ctx("Capture", "button");
    f64::from(rune::text::measure(&title, &[], type_::BODY_STRONG, None).0).ceil() + 2.0 * f64::from(space::S16)
}

/// The visible pill's size in points (Swift `SelectionToolbar.pillRect`).
pub fn pill_size() -> (f64, f64) {
    let buttons = 6.0 * ROW + 5.0 * f64::from(space::S4);
    let fields = FIELD + TIMES + FIELD;
    (PAD + buttons + DIVIDER + ASPECT + DIVIDER + fields + DIVIDER + capture_width() + PAD, ROW + 2.0 * PAD)
}

/// Where the pill goes: the display that shows it and its rect in global points (y up), or `None`
/// when the overlay shows no toolbar (Swift `updateToolbar`, the toolbar half; a recording's
/// panel is R1's).
pub fn place(m: &SelectionMachine, pill: (f64, f64)) -> Option<(DisplayGeometry, Rect)> {
    if m.config.flow != Flow::Adjustable || m.config.intent == Intent::Record {
        return None;
    }
    let anchor = match &m.state {
        OverlayState::Armed | OverlayState::WindowHover(_) => None,
        OverlayState::Adjusting(sel, _) => Some(sel.rect),
        OverlayState::WindowPicked(w) => Some(w.frame),
        _ => return None,
    };
    let (pw, ph) = pill;
    let (display, mut origin) = match anchor {
        Some(anchor_rect) => {
            let display = m.chrome_display(&anchor_rect).unwrap_or_else(|| m.config.displays[0].clone());
            let f = display.frame;
            // Hug the part of the selection on this display, so the pill never straddles two.
            let part = anchor_rect.intersection(&f);
            let anchor = if part.is_empty() { anchor_rect } else { part };
            let mut o = Point::new(anchor.mid_x() - pw / 2.0, anchor.min_y() - 12.0 - ph);
            if o.y < f.min_y() + 8.0 {
                o.y = anchor.max_y() + 12.0;
                if o.y + ph > f.max_y() - 8.0 {
                    o.y = anchor.min_y() + 12.0;
                }
            }
            o.y = o.y.max(f.min_y() + 8.0).min(f.max_y() - ph - 8.0);
            (display, o)
        }
        None => {
            let display = m.display(m.cursor).unwrap_or_else(|| m.config.displays[0].clone());
            let f = display.frame;
            (display.clone(), Point::new(f.mid_x() - pw / 2.0, f.min_y() + 90.0))
        }
    };
    let f = display.frame;
    origin.x = origin.x.max(f.min_x() + 8.0).min(f.max_x() - pw - 8.0);
    // An odd-sized selection or pill centres on a half point; at 1x the bar would straddle pixels.
    origin = Point::new(origin.x.round(), origin.y.round());
    Some((display, Rect::new(origin.x, origin.y, pw, ph)))
}

/// What a person typed into a size field (Swift `Readout.parse`): digits of any script count, so
/// a field shown in Arabic-Indic digits reads back.
pub fn parse(text: &str) -> Option<f64> {
    let ascii: String = text
        .trim_matches(|c: char| c == ' ' || c == '\t')
        .chars()
        .map(|c| if c.is_ascii() { c } else { digit_value(c).map_or(c, |d| char::from(b'0' + d)) })
        .collect();
    if ascii.is_empty() {
        return None;
    }
    ascii.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The value of a decimal digit in any script (Unicode `Nd`), as `Character.wholeNumberValue`.
fn digit_value(c: char) -> Option<u8> {
    // Every Nd block starts at a code point whose last digit is 0 and runs ten long.
    const ZEROS: &[u32] = &[
        0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66, 0x0DE6, 0x0E50, 0x0ED0, 0x0F20,
        0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0,
        0xA9F0, 0xAA50, 0xABF0, 0xFF10,
    ];
    let u = c as u32;
    ZEROS.iter().find(|&&z| u >= z && u < z + 10).map(|z| (u - z) as u8)
}

/// Which size field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Width,
    Height,
}

impl Pane {
    /// The size fields show the selection's size, except a field being typed in (Swift
    /// `update(_:)`); without a selection they are empty.
    pub fn sync_fields(&mut self) {
        let size = {
            let guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().and_then(|s| match &s.machine().state {
                OverlayState::Adjusting(sel, _) => Some((sel.rect.width(), sel.rect.height())),
                _ => None,
            })
        };
        let (w, h) = match size {
            Some((w, h)) => (readout_number(w.round() as i64), readout_number(h.round() as i64)),
            None => (String::new(), String::new()),
        };
        if !self.width_edit.focused && self.width_edit.text != w {
            self.width_edit = TextEdit::new(w);
        }
        if !self.height_edit.focused && self.height_edit.text != h {
            self.height_edit = TextEdit::new(h);
        }
    }

    /// The field's number goes to the machine (Swift `widthChanged` / `heightChanged`).
    pub fn commit_field(&mut self, field: Field) {
        let typed = parse(match field {
            Field::Width => &self.width_edit.text,
            Field::Height => &self.height_edit.text,
        });
        let Some(value) = typed else {
            self.sync_fields();
            return;
        };
        let action = match field {
            Field::Width => ToolbarAction::Size { width: Some(value), height: None },
            Field::Height => ToolbarAction::Size { width: None, height: Some(value) },
        };
        self.send(Input::Toolbar(action));
    }
}

fn divider(t: Theme) -> El {
    row().h(ROW as f32).px(space::S8).center_y().child(Separator::vertical().build(t).h(size::CONTROL - space::S8))
}

fn size_field(p: &Pane, t: Theme, field: Field, enabled: bool) -> El {
    let (edit, placeholder, key) = match field {
        Field::Width => (&p.width_edit, tr("W"), "capture.toolbar.width"),
        Field::Height => (&p.height_edit, tr("H"), "capture.toolbar.height"),
    };
    let role = if enabled { Role::TextPrimary } else { Role::TextDisabled };
    let mut input = text_input(edit, type_::READOUT)
        .key(key)
        .single_line()
        .placeholder(placeholder.clone(), t.c(if enabled { Role::TextSecondary } else { Role::TextDisabled }))
        .color(t.c(role))
        .align(rune::Align::Center)
        .w_full()
        .label(placeholder);
    input = if enabled {
        input
            .on_edit(move |p: &mut Pane| match field {
                Field::Width => &mut p.width_edit,
                Field::Height => &mut p.height_edit,
            })
            .on_submit(move |p: &mut Pane, tx: &mut Tx| {
                tx.instant();
                tx.blur();
                p.commit_field(field);
            })
            .on_focus_change(move |p: &mut Pane, focused, tx: &mut Tx| {
                // Leaving the field commits it, as `sendsActionOnEndEditing` does.
                if !focused {
                    tx.instant();
                    p.commit_field(field);
                }
            })
    } else {
        input.disabled(true)
    };
    row()
        .w(FIELD as f32)
        .h(size::CONTROL)
        .center_y()
        .radius(cornermark_design::radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .child(input)
}

/// The pill at `local` (`[x, y, w, h]` in the pane's points, y down).
pub fn view(p: &Pane, m: &SelectionMachine, local: [f64; 4], t: Theme, cx: &Cx<Pane>) -> El {
    let selected = if matches!(m.state, OverlayState::WindowHover(_)) {
        ToolbarMode::Window
    } else {
        match m.config.intent {
            Intent::Area => ToolbarMode::Area,
            Intent::Scrolling => ToolbarMode::Scrolling,
            Intent::Timer => ToolbarMode::Timer,
            Intent::Record => ToolbarMode::Record,
        }
    };
    let has_rect = matches!(m.state, OverlayState::Adjusting(..));
    let mut bar = row().h(ROW as f32).items_center();
    for (i, (mode, symbol, label)) in modes().into_iter().enumerate() {
        if i > 0 {
            bar = bar.child(el().w(space::S4));
        }
        bar = bar.child(
            IconButton::new(symbol, label)
                .size(ComponentSize::Large)
                .selected(mode == selected)
                .build(t)
                .key(format!("capture.toolbar.mode.{mode:?}").to_lowercase())
                .on_press(move |p: &mut Pane, tx: &mut Tx| {
                    tx.instant();
                    p.send(Input::Toolbar(ToolbarAction::Mode(mode)));
                }),
        );
    }
    bar = bar.child(divider(t));
    let items: Vec<SelectItem> = AspectLock::PRESETS.iter().map(|l| SelectItem::new(aspect_title(*l))).collect();
    let picked = AspectLock::PRESETS.iter().position(|l| *l == m.config.aspect).unwrap_or(0);
    bar = bar.child(
        Select::new("capture.toolbar.aspect", tr("Aspect ratio"), items, picked)
            .width(ASPECT as f32)
            .state(&p.aspect_menu)
            .place_in(cx)
            .build(
                t,
                |p: &mut Pane| &mut p.aspect_menu,
                |p: &mut Pane, i, tx: &mut Tx| {
                    tx.instant();
                    if let Some(lock) = AspectLock::PRESETS.get(i) {
                        p.send(Input::Toolbar(ToolbarAction::Aspect(*lock)));
                    }
                },
            ),
    );
    bar = bar.child(divider(t));
    bar = bar
        .child(size_field(p, t, Field::Width, has_rect))
        .child(row().w(TIMES as f32).justify_center().child(text("×").font(type_::CAPTION).color(t.c(Role::TextSecondary))))
        .child(size_field(p, t, Field::Height, has_rect));
    bar = bar.child(divider(t));
    let capture =
        Button::new(tr_ctx("Capture", "button")).variant(ButtonVariant::Primary).size(ComponentSize::Large).disabled(!has_rect).build(t);
    bar = bar.child(capture.w(capture_width() as f32).key("capture.toolbar.capture").on_press(|p: &mut Pane, tx: &mut Tx| {
        tx.instant();
        p.send(Input::Toolbar(ToolbarAction::Capture));
    }));
    Surface::new(SurfaceStyle::Hud)
        .build(t)
        .key("capture.toolbar")
        .size(local[2] as f32, local[3] as f32)
        .pin(Some(local[0] as f32), Some(local[1] as f32), None, None)
        .padding(PAD as f32)
        // The bar's ground takes the pointer, so pressing it never starts a selection under it.
        .on_drag(|_: &mut Pane, _, tx: &mut Tx| tx.instant())
        .child(bar)
}
