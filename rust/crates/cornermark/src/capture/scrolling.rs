//! Scrolling capture (C5; Swift `ScrollCapture`, `ScrollFramePanel`, `ScrollHUDPanel`).
//!
//! The overlay opens as for an area, with the machine's intent set to scrolling. Releasing the
//! drag puts the machine in `ScrollingCapture`: the panes go, a click-through border marks the
//! area, and a HUD card beside it shows the page height, a hint and a preview, with Done and
//! Cancel. Every [`POLL_INTERVAL`] the area's display is pictured afresh off the UI thread and
//! stitched ([`cornermark_capture::scroll`]); the person scrolls the view under the area
//! themselves, nothing here scrolls anything. Done (or Return, or the page reaching
//! [`cornermark_capture::scroll::LINE_LIMIT`]) delivers the page like any capture.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use cornermark_capture::scroll::{POLL_INTERVAL, Polled, ScrollCapture};
use cornermark_capture::{Bitmap, CaptureFailure};
use cornermark_core::document::CaptureKind;
use cornermark_core::geometry::Rect;
use cornermark_core::selection::{
    DisplayGeometry, Input, Key as MachineKey, Modifiers, OverlayState, ScrollArea, ScrollHint, ScrollProgress, ToolbarAction,
};
use cornermark_design::look::{ButtonVariant, SurfaceStyle};
use cornermark_design::{Button, Role, Surface, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{
    Cx, Direction, El, ImageFilter, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement,
    OverlaySpec, Pixels, Tx, col, el, row, text,
};

use super::overlay::{Listener, Notice, SharedSession};
use super::session::{CaptureOutput, Outcome};
use super::{Inner, SCREEN_SAVER_LEVEL, display_target};

/// The HUD's overlay name (headless scripts select it by this).
pub const HUD_NAME: &str = "capture-scroll-hud";
/// The border's overlay name.
pub const FRAME_NAME: &str = "capture-scroll-frame";

/// The card (Swift `ScrollHUDView.card`) and the shadow margin around it (`inset`).
const CARD: (f32, f32) = (340.0, 124.0);
const INSET: f32 = space::S32;
const HUD_SIZE: (f32, f32) = (CARD.0 + 2.0 * INSET, CARD.1 + 2.0 * INSET);
/// The preview well's width (Swift `divided(atDistance: 52)`).
const WELL_WIDTH: f32 = 52.0;
/// How far the border reaches outside the area (Swift `ScrollFramePanel` outset).
const FRAME_OUTSET: f64 = 4.0;

/// How a scrolling capture that ended with Done turns out (Swift `sessionEnded(.scrolled)`): the
/// page at the display's scale, or a failure when not one frame was stitched.
pub fn outcome(page: Option<(Bitmap, f64)>) -> Outcome {
    match page {
        Some((image, point_scale)) => Outcome::Captured(CaptureOutput { image, kind: CaptureKind::Scrolling, point_scale }),
        None => Outcome::Failed(CaptureFailure::Other("Nothing was captured".into())),
    }
}

/// The HUD card's state (Swift `ScrollHUDView`).
pub struct ScrollHud {
    pub progress: ScrollProgress,
    /// The page so far, shrunk into the well; kept between previews.
    pub preview: Option<Pixels>,
    /// The preview's size in pixels.
    pub preview_size: Option<(u32, u32)>,
    pub session: SharedSession,
    pub listener: Option<Listener>,
}

impl std::fmt::Debug for ScrollHud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollHud").field("progress", &self.progress).field("preview", &self.preview.is_some()).finish_non_exhaustive()
    }
}

impl ScrollHud {
    pub fn new(session: SharedSession, listener: Option<Listener>) -> ScrollHud {
        ScrollHud { progress: ScrollProgress::default(), preview: None, preview_size: None, session, listener }
    }

    /// Feeds `input` to the session (Swift `keyHost` / `host.send`) and tells the listener.
    pub fn send(&mut self, input: Input) {
        let finish = {
            let mut guard = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_mut() else { return };
            session.send(input)
        };
        if let (Some(listener), Some(finish)) = (&self.listener, finish) {
            listener(Notice::Finished(finish));
        }
    }

    /// Shows `page` in the well.
    pub fn set_preview(&mut self, page: &Bitmap) {
        self.preview = Some(Pixels::from_shared(page.width(), page.height(), page.shared()));
        self.preview_size = Some((page.width(), page.height()));
    }
}

