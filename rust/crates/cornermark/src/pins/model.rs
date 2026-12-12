//! A pin's windowless logic (Swift `PinController`): where it opens, how zoom, Actual Size, the
//! arrow keys and an edge drag move or resize it, how opacity clamps, and what the panel and the
//! pin's menu call things. Frames are in the display's points from its bottom-left, y up, as
//! Swift's window frames are (checked against `fixtures/golden/pins`).

use cornermark_core::geometry::{Rect, Size};
use cornermark_l10n::{Arg, tr, tr_args};
use rune::{PopupItem, PopupMenu};

/// The narrowest a pin gets.
pub const MIN_WIDTH: f64 = 48.0;
/// How far an arrow key moves a pin, and with Shift.
pub const NUDGE: f64 = 1.0;
pub const NUDGE_SHIFT: f64 = 10.0;
/// What one unit of scroll zooms by (the exponent) or adds to the opacity: a trackpad's point
/// and a wheel's line (Swift `scrollWheel`).
pub const SCROLL_PRECISE: f64 = 0.004;
pub const SCROLL_LINE: f64 = 0.03;
/// The opacity menu's steps, in percent.
pub const OPACITIES: [u32; 4] = [100, 75, 50, 25];

/// An arrow key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Where a pin sits and how big it may get.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// The window's frame: the display's points, y up.
    pub frame: Rect,
    /// The picture's width over its height.
    pub aspect: f64,
    /// The width it opened at: Actual Size returns to it; zoom stops at 4 times it.
    pub base_width: f64,
}

/// Swift's `CGFloat.rounded()`: halves away from zero.
fn round(v: f64) -> f64 {
    v.round()
}

/// `CGRect.integral`: the smallest rect on whole points that holds `r`.
fn integral(r: Rect) -> Rect {
    let (x0, y0) = (r.min_x().floor(), r.min_y().floor());
    let (x1, y1) = (r.max_x().ceil(), r.max_y().ceil());
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

impl Geometry {
    /// A picture of `pixels` captured at `point_scale` opens at its point size, shrunk to 80% of
    /// `screen` (the visible frame) if larger, centered on it.
    pub fn open(pixels: (u32, u32), point_scale: f64, screen: &Rect) -> Geometry {
        let (pw, ph) = (f64::from(pixels.0.max(1)), f64::from(pixels.1.max(1)));
        let aspect = pw / ph;
        let scale = point_scale.max(1.0);
        let (w, h) = (pw / scale, ph / scale);
        let fit = 1f64.min(screen.width() * 0.8 / w).min(screen.height() * 0.8 / h);
        let w = MIN_WIDTH.max(round(w * fit));
        let h = round(w / aspect);
        // A fractional origin would make AppKit snap the frame outward.
        let frame = Rect::new(round(screen.mid_x() - w / 2.0), round(screen.mid_y() - h / 2.0), w, h);
        Geometry { frame, aspect, base_width: w }
    }

    /// Scales about the center, between [`MIN_WIDTH`] and 4 times the opening width. A factor
    /// that is not a positive number does nothing.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.set_width(self.frame.width() * factor);
        }
    }

    pub fn set_width(&mut self, requested: f64) {
        let f = self.frame;
        let w = requested.max(MIN_WIDTH).min(self.base_width * 4.0);
        let h = w / self.aspect;
        self.frame = integral(Rect::new(f.mid_x() - w / 2.0, f.mid_y() - h / 2.0, w, h));
    }

    /// Actual Size: the opening width again.
    pub fn reset_size(&mut self) {
        self.set_width(self.base_width);
    }

    /// An arrow key moves the pin 1 point, with Shift 10.
    pub fn nudge(&mut self, arrow: Arrow, shift: bool) {
        let step = if shift { NUDGE_SHIFT } else { NUDGE };
        let (dx, dy) = match arrow {
            Arrow::Left => (-step, 0.0),
            Arrow::Right => (step, 0.0),
            Arrow::Down => (0.0, -step),
            Arrow::Up => (0.0, step),
        };
        self.move_by(dx, dy);
    }

    /// Moves the pin by points, y up.
    pub fn move_by(&mut self, dx: f64, dy: f64) {
        self.frame = self.frame.offset_by(dx, dy);
    }

    /// The size an edge drag that proposes `proposed` gets: the side that moved more leads, the
    /// other follows the picture's aspect, never narrower than [`MIN_WIDTH`] (Swift
    /// `windowWillResize`).
    pub fn will_resize(&self, proposed: Size) -> Size {
        let current = self.frame.size;
        let width_driven = (proposed.width - current.width).abs() >= (proposed.height - current.height).abs();
        let w = if width_driven { proposed.width } else { proposed.height * self.aspect };
        let w = w.max(MIN_WIDTH);
        Size::new(w, w / self.aspect)
    }

    /// Resizes from an edge or corner: `sx`/`sy` say which sides follow the pointer (-1 left or
    /// bottom, 1 right or top, 0 neither), `start` is the frame when the drag began and `dx`/`dy`
    /// the pointer's travel since, y up. The opposite side stays put; on an axis no side
    /// follows, the left and the top stay put.
    pub fn resize_from(&mut self, start: Rect, sx: i8, sy: i8, dx: f64, dy: f64) {
        let proposed = Size::new(start.width() + f64::from(sx) * dx, start.height() + f64::from(sy) * dy);
        let size = self.will_resize(proposed);
        let x = if sx < 0 { start.max_x() - size.width } else { start.min_x() };
        let y = if sy < 0 {
            start.max_y() - size.height
        } else if sy > 0 {
            start.min_y()
        } else {
            start.max_y() - size.height
        };
        self.frame = Rect::new(x, y, size.width, size.height);
    }
}

