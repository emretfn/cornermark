//! What a recording shows on screen (Swift `RecordingControls`): the control bar, the countdown and
//! the darkening outside an area. None of them takes the keys, and every one is excluded from
//! capture, so none is in the video.
//!
//! The bar here has the stop button with the time on it. Pause, resume, restart and delete (R2),
//! the microphone slot (R3) and dragging the bar arrive with their tickets.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cornermark_core::geometry::Rect;
use cornermark_design::{Role, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{
    AppHandle, Cx, DisplayTarget, El, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec,
    Tx,
};

use super::{Phase, Recordings, Status};

/// The control bar's look in each phase, from one table (Swift `RecordingBarLook`, the parts R1 draws).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLook {
    /// What a click ends: the outlined circle with its square, or a cross before the recording begins.
    pub stop_symbol: &'static str,
    pub stop_is_danger: bool,
    pub time_is_muted: bool,
    /// The stop button cancels a recording that has not begun.
    pub stop_cancels: bool,
    pub can_stop: bool,
}

impl BarLook {
    pub fn of(phase: Phase) -> BarLook {
        let look = |stop_symbol, stop_is_danger, time_is_muted, stop_cancels, can_stop| BarLook {
            stop_symbol,
            stop_is_danger,
            time_is_muted,
            stop_cancels,
            can_stop,
        };
        match phase {
            Phase::Starting | Phase::CountingDown(_) => look("xmark.circle", false, true, true, true),
            Phase::Recording => look("stop.circle", true, false, false, true),
            Phase::Idle | Phase::Stopping => look("stop.circle", false, true, false, false),
        }
    }

    pub fn stop_title(&self) -> String {
        if self.stop_cancels { tr("Cancel") } else { tr("Stop") }
    }
}

/// Where the bar first appears, in global points (y up): centred under the area, else over it, else
/// inside its bottom edge, always inside `visible` (Swift `RecordingBarLayout.origin`).
pub fn bar_origin(size: (f64, f64), area: &Rect, visible: &Rect) -> (f64, f64) {
    let gap = f64::from(space::S16);
    let (w, h) = size;
    let x = (area.mid_x() - w / 2.0).max(visible.min_x() + gap).min(visible.max_x() - gap - w);
    let below = area.min_y() - gap - h;
    if below >= visible.min_y() + gap {
        return (x, below);
    }
    let above = area.max_y() + gap;
    if above + h <= visible.max_y() - gap {
        return (x, above);
    }
    (x, area.min_y().max(visible.min_y()) + gap)
}

const BAR_HEIGHT: f32 = size::CONTROL + 2.0 * space::S4;
/// Room for every time under an hour, so the bar holds still as the seconds tick.
const TIME_WIDTH: f32 = 40.0;
const STOP_WIDTH: f32 = space::S8 + size::ICON_LARGE + space::S6 + TIME_WIDTH + space::S8;
const BAR_WIDTH: f32 = space::S4 + STOP_WIDTH + space::S4;
/// The countdown card and the margin for its shadow (Swift `CountdownView`).
const CARD: f32 = 160.0;
const CARD_MARGIN: f32 = space::S32;
const COUNTDOWN_SIZE: f32 = CARD + 2.0 * CARD_MARGIN;

/// The bar overlay's state.
pub struct Bar {
    pub status: Status,
    stop: Arc<dyn Fn() + Send + Sync>,
}

