//! What a recording shows on screen (Swift `RecordingControls`): the control bar, the countdown and
//! the darkening outside an area. None of them takes the keys, and every one is excluded from
//! capture, so none is in the video.
//!
//! The bar here has the stop button with the time on it and, when the recording has a microphone,
//! the microphone slot: its level, or a "No sound" badge after three silent seconds (R3). Pause,
//! resume, restart and delete (R2) and dragging the bar arrive with their tickets.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cornermark_core::geometry::Rect;
use cornermark_design::look::Tone;
use cornermark_design::{Badge, Role, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{
    AppHandle, Cx, DisplayTarget, El, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec,
    Tx,
};

use super::audio::{LevelMeter, MicrophoneStatus};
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

/// The level bar (Swift `LevelMeterView`): neutral, filling from the leading edge on a decibel
/// scale. `meter` says how full; `None` draws it empty with no value.
pub fn level_meter(t: Theme, meter: &LevelMeter, key: &str, label: String) -> El {
    let mut out = rune::el().key(key).w_full().h(size::CONTROL_SMALL).center_y().role("level-indicator").label(label);
    if let Some(db) = meter.decibels {
        out = out.range_value(f64::from(db), -60.0, 0.0);
    }
    let mut bar = rune::row().w_full().h(4.0).radius(2.0).fill(t.c(Role::BorderStrong));
    if meter.shown > 0.0 {
        bar = bar
            .child(rune::el().grow(meter.shown).min_w(4.0).h(4.0).radius(2.0).fill(t.c(Role::BgInverse)))
            .child(rune::el().grow(1.0 - meter.shown).h(4.0));
    }
    out.child(bar)
}

/// The microphone slot's width: the "No sound" badge's, so both states take the same room and the
/// buttons beside it never move (Swift `MicrophoneSlotView.width`).
pub fn microphone_slot_width() -> f32 {
    let text = rune::text::measure(&tr("No sound"), &[], type_::CAPTION, None).0;
    (space::S8 + size::ICON_SMALL + space::S4 + text + space::S8).ceil()
}

/// The microphone in the control bar: its symbol and level, or a warning badge when it gives no sound.
fn microphone_slot(t: Theme, status: Option<MicrophoneStatus>, meter: &LevelMeter) -> El {
    let width = microphone_slot_width();
    let slot = rune::row().key("recording.microphone").w(width).h(size::CONTROL_SMALL).items_center();
    if status.is_some_and(|m| m.is_silent) {
        let badge = Badge::new(tr("No sound"), "mic.slash.fill", Tone::Warning)
            .build(t)
            .key("recording.microphoneSilent")
            .w(width)
            .label(tr("No sound from the microphone"))
            .help(tr("No sound from the microphone for 3 seconds. Check that it is not muted and its input volume is up."));
        return slot.child(badge);
    }
    slot.pl(space::S8 + (size::ICON_SMALL - size::ICON) / 2.0)
        .pr(space::S4)
        .gap(space::S6)
        .child(glyph::glyph("mic.fill", size::ICON, t.c(Role::TextSecondary)))
        .child(rune::el().grow(1.0).child(level_meter(t, meter, "recording.microphoneMeter", tr("Microphone level"))))
}

/// The bar's width: the stop button, and the microphone slot when the recording has one.
pub fn bar_width(hears_microphone: bool) -> f32 {
    BAR_WIDTH + if hears_microphone { microphone_slot_width() + space::S8 } else { 0.0 }
}

/// The bar overlay's state.
pub struct Bar {
    pub status: Status,
    /// What the microphone slot's meter shows.
    pub meter: LevelMeter,
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl Bar {
    /// Takes a new status; the meter follows the microphone's level (Swift `microphoneChanged`).
    fn set(&mut self, status: Status, tx: &mut Tx) {
        let was_silent = self.status.microphone.is_some_and(|m| m.is_silent);
        match status.microphone {
            Some(m) => self.meter.show(m.level, cornermark_record::audio::clock_now()),
            None => self.meter.reset(),
        }
        if let Some(m) = status.microphone
            && m.is_silent != was_silent
        {
            let words = if m.is_silent {
                tr("No sound from the microphone. Check that it is not muted.")
            } else {
                tr("The microphone has sound again.")
            };
            tx.announce(words, rune::LiveRegion::Polite);
            eprintln!(
                "cornermark: recording microphone {} seconds={:.3} quietFor={:.1}",
                if m.is_silent { "silent" } else { "sound again" },
                status.seconds,
                m.quiet_for
            );
        }
        self.status = status;
    }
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
    let mut bar = rune::row()
        .key("recording.bar")
        .label(tr("Recording controls"))
        .dir(if cornermark_l10n::is_right_to_left() { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .w(bar_width(s.status.hears_microphone))
        .h(BAR_HEIGHT)
        .px(space::S4)
        .items_center()
        .radius(radius::LG)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .border(2.0, t.c(Role::Border))
        .motion(rune::Spring::NONE)
        .instant_changes()
        .child(stop);
    if s.status.hears_microphone {
        bar = bar.gap(space::S8).child(microphone_slot(t, s.status.microphone, &s.meter));
    }
    bar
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
        Some((id, frame)) if cfg!(target_os = "macos") => (DisplayTarget::Native(rune::NativeDisplayId::MacOS(id)), frame),
        // A display the system does not have (the synthetic one), or Windows before W2 maps HMONITORs.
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
    /// The bar's width when it was placed, so the microphone slot's room is made when it changes.
    placed_width: Mutex<f32>,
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
                    let status =
                        Status { phase: Phase::Idle, seconds: 0.0, area: None, dims: false, hears_microphone: false, microphone: None };
                    (spec, Bar { status, meter: LevelMeter::default(), stop })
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
        bar.update(move |b, tx| b.set(status, tx));
        let width = bar_width(status.hears_microphone);
        let widened = std::mem::replace(&mut *self.placed_width.lock().unwrap_or_else(|e| e.into_inner()), width) != width;
        if first || widened {
            let (bw, bh) = (f64::from(width), f64::from(BAR_HEIGHT));
            let (x, y) = bar_origin((bw, bh), &area, &frame);
            let [lx, ly, ..] = local(&Rect::new(x, y, bw, bh), &frame);
            bar.set_display(display.clone());
            bar.set_placement(Some(OverlayPlacement::Rect { x: lx, y: ly, width, height: BAR_HEIGHT }));
        }
        if first {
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
            // The time on the bar, four times a second while it grows; with a microphone, its level
            // about 30 times a second (Swift's meter timer).
            let me = self.clone();
            let tick = if status.hears_microphone { Duration::from_millis(33) } else { Duration::from_millis(250) };
            std::thread::spawn(move || {
                while me.turn.load(Ordering::SeqCst) == turn {
                    std::thread::sleep(tick);
                    if me.turn.load(Ordering::SeqCst) != turn {
                        break;
                    }
                    let status = me.recordings.status();
                    me.bar().update(move |b, tx| b.set(status, tx));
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
        placed_width: Mutex::new(BAR_WIDTH),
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
