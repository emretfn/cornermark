//! The Quick Access cards without windows (Swift `QuickAccess.swift`): what a card offers, where
//! the stack of cards sits, how a card lays out its buttons, and the stack's lifecycle on an
//! injected clock (countdown, hover and drag pauses, hide all, restore the last closed card).

use cornermark_capture::Bitmap;
use cornermark_core::geometry::{Rect, Size};
use cornermark_design::{size, space, text as type_};
use cornermark_l10n::tr;

use crate::settings::{ScreenCorner, Size3};

/// Where a card is in its life (Swift `CardState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardState {
    Visible,
    Hovering,
    Dragging,
    Closing,
}

/// A recording's format, for the cards recordings get (R-tickets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingFormat {
    Video,
    Project,
    Gif,
}

/// A card button (Swift `CardAction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CardAction {
    Copy,
    Save,
    Annotate,
    Pin,
    Ocr,
    Play,
    Edit,
    MakeGif,
    Reveal,
    Close,
}

impl CardAction {
    pub const ALL: [CardAction; 10] = [
        CardAction::Copy,
        CardAction::Save,
        CardAction::Annotate,
        CardAction::Pin,
        CardAction::Ocr,
        CardAction::Play,
        CardAction::Edit,
        CardAction::MakeGif,
        CardAction::Reveal,
        CardAction::Close,
    ];

    /// The two small buttons in the picture's top corners. The rest sit in one centred row.
    pub fn is_corner(self) -> bool {
        matches!(self, CardAction::Close | CardAction::Pin)
    }

    /// What a card offers, in row order, for a picture (`None`) or a recording's format (Swift
    /// `CardAction.offered`). An unsaved export offers Save and Play.
    pub fn offered(recording: Option<RecordingFormat>, export: bool) -> &'static [CardAction] {
        use CardAction::*;
        if export {
            return &[Copy, Save, Play, Close];
        }
        match recording {
            None => &[Copy, Save, Annotate, Ocr, Pin, Close],
            Some(RecordingFormat::Video) => &[Copy, Play, MakeGif, Reveal, Close],
            Some(RecordingFormat::Project) => &[Copy, Edit, Reveal, Close],
            Some(RecordingFormat::Gif) => &[Copy, Play, Reveal, Close],
        }
    }

    /// The Swift case name (`makeGif`): the golden fixtures and the element keys use it.
    pub const fn name(self) -> &'static str {
        match self {
            CardAction::Copy => "copy",
            CardAction::Save => "save",
            CardAction::Annotate => "annotate",
            CardAction::Pin => "pin",
            CardAction::Ocr => "ocr",
            CardAction::Play => "play",
            CardAction::Edit => "edit",
            CardAction::MakeGif => "makeGif",
            CardAction::Reveal => "reveal",
            CardAction::Close => "close",
        }
    }

    /// The button's element key, `card.copy` (Swift's accessibility identifier).
    pub fn key(self) -> String {
        format!("card.{}", self.name())
    }

    /// The icon's name in the design system's set.
    pub const fn symbol(self) -> &'static str {
        match self {
            CardAction::Copy => "doc.on.doc",
            CardAction::Save => "square.and.arrow.down",
            CardAction::Annotate => "pencil.tip.crop.circle",
            CardAction::Pin => "pin",
            CardAction::Ocr => "text.viewfinder",
            CardAction::Play => "play.fill",
            CardAction::Edit => "slider.horizontal.3",
            CardAction::MakeGif => "photo.stack",
            CardAction::Reveal => "folder",
            CardAction::Close => "xmark",
        }
    }

    /// The tooltip and spoken name, in the current language.
    pub fn title(self) -> String {
        match self {
            CardAction::Copy => tr("Copy"),
            CardAction::Save => tr("Save"),
            CardAction::Annotate => tr("Annotate"),
            CardAction::Pin => tr("Pin to Screen"),
            CardAction::Ocr => tr("Copy Text (OCR)"),
            CardAction::Play => tr("Play"),
            CardAction::Edit => tr("Edit"),
            CardAction::MakeGif => tr("Convert to GIF"),
            CardAction::Reveal if crate::actions::KeyLabels::windows_wording() => tr("Show in Explorer"),
            CardAction::Reveal => tr("Reveal in Finder"),
            CardAction::Close => tr("Close"),
        }
    }
}