/// The opacity a pin takes when asked for `value`: never below 10%, never above 100%.
pub fn opacity(value: f64) -> f64 {
    value.clamp(0.1, 1.0)
}

/// The panel's row for pin `number` (from 1) of `pixels`: "Pin 1 – 400 × 300".
pub fn title(number: usize, pixels: (u32, u32)) -> String {
    let size = crate::capture::overlay::readout_size(f64::from(pixels.0), f64::from(pixels.1));
    tr_args("Pin {number} \u{2013} {size}", &[("number", Arg::Int(number as i64)), ("size", size.into())])
}

/// What assistive technology calls a pin's window.
pub fn window_title() -> String {
    tr("Pinned screenshot")
}

/// `pct` percent as the language writes it (Swift `.percent` in the language's locale): "50%",
/// "50 %", "%50", "٥٠٪".
pub fn percent(pct: u32) -> String {
    use cornermark_l10n::Language as L;
    let number = crate::capture::overlay::readout_number(i64::from(pct));
    match cornermark_l10n::language() {
        L::Tr => format!("%{number}"),
        L::Ar => format!("{number}\u{066A}\u{061C}"),
        L::Fa => format!("{number}\u{066A}"),
        L::Ca | L::Cs | L::Da | L::De | L::Es | L::Fi | L::Fr | L::Hr | L::Nb | L::Ro | L::Ru | L::Sk | L::Sv => format!("{number} %"),
        _ => format!("{number}%"),
    }
}

/// The ids of the pin menu's items.
pub mod item {
    pub const COPY: &str = "copy";
    pub const ACTUAL_SIZE: &str = "size.actual";
    pub const ZOOM_IN: &str = "size.in";
    pub const ZOOM_OUT: &str = "size.out";
    pub const LOCK: &str = "lock";
    pub const CLOSE: &str = "close";
    /// `opacity.<percent>`.
    pub const OPACITY: &str = "opacity.";
}