pub fn bar_view(s: &Bar, cx: &mut Cx<Bar>) -> El {
    let t = Theme::from_cx(cx).dark();
    let look = BarLook::of(s.status.phase);
    let ink = if look.stop_is_danger {
        Role::DangerText
    } else if look.can_stop {
        Role::TextSecondary
    } else {
        Role::TextDisabled
    };
    let spoken = if look.stop_cancels {
        tr_args("Cancel recording. {status}", &[("status", s.status.spoken().into())])
    } else {
        tr_args("Stop recording. {status}", &[("status", s.status.spoken().into())])
    };
    let mut time = rune::text(s.status.time_text())
        .font(type_::BODY_STRONG)
        .color(t.c(if look.time_is_muted { Role::TextSecondary } else { Role::TextPrimary }))
        .w(TIME_WIDTH)
        .a11y_hidden();
    if s.status.phase.is_running() {
        // Keyed only while frames are kept, so a script can wait for the recording to run.
        time = time.key("recording.time");
    }
    let mut stop = rune::row()
        .key("recording.stop")
        .role("button")
        .label(spoken)
        .w(STOP_WIDTH)
        .h(size::CONTROL)
        .px(space::S8)
        .gap(space::S6)
        .items_center()
        .radius(radius::MD)
        .child(glyph::glyph(look.stop_symbol, size::ICON_LARGE, t.c(ink)))
        .child(time);
    if look.can_stop {
        stop = stop.hit().on_press(|s: &mut Bar, _: &mut Tx| (s.stop)());
    } else {
        stop = stop.disabled(true);
    }
    rune::row()
        .key("recording.bar")
        .label(tr("Recording controls"))
        .dir(if cornermark_l10n::is_right_to_left() { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .w(BAR_WIDTH)
        .h(BAR_HEIGHT)
        .px(space::S4)
        .items_center()
        .radius(radius::LG)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .border(2.0, t.c(Role::Border))
        .motion(rune::Spring::NONE)
        .instant_changes()
        .child(stop)
}

/// The countdown overlay's state: the number showing.
#[derive(Default)]
pub struct Countdown {
    pub remaining: i64,
}

pub fn countdown_view(s: &Countdown, cx: &mut Cx<Countdown>) -> El {
    let t = Theme::from_cx(cx).dark();
    let card = rune::col()
        .key("recording.countdown")
        .label(tr_args("Recording starts in {count}", &[("count", s.remaining.into())]))
        .w(CARD)
        .h(CARD)
        .items_center()
        .justify_center()
        .gap(space::S8)
        .radius(radius::XL)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .child(rune::text(crate::capture::overlay::readout_number(s.remaining)).font(type_::NUMERAL).color(t.c(Role::TextPrimary)))
        .child(rune::text(tr("Recording starts")).font(type_::LABEL).color(t.c(Role::TextSecondary)));
    rune::el().w_full().h_full().items_center().justify_center().motion(rune::Spring::NONE).instant_changes().child(card)
}

/// The dimming overlay's state: the recorded area in the display's points from its top-left.
#[derive(Default)]
pub struct Dim {
    pub hole: [f32; 4],
}

pub fn dim_view(s: &Dim, cx: &mut Cx<Dim>) -> El {
    let t = Theme::from_cx(cx).dark();
    let [x, y, w, h] = s.hole;
    let at = |r: [f32; 4]| rune::el().size(r[2].max(0.0), r[3].max(0.0)).pin(Some(r[0]), Some(r[1]), None, None);
    let scrim = t.c(Role::BgScrim);
    let big = 100_000.0;
    let mut root = rune::el().key("recording.dim").w_full().h_full().motion(rune::Spring::NONE).instant_changes();
    // Everything outside the hole, in four bands.
    for band in [[-big, -big, 2.0 * big, y + big], [-big, y + h, 2.0 * big, big], [-big, y, x + big, h], [x + w, y, big, h]] {
        root = root.child(at(band).fill(scrim));
    }
    // The outline sits just outside the area, so the recorded pixels are never touched by it.
    for (out, width, role) in [(1.5, 3.0, Role::SelectionHalo), (0.5, 1.0, Role::SelectionStroke)] {
        root = root.child(
            at([x - out - width / 2.0, y - out - width / 2.0, w + 2.0 * out + width, h + 2.0 * out + width]).border(width, t.c(role)),
        );
    }
    root
}

/// The display holding most of `area` (global points, y up), with its frame.
fn display_of(area: &Rect) -> Option<(u32, Rect)> {
    let displays = cornermark_platform::screen::displays().ok()?;
    let frame = |d: &cornermark_platform::screen::Display| Rect::new(d.frame[0], d.frame[1], d.frame[2], d.frame[3]);
    let overlap = |d: &cornermark_platform::screen::Display| {
        let i = area.intersection(&frame(d));
        if i.is_null() { 0.0 } else { i.width() * i.height() }
    };
    displays.iter().rev().max_by(|a, b| overlap(a).total_cmp(&overlap(b))).filter(|d| overlap(d) > 0.0).map(|d| (d.id, frame(d)))
}

/// Where overlays for `area` go: its display (or the primary one), and that display's frame.
fn placement_for(area: &Rect) -> (DisplayTarget, Rect) {
    match display_of(area) {
        // CGDirectDisplayID on macOS, HMONITOR on Windows.
        Some((id, frame)) if cfg!(any(target_os = "macos", windows)) => {
            (DisplayTarget::Native(cornermark_platform::screen::native_display(id)), frame)
        }
        // A display the system does not have (the synthetic one).
        Some((_, frame)) => (DisplayTarget::Primary, frame),
        None => (DisplayTarget::Primary, cornermark_record::synthetic::DISPLAY_FRAME),
    }
}

/// A global rect (y up) in `display`'s points from its top-left.
fn local(rect: &Rect, display: &Rect) -> [f32; 4] {
    [(rect.min_x() - display.min_x()) as f32, (display.max_y() - rect.max_y()) as f32, rect.width() as f32, rect.height() as f32]
}

/// What every recording control shares: never part of a screenshot or a recording, Cornermark's
/// own or another app's; never the keys; at the status bar's level (Swift `RecordingPanel`).
pub fn overlay_options() -> OverlayOptions {
    OverlayOptions { keys: KeyPolicy::None, exclude_from_capture: true, level: OverlayLevel::Status, ..Default::default() }
}

fn options(display: DisplayTarget, input: OverlayInput) -> OverlayOptions {
    OverlayOptions { display, input, ..overlay_options() }
}

/// The overlays, made on first use and kept, hidden, for the next recording.
struct Controls {
    app: AppHandle<crate::Shell>,
    recordings: Recordings,
    bar: Mutex<Option<OverlayHandle<Bar>>>,
    countdown: Mutex<Option<OverlayHandle<Countdown>>>,
    dim: Mutex<Option<OverlayHandle<Dim>>>,
    /// Bumped on every change, so a ticker from an older phase stops.
    turn: AtomicU64,
    shown_for: Mutex<Option<Rect>>,
}

impl Controls {
    fn bar(&self) -> OverlayHandle<Bar> {
        let mut guard = self.bar.lock().unwrap_or_else(|e| e.into_inner());
        let recordings = self.recordings.clone();
        guard
            .get_or_insert_with(|| {
                let stop: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    recordings.stop();
                });
                self.app.overlay(move || {
                    let spec = OverlaySpec::new("recording-controls", (BAR_WIDTH, BAR_HEIGHT), bar_view)
                        .options(options(DisplayTarget::Primary, OverlayInput::Regions))
                        .srgb_blend(true);
                    (spec, Bar { status: Status { phase: Phase::Idle, seconds: 0.0, area: None, dims: false }, stop })
                })
            })
            .clone()
    }

    fn countdown(&self) -> OverlayHandle<Countdown> {
        let mut guard = self.countdown.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(|| {
                self.app.overlay(|| {
                    let spec = OverlaySpec::new("recording-countdown", (COUNTDOWN_SIZE, COUNTDOWN_SIZE), countdown_view)
                        .options(options(DisplayTarget::Primary, OverlayInput::None))
                        .srgb_blend(true);
                    (spec, Countdown::default())
                })
            })
            .clone()
    }

    fn dim(&self) -> OverlayHandle<Dim> {
        let mut guard = self.dim.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(|| {
                self.app.overlay(|| {
                    let spec = OverlaySpec::new("recording-dim", (800.0, 600.0), dim_view)
                        .options(OverlayOptions {
                            placement: Some(OverlayPlacement::FullScreen),
                            ..options(DisplayTarget::Primary, OverlayInput::None)
                        })
                        .srgb_blend(true);
                    (spec, Dim::default())
                })
            })
            .clone()
    }

    /// Follows the recording's status (Swift `RecordingControls.update`). UI thread.
    fn apply(self: &Arc<Controls>, status: Status) {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(area) = status.area.filter(|_| status.phase != Phase::Idle) else {
            return self.tear_down();
        };
        let (display, frame) = placement_for(&area);
        let first = self.shown_for.lock().unwrap_or_else(|e| e.into_inner()).replace(area) != Some(area);
        let bar = self.bar();
        bar.update(move |b, _| b.status = status);
        if first {
            let (bw, bh) = (f64::from(BAR_WIDTH), f64::from(BAR_HEIGHT));
            let (x, y) = bar_origin((bw, bh), &area, &frame);
            let [lx, ly, ..] = local(&Rect::new(x, y, bw, bh), &frame);
            bar.set_display(display.clone());
            bar.set_placement(Some(OverlayPlacement::Rect { x: lx, y: ly, width: BAR_WIDTH, height: BAR_HEIGHT }));
            cornermark_platform::follow_current_desktop();
            bar.show();
            if status.dims {
                let dim = self.dim();
                let hole = local(&area, &frame);
                dim.set_display(display.clone());
                dim.update(move |d, _| d.hole = hole);
                dim.show();
            }
        }
        match status.phase {
            Phase::CountingDown(n) => {
                let countdown = self.countdown();
                let [lx, ly, w, h] = local(&area, &frame);
                let c = COUNTDOWN_SIZE;
                countdown.set_display(display.clone());
                countdown.set_placement(Some(OverlayPlacement::Rect {
                    x: lx + w / 2.0 - c / 2.0,
                    y: ly + h / 2.0 - c / 2.0,
                    width: c,
                    height: c,
                }));
                countdown.update(move |s, _| s.remaining = n);
                countdown.show();
            }
            _ => self.hide_countdown(),
        }
        if status.phase.is_running() {
            // The time on the bar, four times a second while it grows.
            let me = self.clone();
            std::thread::spawn(move || {
                while me.turn.load(Ordering::SeqCst) == turn {
                    std::thread::sleep(Duration::from_millis(250));
                    if me.turn.load(Ordering::SeqCst) != turn {
                        break;
                    }
                    let status = me.recordings.status();
                    me.bar().update(move |b, _| b.status = status);
                }
            });
        }
    }

    fn hide_countdown(&self) {
        if let Some(c) = self.countdown.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            c.hide();
        }
    }

    fn tear_down(&self) {
        self.shown_for.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.hide_countdown();
        if let Some(b) = self.bar.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            b.hide();
        }
        if let Some(d) = self.dim.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            d.hide();
        }
    }
}

/// Shows and hides the controls as `recordings` changes.
pub fn install(app: &mut rune::App<crate::Shell>, recordings: &Recordings) {
    let controls = Arc::new(Controls {
        app: app.handle(),
        recordings: recordings.clone(),
        bar: Mutex::default(),
        countdown: Mutex::default(),
        dim: Mutex::default(),
        turn: AtomicU64::new(0),
        shown_for: Mutex::default(),
    });
    let app = app.handle();
    // The bar is made, hidden, once the app runs, so it appears at once when a recording starts.
    let early = controls.clone();
    app.update(move |_, _| {
        early.bar();
    });
    // Overlays are made and moved on the UI thread.
    recordings.listen(Arc::new(move |status| {
        let controls = controls.clone();
        app.update(move |_, _| controls.apply(status));
    }));
}