/// Where cards stack (Swift `QuickAccessLayout`).
pub mod layout {
    use super::*;

    /// From the visible frame's edges.
    pub const MARGIN: f64 = 16.0;
    /// Between stacked cards.
    pub const SPACING: f64 = 10.0;

    /// A card's width at each size setting (Swift `OverlaySize.cardWidth`).
    pub const fn card_width(size: Size3) -> f64 {
        match size {
            Size3::Small => 160.0,
            Size3::Medium => 220.0,
            Size3::Large => 300.0,
        }
    }

    pub fn card_size(width: f64) -> Size {
        Size::new(width, (width * 0.68).round())
    }

    fn is_right(corner: ScreenCorner) -> bool {
        matches!(corner, ScreenCorner::BottomRight | ScreenCorner::TopRight)
    }

    fn is_bottom(corner: ScreenCorner) -> bool {
        matches!(corner, ScreenCorner::BottomRight | ScreenCorner::BottomLeft)
    }

    /// +1 when the corner's screen edge is on the right, -1 on the left: the way a swipe dismisses.
    pub fn toward_edge(corner: ScreenCorner) -> f64 {
        if is_right(corner) { 1.0 } else { -1.0 }
    }

    /// Where a closing card is, `progress` (0 to 1) through its exit (Swift `dismiss`): moved
    /// toward its screen edge by its width and [`MARGIN`], on the ease-out curve. `rect` is
    /// `[x, y, width, height]`; only x moves.
    pub fn slid_out(rect: [f64; 4], corner: ScreenCorner, progress: f64) -> [f64; 4] {
        let [x1, y1, x2, y2] = cornermark_design::motion::EASE_OUT;
        let eased = f64::from(rune::CubicBezier::new(x1, y1, x2, y2).eval(progress.clamp(0.0, 1.0) as f32));
        let travel = toward_edge(corner) * (rect[2] + MARGIN);
        [rect[0] + travel * eased, rect[1], rect[2], rect[3]]
    }

    /// The frames of `count` cards in `bounds` (AppKit points, y up). Index 0 sits in the
    /// corner; later cards stack away from it.
    pub fn frames(count: usize, card: Size, corner: ScreenCorner, bounds: &Rect) -> Vec<Rect> {
        (0..count)
            .map(|i| {
                let x = if is_right(corner) { bounds.max_x() - MARGIN - card.width } else { bounds.min_x() + MARGIN };
                let step = i as f64 * (card.height + SPACING);
                let y = if is_bottom(corner) { bounds.min_y() + MARGIN + step } else { bounds.max_y() - MARGIN - card.height - step };
                Rect::new(x, y, card.width, card.height)
            })
            .collect()
    }

    /// Whether `inner` lies wholly inside `outer` (CoreGraphics `CGRect.contains(_: CGRect)`).
    pub fn contains(outer: &Rect, inner: &Rect) -> bool {
        inner.min_x() >= outer.min_x() && inner.max_x() <= outer.max_x() && inner.min_y() >= outer.min_y() && inner.max_y() <= outer.max_y()
    }
}

/// How big the card's buttons are at each card width (Swift `CardButtonMetrics`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonMetrics {
    pub corner: f64,
    pub corner_glyph: f64,
    pub action: f64,
    pub action_glyph: f64,
}

impl ButtonMetrics {
    pub fn for_card(width: f64) -> ButtonMetrics {
        let m = |corner: f32, corner_glyph: f32, action: f32, action_glyph: f32| ButtonMetrics {
            corner: f64::from(corner),
            corner_glyph: f64::from(corner_glyph),
            action: f64::from(action),
            action_glyph: f64::from(action_glyph),
        };
        if width < 190.0 {
            m(size::CONTROL_SMALL, size::ICON_SMALL, size::CONTROL, size::ICON)
        } else if width < 260.0 {
            m(size::CONTROL, size::ICON, size::CONTROL_LARGE, size::ICON_LARGE)
        } else {
            m(size::CONTROL_LARGE, size::ICON_LARGE, size::CONTROL_XLARGE, size::ICON_XLARGE)
        }
    }
}