/// The pin's right-click menu at `opacity` (Swift `makeMenu`): Copy, Opacity ▸, Size ▸, Lock
/// Mode, Close. The step the pin is at is checked.
pub fn menu(opacity: f64) -> PopupMenu {
    let mut steps = PopupMenu::new();
    for pct in OPACITIES {
        let value = f64::from(pct) / 100.0;
        steps = steps.item(PopupItem::new(format!("{}{pct}", item::OPACITY), percent(pct)).checked((opacity - value).abs() < 0.01));
    }
    let size = PopupMenu::new()
        .item(PopupItem::new(item::ACTUAL_SIZE, tr("Actual Size")))
        .item(PopupItem::new(item::ZOOM_IN, tr("Zoom In")))
        .item(PopupItem::new(item::ZOOM_OUT, tr("Zoom Out")));
    PopupMenu::new()
        .item(PopupItem::new(item::COPY, tr("Copy")))
        .submenu(tr("Opacity"), steps)
        .submenu(tr("Size"), size)
        .separator()
        .item(PopupItem::new(item::LOCK, tr("Lock Mode (click-through)")))
        .item(PopupItem::new(item::CLOSE, tr("Close")))
}

/// What a menu item asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuChoice {
    Copy,
    Opacity(f64),
    ActualSize,
    /// Zoom by this factor (Zoom In 1.25, Zoom Out 0.8).
    Zoom(f64),
    Lock,
    Close,
}

impl MenuChoice {
    pub fn from_id(id: &str) -> Option<MenuChoice> {
        Some(match id {
            item::COPY => MenuChoice::Copy,
            item::ACTUAL_SIZE => MenuChoice::ActualSize,
            item::ZOOM_IN => MenuChoice::Zoom(1.25),
            item::ZOOM_OUT => MenuChoice::Zoom(0.8),
            item::LOCK => MenuChoice::Lock,
            item::CLOSE => MenuChoice::Close,
            other => {
                let pct: u32 = other.strip_prefix(item::OPACITY)?.parse().ok()?;
                MenuChoice::Opacity(f64::from(pct) / 100.0)
            }
        })
    }
}

/// The zoom factor or opacity change one scroll step makes (Swift `scrollWheel`): `units` are
/// a trackpad's points (`precise`) or a wheel's lines, positive moving content down.
pub fn scroll_amount(units: f64, precise: bool) -> f64 {
    units * if precise { SCROLL_PRECISE } else { SCROLL_LINE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_their_choices() {
        assert_eq!(MenuChoice::from_id("opacity.25"), Some(MenuChoice::Opacity(0.25)));
        assert_eq!(MenuChoice::from_id("size.in"), Some(MenuChoice::Zoom(1.25)));
        assert_eq!(MenuChoice::from_id("size.out"), Some(MenuChoice::Zoom(0.8)));
        assert_eq!(MenuChoice::from_id("lock"), Some(MenuChoice::Lock));
        assert_eq!(MenuChoice::from_id("opacity.x"), None);
        assert_eq!(MenuChoice::from_id("nothing"), None);
    }

    #[test]
    fn an_edge_drag_keeps_the_opposite_side_and_the_aspect() {
        let start = Rect::new(100.0, 100.0, 400.0, 300.0);
        let mut g = Geometry { frame: start, aspect: 4.0 / 3.0, base_width: 400.0 };
        // The right edge 100pt out: width leads, the left and the top stay.
        g.resize_from(start, 1, 0, 100.0, 0.0);
        assert_eq!(g.frame, Rect::new(100.0, 25.0, 500.0, 375.0));
        // The bottom-left corner dragged out and down: the right and the top stay.
        g.frame = start;
        g.resize_from(start, -1, -1, -40.0, -30.0);
        assert_eq!(g.frame, Rect::new(60.0, 70.0, 440.0, 330.0));
        // Pulled to nothing: the minimum width.
        g.frame = start;
        g.resize_from(start, 1, 1, -1000.0, -1000.0);
        assert_eq!(g.frame.size, Size::new(48.0, 36.0));
    }

    #[test]
    fn scroll_units_are_swift_s() {
        assert_eq!(scroll_amount(10.0, true), 0.04);
        assert!((scroll_amount(2.0, false) - 0.06).abs() < 1e-12);
    }
}