/// The hint under the height (Swift `ScrollHUDView.apply`).
pub fn hint(progress: &ScrollProgress) -> String {
    if progress.hint == ScrollHint::ScrollSlower {
        tr("Scroll slower, or back up a little")
    } else if progress.lines == 0 {
        tr("Starting")
    } else {
        tr("Keep scrolling down")
    }
}

/// "1234 px" (Swift `ScrollHUDView.format`).
pub fn height(lines: i32) -> String {
    tr_args("{lines} px", &[("lines", i64::from(lines).into())])
}

/// The HUD's keys: Escape cancels, Return finishes (Swift: the HUD's key host is the session).
pub fn on_key(hud: &mut ScrollHud, event: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    let key = match event.key {
        Key::Escape => MachineKey::Escape,
        Key::Enter => MachineKey::Confirm,
        _ => return false,
    };
    hud.send(Input::KeyDown(key, Modifiers::NONE));
    true
}

/// The card: preview well first in reading order, then title, height, hint, and Cancel / Done
/// at the end. Mirrors in right-to-left languages; the preview never does.
pub fn hud_view(hud: &ScrollHud, cx: &mut Cx<ScrollHud>) -> El {
    let t = Theme::from_cx(cx).dark();
    let rtl = cornermark_l10n::is_right_to_left();
    let well_height = CARD.1 - 2.0 * space::S12;
    let mut well = el()
        .key("scroll.preview")
        .size(WELL_WIDTH, well_height)
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .dir(Direction::Ltr)
        .clip_rounded(radius::SM);
    if let (Some(preview), Some((w, h))) = (&hud.preview, hud.preview_size) {
        let (w, h) = (w as f32, h as f32);
        let k = ((WELL_WIDTH - 6.0) / w).min((well_height - 6.0) / h);
        let (pw, ph) = (w * k, h * k);
        well = well.child(
            el().size(pw, ph).pin(Some((WELL_WIDTH - pw) / 2.0), Some(3.0), None, None).pixels(preview).image_filter(ImageFilter::Linear),
        );
    }
    let warning = hud.progress.hint == ScrollHint::ScrollSlower;
    let hint_role = if warning { Role::WarningText } else { Role::TextSecondary };
    let mut hint_row = row().gap(space::S4).items_center().h(type_::CAPTION.line_height);
    if warning {
        // The warning never rides on colour alone: it keeps its own symbol and wording.
        hint_row = hint_row.child(glyph::glyph("exclamationmark.triangle", size::ICON_SMALL, t.c(Role::WarningText)).label(tr("Warning")));
    }
    hint_row = hint_row.child(text(hint(&hud.progress)).font(type_::CAPTION).color(t.c(hint_role)).truncate().key("scroll.hint"));
    let buttons = row()
        .gap(space::S8)
        .child(el().grow(1.0))
        .child(Button::new(tr("Cancel")).variant(ButtonVariant::Secondary).build(t).key("scroll.cancel").on_press(
            |h: &mut ScrollHud, tx: &mut Tx| {
                tx.instant();
                h.send(Input::KeyDown(MachineKey::Escape, Modifiers::NONE));
            },
        ))
        .child(Button::new(tr("Done")).variant(ButtonVariant::Primary).build(t).key("scroll.done").on_press(
            |h: &mut ScrollHud, tx: &mut Tx| {
                tx.instant();
                h.send(Input::Toolbar(ToolbarAction::Done));
            },
        ));
    let column = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(text(tr("Scrolling capture")).font(type_::CAPTION_STRONG).color(t.c(Role::TextSecondary)).truncate())
        .child(text(height(hud.progress.lines)).font(type_::READOUT_LARGE).color(t.c(Role::TextPrimary)).key("scroll.height").mt(space::S2))
        .child(hint_row.mt(space::S4))
        .child(el().grow(1.0))
        .child(buttons);
    let card = Surface::new(SurfaceStyle::Hud)
        .build(t)
        .key("scroll.hud")
        .hit()
        .size(CARD.0, CARD.1)
        .child(row().w_full().h_full().px(space::S12).py(space::S12).gap(space::S12).child(well).child(column));
    el().w_full()
        .h_full()
        .dir(if rtl { Direction::Rtl } else { Direction::Ltr })
        .motion(rune::Spring::NONE)
        .instant_changes()
        .child(card.pin(Some(INSET), Some(INSET), None, None))
}

/// The border's state: nothing, it only draws.
#[derive(Debug, Default)]
pub struct ScrollFrame;