/// A card's parts, `[x, y, w, h]` in points from its top-left, y down (Swift
/// `QuickAccessCardView.layout`, a flipped view).
#[derive(Clone, Debug, PartialEq)]
pub struct CardLayout {
    /// The well the picture sits in.
    pub image_area: [f64; 4],
    /// The readout line under it.
    pub info_line: [f64; 4],
    /// Each button's frame and glyph size, in `actions` order.
    pub buttons: Vec<(CardAction, [f64; 4], f64)>,
}

/// Room under the picture for the readout: gap, one line, bottom padding.
pub fn footer_height() -> f64 {
    f64::from(space::S6 + type_::READOUT.line_height + space::S8)
}

impl CardLayout {
    /// Lays out a card of `size` offering `actions`; right to left mirrors the corner buttons
    /// and the readout line, as Swift's `mirrored` does. The centred row keeps its order.
    pub fn new(size: Size, actions: &[CardAction], rtl: bool) -> CardLayout {
        let (w, h) = (size.width, size.height);
        let mirror = |r: [f64; 4]| if rtl { [w - r[0] - r[2], r[1], r[2], r[3]] } else { r };
        let pad8 = f64::from(space::S8);
        let area = [pad8, pad8, w - 2.0 * pad8, h - pad8 - footer_height()];
        let (min_x, min_y, max_x, max_y) = (area[0], area[1], area[0] + area[2], area[1] + area[3]);
        let (mid_x, mid_y) = (min_x + area[2] / 2.0, min_y + area[3] / 2.0);
        let s12 = f64::from(space::S12);
        let info_line = mirror([s12, max_y + f64::from(space::S6), w - 2.0 * s12, f64::from(type_::READOUT.line_height)]);

        let pad = f64::from(space::S6);
        let m = ButtonMetrics::for_card(w);
        let corner = m.corner;
        let mut buttons = Vec::new();
        let middle: Vec<CardAction> = actions.iter().copied().filter(|a| !a.is_corner()).collect();
        let d = m.action;
        let gap = f64::from(space::S8);
        let total = middle.len() as f64 * d + (middle.len() as f64 - 1.0) * gap;
        let mut x = mid_x - total / 2.0;
        // Centred unless a wide, short picture would make the row hit the corner buttons; then
        // only as low as it takes.
        let mut y = mid_y - d / 2.0;
        if x < min_x + pad + corner {
            y = (y.max(min_y + pad + corner + f64::from(space::S2))).min(max_y - d);
        }
        for &a in actions {
            match a {
                CardAction::Close => buttons.push((a, mirror([min_x + pad, min_y + pad, corner, corner]), m.corner_glyph)),
                CardAction::Pin => buttons.push((a, mirror([max_x - pad - corner, min_y + pad, corner, corner]), m.corner_glyph)),
                _ => {}
            }
        }
        for a in middle {
            buttons.push((a, [x, y, d, d], m.action_glyph));
            x += d + gap;
        }
        // In the order the card offers them.
        buttons.sort_by_key(|(a, _, _)| actions.iter().position(|b| b == a));
        CardLayout { image_area: area, info_line, buttons }
    }

    pub fn button(&self, action: CardAction) -> Option<[f64; 4]> {
        self.buttons.iter().find(|(a, _, _)| *a == action).map(|(_, f, _)| *f)
    }
}

/// `picture` fitted inside `area`, centred (Swift `thumbnailRect`, `ImageWell`).
pub fn fit(picture: (u32, u32), area: [f64; 4]) -> [f64; 4] {
    let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
    let scale = (area[2] / pw).min(area[3] / ph);
    let (w, h) = (pw * scale, ph * scale);
    [area[0] + (area[2] - w) / 2.0, area[1] + (area[3] - h) / 2.0, w, h]
}