/// A halo and an accent line just outside the area (Swift `ScrollFrameView`).
pub fn frame_view(_: &ScrollFrame, cx: &mut Cx<ScrollFrame>) -> El {
    let t = Theme::from_cx(cx).dark();
    el().key("scroll.frame")
        .w_full()
        .h_full()
        .radius(radius::XS + 1.5)
        .border(3.0, t.c(Role::SelectionHalo))
        .motion(rune::Spring::NONE)
        .child(el().pin(Some(1.0), Some(1.0), Some(1.0), Some(1.0)).radius(radius::XS + 1.0).border(2.0, t.c(Role::AccentSolid)))
}

/// `r` (global points, y up) as `[x, y, w, h]` from the top-left of `display`, y down.
fn local(r: &Rect, display: &DisplayGeometry) -> [f32; 4] {
    let f = &display.frame;
    [(r.min_x() - f.min_x()) as f32, (f.max_y() - r.max_y()) as f32, r.width() as f32, r.height() as f32]
}

/// Where the border sits: the area grown by its outset.
pub fn frame_rect(area: &ScrollArea) -> [f32; 4] {
    let r = &area.rect;
    let grown =
        Rect::new(r.min_x() - FRAME_OUTSET, r.min_y() - FRAME_OUTSET, r.width() + 2.0 * FRAME_OUTSET, r.height() + 2.0 * FRAME_OUTSET);
    local(&grown, &area.display)
}

/// Where the HUD window sits (Swift `ScrollHUDPanel.init`): centred under the area with a gap of
/// the shadow margin, above it when there is no room below, inside it when neither fits; kept
/// 8 pt inside the display, and its shadow margin kept on the display too.
pub fn hud_rect(area: &ScrollArea) -> [f32; 4] {
    let (card_w, card_h) = (f64::from(CARD.0), f64::from(CARD.1));
    let (a, b) = (&area.rect, &area.display.frame);
    let gap = f64::from(INSET);
    let mut x = a.mid_x() - card_w / 2.0;
    let mut y = a.min_y() - gap - card_h;
    if y < b.min_y() + 8.0 {
        y = a.max_y() + gap;
    }
    if y + card_h > b.max_y() - 8.0 {
        y = a.min_y() + gap;
    }
    x = x.max(b.min_x() + 8.0).min(b.max_x() - card_w - 8.0);
    let (w, h) = (f64::from(HUD_SIZE.0), f64::from(HUD_SIZE.1));
    let wx = (x - gap).max(b.min_x()).min(b.max_x() - w);
    let wy = (y - gap).max(b.min_y()).min(b.max_y() - h);
    local(&Rect::new(wx, wy, w, h), &area.display)
}

/// The scrolling capture a [`super::Capturer`] runs: its stitcher and its two windows.
#[derive(Default)]
pub(super) struct Scrolling {
    capture: Mutex<Option<ScrollCapture>>,
    frame: Mutex<Option<OverlayHandle<ScrollFrame>>>,
    hud: Mutex<Option<OverlayHandle<ScrollHud>>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    /// After an input: when it just picked the area of a scrolling capture, the panes give way
    /// to the border and the HUD, and polling starts (Swift `enterScrolling`). UI thread.
    pub(super) fn start_scrolling_if_picked(&self) {
        let area = locked(&self.session).as_ref().and_then(|s| s.scroll_area().cloned());
        let Some(area) = area else { return };
        {
            let mut capture = locked(&self.scrolling.capture);
            if capture.is_some() {
                return;
            }
            *capture = Some(ScrollCapture::new(area.clone()));
        }
        self.hide_panes();
        let target = display_target(area.display.id);

        let frame = self.scroll_frame();
        let [x, y, width, height] = frame_rect(&area);
        frame.set_display(target.clone());
        frame.set_placement(Some(OverlayPlacement::Rect { x, y, width, height }));
        frame.show();

        let hud = self.scroll_hud();
        hud.update(|h, _| {
            h.progress = ScrollProgress::default();
            h.preview = None;
            h.preview_size = None;
        });
        let [x, y, width, height] = hud_rect(&area);
        hud.set_display(target);
        hud.set_placement(Some(OverlayPlacement::Rect { x, y, width, height }));
        hud.show();
        hud.request_keys();

        let serial = self.serial.load(std::sync::atomic::Ordering::SeqCst);
        let me = self.me();
        std::thread::spawn(move || poll_until_done(me, serial, area));
    }

    /// Ends the scrolling capture, if one runs: its windows go and its page comes back with the
    /// page's pixels per point.
    pub(super) fn stop_scrolling(&self) -> Option<(Bitmap, f64)> {
        let capture = locked(&self.scrolling.capture).take();
        if let Some(frame) = locked(&self.scrolling.frame).as_ref() {
            frame.hide();
        }
        if let Some(hud) = locked(&self.scrolling.hud).as_ref() {
            hud.release_keys();
            hud.hide();
        }
        capture.and_then(|c| Some((c.image()?, c.point_scale())))
    }