/// The thumbnail's pixel size: at most `max_pixel` on the long side, proportions kept, never
/// larger than the picture (Swift `Thumbnailer.make`).
pub fn thumbnail_size(width: u32, height: u32, max_pixel: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= max_pixel {
        return (width, height);
    }
    let scale = f64::from(max_pixel) / f64::from(long);
    let side = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// The thumbnail a card draws: [`thumbnail_size`], resampled with a triangle filter (Swift draws
/// with CoreGraphics' "high" interpolation; the pixels differ slightly, the size does not).
pub fn thumbnail(image: &Bitmap, max_pixel: u32) -> Bitmap {
    let (w, h) = thumbnail_size(image.width(), image.height(), max_pixel);
    if (w, h) == (image.width(), image.height()) {
        return image.clone();
    }
    let Some(source) = image::RgbaImage::from_raw(image.width(), image.height(), image.rgba().to_vec()) else { return image.clone() };
    let small = image::imageops::resize(&source, w, h, image::imageops::FilterType::Triangle);
    Bitmap::new(w, h, small.into_raw())
}

/// The longest side of a card's thumbnail, in pixels.
pub const THUMBNAIL_PIXELS: u32 = 640;

/// How many closed cards Restore Last Overlay can bring back.
pub const RECENT_LIMIT: usize = 10;

/// One card (Swift `QuickAccessCard`, for a picture).
#[derive(Clone, Debug)]
pub struct Card {
    pub id: u64,
    pub image: Bitmap,
    pub thumbnail: Bitmap,
    /// Pixels per point of the picture.
    pub point_scale: f64,
    /// When the capture was taken (local time), for the dragged file's name.
    pub created: [i32; 6],
    pub state: CardState,
    /// Seconds left before the card closes by itself; `None` keeps it until dismissed.
    pub remaining: Option<f64>,
    /// A recording's card: its file, whose first frame is the picture (R2).
    pub recording: Option<crate::capture::output::DeliveredRecording>,
    /// The capture's history entry (Swift's card holds its `record`): Annotate opens it, so the
    /// edit reaches History.
    pub stored: Option<crate::capture::output::StoredCapture>,
}

impl Card {
    pub fn actions(&self) -> &'static [CardAction] {
        CardAction::offered(self.recording.as_ref().map(|r| r.format), false)
    }
}

/// The ordered stack of cards (Swift `QuickAccessManager` without its windows). Times are
/// seconds on any steady clock.
#[derive(Debug, Default)]
pub struct Stack {
    cards: Vec<Card>,
    recently_closed: Vec<Card>,
    hidden: bool,
    last_tick: f64,
    next_id: u64,
}