    /// One poll's result reaches the machine and the HUD (Swift `poll` after the capture). UI thread.
    fn scrolled(&self, serial: u64, polled: Polled) {
        if self.serial.load(std::sync::atomic::Ordering::SeqCst) != serial {
            return;
        }
        let (finish, progress) = {
            let mut guard = locked(&self.session);
            let Some(session) = guard.as_mut() else { return };
            let lines = i32::try_from(polled.lines).unwrap_or(i32::MAX);
            let mut finish = session.send(Input::Scroll(polled.outcome, lines));
            if finish.is_none() && polled.at_limit {
                finish = session.send(Input::Toolbar(ToolbarAction::Done));
            }
            let progress = match &session.machine().state {
                OverlayState::ScrollingCapture(_, p) => Some(*p),
                _ => None,
            };
            (finish, progress)
        };
        if let Some(hud) = locked(&self.scrolling.hud).as_ref() {
            let preview = polled.preview;
            hud.update(move |h, _| {
                if let Some(p) = progress {
                    h.progress = p;
                }
                if let Some(page) = &preview {
                    h.set_preview(page);
                }
            });
        }
        if let Some(finish) = finish {
            self.finished(finish);
        }
    }

    /// The display could not be pictured: the capture ends and says so (Swift `host.fail`). UI thread.
    fn scrolling_failed(&self, serial: u64, failure: CaptureFailure) {
        if self.serial.load(std::sync::atomic::Ordering::SeqCst) != serial {
            return;
        }
        self.end_session();
        self.failed(self.serial.load(std::sync::atomic::Ordering::SeqCst), failure);
    }

    fn scroll_frame(&self) -> OverlayHandle<ScrollFrame> {
        locked(&self.scrolling.frame)
            .get_or_insert_with(|| {
                self.app.overlay(|| {
                    let spec = OverlaySpec::new(FRAME_NAME, (100.0, 100.0), frame_view)
                        .options(OverlayOptions {
                            level: OverlayLevel::AboveOverlays,
                            // Click-through: the scroll wheel reaches the view under the area.
                            input: OverlayInput::None,
                            keys: KeyPolicy::None,
                            exclude_from_capture: true,
                            ..Default::default()
                        })
                        .macos_level(SCREEN_SAVER_LEVEL)
                        .srgb_blend(true);
                    (spec, ScrollFrame)
                })
            })
            .clone()
    }

    fn scroll_hud(&self) -> OverlayHandle<ScrollHud> {
        let weak = Arc::downgrade(&self.me());
        let session = self.session.clone();
        locked(&self.scrolling.hud)
            .get_or_insert_with(|| {
                let listener: Listener = Arc::new(move |notice| {
                    if let Some(inner) = weak.upgrade() {
                        inner.heard(notice);
                    }
                });
                self.app.overlay(move || {
                    let spec = OverlaySpec::new(HUD_NAME, HUD_SIZE, hud_view)
                        .options(OverlayOptions {
                            level: OverlayLevel::AboveOverlays,
                            // Only the card takes the pointer; its shadow margin passes it on.
                            input: OverlayInput::Regions,
                            keys: KeyPolicy::OnDemand,
                            exclude_from_capture: true,
                            ..Default::default()
                        })
                        .macos_level(SCREEN_SAVER_LEVEL)
                        .on_key(on_key)
                        .srgb_blend(true);
                    (spec, ScrollHud::new(session, Some(listener)))
                })
            })
            .clone()
    }
}

/// Pictures the area's display every [`POLL_INTERVAL`] until the capture ends. Off the UI thread;
/// the stitcher is only locked to add a frame, never while the display is pictured.
fn poll_until_done(me: Arc<Inner>, serial: u64, area: ScrollArea) {
    let current = |me: &Inner| me.serial.load(std::sync::atomic::Ordering::SeqCst) == serial;
    while current(&me) {
        let picture = ScrollCapture::picture(me.services.source.as_ref(), &area);
        if !current(&me) {
            return;
        }
        match picture {
            Err(failure) => {
                let m = me.clone();
                me.app.update(move |_, _| m.scrolling_failed(serial, failure));
                return;
            }
            Ok(None) => {}
            Ok(Some(frame)) => {
                let polled = match locked(&me.scrolling.capture).as_mut() {
                    Some(capture) => capture.add(&frame, Instant::now()),
                    None => return,
                };
                let m = me.clone();
                me.app.update(move |_, _| m.scrolled(serial, polled));
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