impl Stack {
    /// Newest first: index 0 sits in the corner.
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    pub fn card(&self, id: u64) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn recently_closed(&self) -> &[Card] {
        &self.recently_closed
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Puts a card for a new capture in the corner and shows hidden cards again. Returns its id.
    pub fn add(&mut self, image: Bitmap, thumbnail: Bitmap, point_scale: f64, created: [i32; 6], auto_close: Option<f64>, now: f64) -> u64 {
        if self.cards.is_empty() {
            self.last_tick = now;
        }
        self.next_id += 1;
        let card = Card {
            id: self.next_id,
            image,
            thumbnail,
            point_scale,
            created,
            state: CardState::Visible,
            remaining: auto_close,
            recording: None,
            stored: None,
        };
        self.set_hidden(false, now);
        self.cards.insert(0, card);
        self.next_id
    }

    /// Makes card `id` a recording's card: it offers the recording's actions.
    pub fn attach_recording(&mut self, id: u64, recording: crate::capture::output::DeliveredRecording) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.id == id) {
            card.recording = Some(recording);
        }
    }

    pub fn attach_stored(&mut self, id: u64, stored: crate::capture::output::StoredCapture) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.id == id) {
            card.stored = Some(stored);
        }
    }

    /// Closes card `id`; it can be restored. False when it was not open.
    pub fn close(&mut self, id: u64) -> bool {
        let Some(i) = self.cards.iter().position(|c| c.id == id) else { return false };
        let mut card = self.cards.remove(i);
        card.state = CardState::Closing;
        self.recently_closed.push(card);
        if self.recently_closed.len() > RECENT_LIMIT {
            self.recently_closed.remove(0);
        }
        true
    }

    pub fn close_all(&mut self) -> Vec<u64> {
        let ids: Vec<u64> = self.cards.iter().map(|c| c.id).collect();
        for id in &ids {
            self.close(*id);
        }
        ids
    }

    /// Brings back the most recently closed card, unless it is already showing, with a fresh
    /// countdown. Returns its id.
    pub fn restore_last(&mut self, auto_close: Option<f64>, now: f64) -> Option<u64> {
        while let Some(mut card) = self.recently_closed.pop() {
            if card.state != CardState::Closing || self.card(card.id).is_some() {
                continue;
            }
            card.state = CardState::Visible;
            card.remaining = auto_close;
            if self.cards.is_empty() {
                self.last_tick = now;
            }
            self.set_hidden(false, now);
            let id = card.id;
            self.cards.insert(0, card);
            return Some(id);
        }
        None
    }

    /// Hides or shows every card. True when that changed.
    pub fn set_hidden(&mut self, hidden: bool, now: f64) -> bool {
        if hidden == self.hidden {
            return false;
        }
        self.hidden = hidden;
        if !hidden {
            self.last_tick = now;
        }
        true
    }

    pub fn toggle_hidden(&mut self, now: f64) {
        self.set_hidden(!self.hidden, now);
    }

    pub fn set_hovering(&mut self, id: u64, hovering: bool) {
        if let Some(c) = self.cards.iter_mut().find(|c| c.id == id)
            && matches!(c.state, CardState::Visible | CardState::Hovering)
        {
            c.state = if hovering { CardState::Hovering } else { CardState::Visible };
        }
    }

    pub fn begin_drag(&mut self, id: u64) {
        if let Some(c) = self.cards.iter_mut().find(|c| c.id == id)
            && c.state != CardState::Closing
        {
            c.state = CardState::Dragging;
        }
    }

    /// A card that landed somewhere closes; one dropped on nothing stays. True when it closed.
    pub fn end_drag(&mut self, id: u64, dropped: bool) -> bool {
        let Some(c) = self.cards.iter_mut().find(|c| c.id == id) else { return false };
        if c.state != CardState::Dragging {
            return false;
        }
        c.state = CardState::Visible;
        dropped && self.close(id)
    }

    /// Counts down idle cards: hovering, dragging and hidden cards pause. Closes and returns the
    /// cards whose time ran out.
    pub fn tick(&mut self, now: f64) -> Vec<u64> {
        let dt = (now - self.last_tick).max(0.0);
        self.last_tick = now;
        if self.hidden {
            return Vec::new();
        }
        let mut expired = Vec::new();
        for card in self.cards.iter_mut().filter(|c| c.state == CardState::Visible) {
            let Some(left) = card.remaining else { continue };
            card.remaining = Some(left - dt);
            if left - dt <= 0.0 {
                expired.push(card.id);
            }
        }
        for id in &expired {
            self.close(*id);
        }
        expired
    }

    /// The auto-close setting changed: every counting card starts over with the new delay.
    pub fn settings_changed(&mut self, auto_close: Option<f64>) {
        for card in self.cards.iter_mut().filter(|c| c.remaining.is_some()) {
            card.remaining = auto_close;
        }
    }
}

/// The fingers' horizontal travel from a scroll step's content travel `dx`: the same with natural
/// scrolling, the opposite without (Swift `isDirectionInvertedFromDevice ? dx : -dx` on
/// `scrollingDeltaX`, which already follows the setting).
pub fn finger_travel(dx: f64, natural: bool) -> f64 {
    if natural { dx } else { -dx }
}

/// A two-finger swipe on a card (Swift `QuickAccessCardView.swipe`): toward the screen edge it
/// slides the card along and fades it; letting go past 40% of the card's width dismisses it,
/// earlier it springs back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swipe {
    active: bool,
    offset: f64,
}

/// What a swipe step asks of the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SwipeStep {
    /// Not a swipe: mostly vertical, or nothing under way.
    Ignored,
    /// Draw the card `dx` points from its place (signed, toward the edge) at `alpha`.
    Moved {
        dx: f64,
        alpha: f64,
    },
    /// Put it back.
    SpringBack,
    Dismiss,
}

impl Swipe {
    /// One scroll step: `dx`/`dy` the fingers' travel, `toward` +1 for a right-hand corner, -1
    /// for a left-hand one, `width` the card's width.
    pub fn step(&mut self, dx: f64, dy: f64, ended: bool, width: f64, toward: f64) -> SwipeStep {
        if !self.active {
            if dx.abs() <= dy.abs() {
                return SwipeStep::Ignored;
            }
            self.active = true;
        }
        self.offset = (self.offset + dx * toward).max(0.0);
        if !ended {
            return SwipeStep::Moved { dx: self.offset * toward, alpha: (1.0 - self.offset / (width * 1.4)).max(0.2) };
        }
        let offset = self.offset;
        *self = Swipe::default();
        if offset > width * 0.4 { SwipeStep::Dismiss } else { SwipeStep::SpringBack }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}
