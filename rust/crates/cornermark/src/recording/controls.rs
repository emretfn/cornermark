//! What a recording shows on screen (Swift `RecordingControls`): the control bar, the countdown and
//! the darkening outside an area. None of them takes the keys, and every one is excluded from
//! capture, so none is in the video.
//!
//! The bar (Swift `RecordingBarView`): the stop button with the time on it, then Pause or Resume,
//! Restart and Delete (each of those two asks once more in place), and the grip. Dragging its
//! background moves it, and the place is kept for the next recording while the app runs. The
//! microphone slot (R3) goes between the stop button and the divider while the recording has a
//! microphone ([`microphone_room`]): its level, or a "No sound" badge after three silent seconds.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cornermark_core::geometry::Rect;
use cornermark_design::look::{ButtonVariant, Tone};
use cornermark_design::{Badge, Button, IconButton, Role, Separator, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::{tr, tr_args};
use rune::{
    AppHandle, Cx, DisplayTarget, El, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec,
    Tx,
};

use super::audio::{LevelMeter, MicrophoneStatus};
use super::{Phase, Recordings, Status};

/// The control bar's look in each phase, from one table, so a phase cannot show a mix of two
/// (Swift `RecordingBarLook`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLook {
    /// What a click ends: the outlined circle with its square, or a cross before the recording begins.
    pub stop_symbol: &'static str,
    pub stop_is_danger: bool,
    pub time_is_muted: bool,
    /// The stop button cancels a recording that has not begun.
    pub stop_cancels: bool,
    pub can_stop: bool,
    /// The pause button, or in its place the resume button.
    pub shows_resume: bool,
    pub can_pause: bool,
    /// Restart and delete both need frames to throw away.
    pub can_discard: bool,
}

impl BarLook {
    pub fn of(phase: Phase) -> BarLook {
        let look = |stop_symbol, stop_is_danger, time_is_muted, stop_cancels, can_stop, shows_resume, can_pause, can_discard| BarLook {
            stop_symbol,
            stop_is_danger,
            time_is_muted,
            stop_cancels,
            can_stop,
            shows_resume,
            can_pause,
            can_discard,
        };
        match phase {
            Phase::Starting | Phase::CountingDown(_) => look("xmark.circle", false, true, true, true, false, false, false),
            Phase::Recording => look("stop.circle", true, false, false, true, false, true, true),
            Phase::Paused => look("stop.circle", false, true, false, true, true, true, true),
            Phase::Idle | Phase::Stopping | Phase::CleaningVoice => look("stop.circle", false, true, false, false, false, false, false),
        }
    }

    pub fn stop_title(&self) -> String {
        if self.stop_cancels { tr("Cancel") } else { tr("Stop") }
    }
}

/// What a second click confirms. Only one of them waits at a time (Swift `RecordingBarView.Armed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Armed {
    Restart,
    Delete,
}

/// How long an armed Restart or Delete waits for its second click.
pub const ARMED_FOR: Duration = Duration::from_secs(3);

/// Where the bar first appears, in global points (y up): where the user last dragged it while it
/// still fits, else centred under the area, else over it, else inside its bottom edge, always
/// inside `visible`, the display's frame without the menu bar and the Dock or taskbar (Swift
/// `RecordingBarLayout.origin`).
pub fn bar_origin(size: (f64, f64), area: &Rect, visible: &Rect, remembered: Option<(f64, f64)>) -> (f64, f64) {
    let gap = f64::from(space::S16);
    let (w, h) = size;
    if let Some((x, y)) = remembered
        && x >= visible.min_x()
        && y >= visible.min_y()
        && x + w <= visible.max_x()
        && y + h <= visible.max_y()
    {
        return (x, y);
    }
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
const GRIP_WIDTH: f32 = space::S12;
/// The microphone slot's width and its gap after it, while the recording has a microphone.
pub fn microphone_room(hears_microphone: bool) -> f32 {
    if hears_microphone { microphone_slot_width() + space::S8 } else { 0.0 }
}

/// The level bar (Swift `LevelMeterView`): neutral, filling from the leading edge on a decibel
/// scale, as far as `meter` says.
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
/// The countdown card and the margin for its shadow (Swift `CountdownView`).
const CARD: f32 = 160.0;
const CARD_MARGIN: f32 = space::S32;
const COUNTDOWN_SIZE: f32 = CARD + 2.0 * CARD_MARGIN;

/// The width a confirm button needs for its title (a regular button: its title and 16 pt each side).
fn confirm_width(title: &str) -> f32 {
    rune::text::measure(title, &[], type_::BODY_STRONG, None).0.ceil() + 2.0 * space::S16
}

/// The bar's width with `armed` waiting, for a recording without a microphone.
pub fn bar_width(armed: Option<Armed>) -> f32 {
    bar_width_with(armed, false)
}

/// The bar's width with `armed` waiting, with the microphone slot's room when the recording has a
/// microphone (Swift `fittingWidth`).
pub fn bar_width_with(armed: Option<Armed>, hears_microphone: bool) -> f32 {
    let restart = if armed == Some(Armed::Restart) { confirm_width(&tr("Discard take")) } else { size::CONTROL };
    let delete = if armed == Some(Armed::Delete) { confirm_width(&tr("Delete recording")) } else { size::CONTROL };
    space::S4
        + STOP_WIDTH
        + space::S4
        + microphone_room(hears_microphone)
        + 1.0
        + space::S8
        + size::CONTROL
        + space::S4
        + restart
        + space::S4
        + delete
        + space::S4
        + GRIP_WIDTH
        + space::S4
}

/// What the bar's buttons reach.
pub struct BarActions {
    pub stop: Arc<dyn Fn() + Send + Sync>,
    pub pause: Arc<dyn Fn() + Send + Sync>,
    pub resume: Arc<dyn Fn() + Send + Sync>,
    pub restart: Arc<dyn Fn() + Send + Sync>,
    pub delete: Arc<dyn Fn() + Send + Sync>,
    /// The bar's width changed (a button armed or disarmed); the argument is the arming's turn,
    /// for the timer that disarms it.
    pub armed: Arc<dyn Fn(f32, Option<u64>) + Send + Sync>,
    /// The background was dragged: the phase and the pointer's travel in window points.
    pub dragged: Arc<dyn Fn(rune::Phase, f32, f32) + Send + Sync>,
}

impl Default for BarActions {
    fn default() -> BarActions {
        let nothing: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        BarActions {
            stop: nothing.clone(),
            pause: nothing.clone(),
            resume: nothing.clone(),
            restart: nothing.clone(),
            delete: nothing,
            armed: Arc::new(|_, _| {}),
            dragged: Arc::new(|_, _, _| {}),
        }
    }
}

/// The bar overlay's state.
pub struct Bar {
    pub status: Status,
    /// What the microphone slot's meter shows.
    pub meter: LevelMeter,
    pub armed: Option<Armed>,
    /// Bumped on every arming, so an older timer leaves a newer arming alone.
    pub arm_turn: u64,
    pub actions: Arc<BarActions>,
}

impl Bar {
    pub fn new(actions: BarActions) -> Bar {
        Bar {
            status: Status { phase: Phase::Idle, seconds: 0.0, area: None, dims: false, hears_microphone: false, microphone: None },
            meter: LevelMeter::default(),
            armed: None,
            arm_turn: 0,
            actions: Arc::new(actions),
        }
    }

    /// Arms `next` (or disarms) and tells the controls the bar's new width.
    pub fn arm(&mut self, next: Option<Armed>) {
        self.arm_turn += 1;
        self.armed = next;
        (self.actions.armed)(bar_width_with(next, self.status.hears_microphone), next.map(|_| self.arm_turn));
    }

    /// A new status from the running recording: the meter follows the microphone's level, and a
    /// change of its silence is announced (Swift `microphoneChanged`).
    pub fn follow(&mut self, status: Status, tx: &mut Tx) {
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
            crate::log::notice(&format!(
                "recording microphone {} seconds={:.3} quietFor={:.1}",
                if m.is_silent { "silent" } else { "sound again" },
                status.seconds,
                m.quiet_for
            ));
        }
        self.show(status);
    }

    /// A new status; an armed button goes once nothing can be thrown away.
    pub fn show(&mut self, status: Status) {
        self.status = status;
        if !BarLook::of(status.phase).can_discard && self.armed.is_some() {
            self.arm(None);
        }
    }
}

/// Six dots that say the bar can be dragged. The whole background drags it; this only shows it.
fn grip(t: Theme) -> El {
    let d = 2.5;
    let mut g = rune::el().w(GRIP_WIDTH).h(size::CONTROL).key("recording.grip").help(tr("Drag to move")).a11y_hidden();
    let (cx, cy) = (GRIP_WIDTH / 2.0, size::CONTROL / 2.0);
    for col in 0..2 {
        for row in 0..3 {
            let x = cx - 3.0 + col as f32 * 4.0 - d / 2.0;
            let y = cy - 5.0 + row as f32 * 5.0 - d / 2.0;
            g = g.child(rune::el().size(d, d).radius(d / 2.0).fill(t.c(Role::TextSecondary)).pin(Some(x), Some(y), None, None));
        }
    }
    g
}

fn icon(t: Theme, symbol: &str, label: String, help: String, key: &str, enabled: bool) -> El {
    IconButton::new(symbol, label).disabled(!enabled).build(t).key(key.to_owned()).help(help)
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
    if s.status.phase == Phase::Recording {
        // Keyed only while frames are kept, so a script can wait for the recording to run.
        time = time.key("recording.time");
    }
    let mut stop = rune::row()
        .key("recording.stop")
        .role("button")
        .label(spoken)
        .help(if look.stop_cancels { tr("Cancel recording") } else { tr("Stop recording") })
        .w(STOP_WIDTH)
        .h(size::CONTROL)
        .px(space::S8)
        .gap(space::S6)
        .items_center()
        .radius(radius::MD)
        .child(glyph::glyph(look.stop_symbol, size::ICON_LARGE, t.c(ink)))
        .child(time);
    if look.can_stop {
        stop = stop.hit().on_press(|s: &mut Bar, _: &mut Tx| (s.actions.stop)());
    } else {
        stop = stop.disabled(true);
    }
    let pause = if look.shows_resume {
        icon(t, "play.fill", tr("Resume"), tr("Resume recording"), "recording.resume", look.can_pause)
            .on_press(|s: &mut Bar, _: &mut Tx| (s.actions.resume)())
    } else {
        icon(t, "pause.fill", tr("Pause"), tr("Pause recording"), "recording.pause", look.can_pause)
            .on_press(|s: &mut Bar, _: &mut Tx| (s.actions.pause)())
    };
    let restart = if s.armed == Some(Armed::Restart) {
        Button::new(tr("Discard take"))
            .variant(ButtonVariant::DangerGhost)
            .build(t)
            .key("recording.confirmRestart")
            .help(tr("Click again to discard this take and start again"))
            .on_press(|s: &mut Bar, _: &mut Tx| {
                s.arm(None);
                (s.actions.restart)();
            })
    } else {
        icon(
            t,
            "arrow.counterclockwise",
            tr("Restart"),
            tr("Restart: discard this take and start again"),
            "recording.restart",
            look.can_discard,
        )
        .on_press(|s: &mut Bar, _: &mut Tx| s.arm(Some(Armed::Restart)))
    };
    let delete = if s.armed == Some(Armed::Delete) {
        Button::new(tr("Delete recording"))
            .variant(ButtonVariant::DangerGhost)
            .build(t)
            .key("recording.confirmDelete")
            .help(tr("Click again to stop and delete this recording"))
            .on_press(|s: &mut Bar, _: &mut Tx| {
                s.arm(None);
                (s.actions.delete)();
            })
    } else {
        icon(t, "trash", tr("Delete"), tr("Delete: stop and keep nothing"), "recording.delete", look.can_discard)
            .on_press(|s: &mut Bar, _: &mut Tx| s.arm(Some(Armed::Delete)))
    };
    let divider = rune::row().h(size::CONTROL).center_y().child(Separator::vertical().build(t).h(space::S16));
    let mut bar = rune::row()
        .key("recording.bar")
        .label(tr("Recording controls"))
        .dir(if cornermark_l10n::is_right_to_left() { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .w(bar_width_with(s.armed, s.status.hears_microphone))
        .h(BAR_HEIGHT)
        .px(space::S4)
        .items_center()
        .radius(radius::LG)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .border(2.0, t.c(Role::Border))
        .motion(rune::Spring::NONE)
        .instant_changes()
        // The background takes the pointer, so dragging it moves the bar; the buttons keep theirs.
        .hit()
        .on_drag(|s: &mut Bar, drag, tx: &mut Tx| {
            tx.instant();
            (s.actions.dragged)(drag.phase, drag.dx, drag.dy);
        })
        .child(stop)
        .child(rune::el().w(space::S4));
    if s.status.hears_microphone {
        bar = bar.child(microphone_slot(t, s.status.microphone, &s.meter)).child(rune::el().w(space::S8));
    }
    bar.child(divider)
        .child(rune::el().w(space::S8))
        .child(pause)
        .child(rune::el().w(space::S4))
        .child(restart)
        .child(rune::el().w(space::S4))
        .child(delete)
        .child(rune::el().w(space::S4))
        .child(grip(t))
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

/// The part of a display without the menu bar and the Dock (or the taskbar), in global points
/// (y up): Swift's `visibleFrame`, from Rune's work area. The frame itself when Rune does not
/// know the display (the synthetic one).
fn visible_of(native: Option<rune::NativeDisplayId>, frame: &Rect) -> Rect {
    let displays = rune::displays();
    let found = match native {
        Some(id) => displays.iter().find(|d| d.native_id() == Some(id)),
        None => displays.iter().find(|d| d.primary),
    };
    let Some(d) = found else { return *frame };
    let scale = d.scale.max(0.1);
    let ((wx, wy), (ww, wh)) = d.work_area();
    let left = f64::from(wx - d.position.0) / scale;
    let top = f64::from(wy - d.position.1) / scale;
    let (vw, vh) = (f64::from(ww) / scale, f64::from(wh) / scale);
    if vw <= 0.0 || vh <= 0.0 {
        return *frame;
    }
    Rect::new(frame.min_x() + left, frame.max_y() - top - vh, vw, vh)
}

/// Where overlays for `area` go: its display (or the primary one), that display's frame, and its
/// visible frame.
fn placement_for(area: &Rect) -> (DisplayTarget, Rect, Rect) {
    match display_of(area) {
        // CGDirectDisplayID on macOS, HMONITOR on Windows.
        Some((id, frame)) if cfg!(any(target_os = "macos", windows)) => {
            let native = cornermark_platform::screen::native_display(id);
            (DisplayTarget::Native(native), frame, visible_of(Some(native), &frame))
        }
        // A display the system does not have (the synthetic one).
        Some((_, frame)) => (DisplayTarget::Primary, frame, frame),
        None => (DisplayTarget::Primary, cornermark_record::synthetic::DISPLAY_FRAME, cornermark_record::synthetic::DISPLAY_FRAME),
    }
}

/// Where an overlay for `area` goes (the camera bubble's too): the display and its frame.
pub(super) fn display_for(area: &Rect) -> (DisplayTarget, Rect) {
    let (display, frame, _) = placement_for(area);
    (display, frame)
}

/// A global rect (y up) in `display`'s points from its top-left.
pub(super) fn local_rect(rect: &Rect, display: &Rect) -> [f32; 4] {
    local(rect, display)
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

/// Where the bar is now.
#[derive(Clone, Copy, Debug)]
struct Placed {
    /// The display's frame, global points (y up).
    frame: Rect,
    /// Bottom-left, global points (y up).
    origin: (f64, f64),
    width: f32,
}

/// A drag of the bar under way: where it started, and how far the window has moved since.
#[derive(Clone, Copy, Debug)]
struct Dragging {
    origin: (f64, f64),
    pointer: Option<(f64, f64)>,
    /// The window's own travel so far, window points (y down).
    moved: (f32, f32),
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
    placed: Mutex<Option<Placed>>,
    dragging: Mutex<Option<Dragging>>,
    /// Where the user last dragged the bar, for the next recording while the app runs.
    remembered: Arc<Mutex<Option<(f64, f64)>>>,
}

impl Controls {
    fn bar(self: &Arc<Controls>) -> OverlayHandle<Bar> {
        let mut guard = self.bar.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bar) = guard.as_ref() {
            return bar.clone();
        }
        let r = self.recordings.clone();
        let call = |f: fn(&Recordings)| -> Arc<dyn Fn() + Send + Sync> {
            let r = r.clone();
            Arc::new(move || f(&r))
        };
        let weak = Arc::downgrade(self);
        let armed_weak = weak.clone();
        let actions = BarActions {
            stop: call(|r| {
                r.stop();
            }),
            pause: call(|r| {
                r.pause();
            }),
            resume: call(|r| {
                r.resume();
            }),
            restart: call(|r| {
                r.restart();
            }),
            delete: call(|r| {
                r.discard();
            }),
            armed: Arc::new(move |width, turn| {
                if let Some(me) = armed_weak.upgrade() {
                    me.armed(width, turn);
                }
            }),
            dragged: Arc::new(move |phase, dx, dy| {
                if let Some(me) = weak.upgrade() {
                    me.dragged(phase, dx, dy);
                }
            }),
        };
        let handle = self.app.overlay(move || {
            let spec = OverlaySpec::new("recording-controls", (bar_width(None), BAR_HEIGHT), bar_view)
                .options(options(DisplayTarget::Primary, OverlayInput::Regions))
                .srgb_blend(true);
            (spec, Bar::new(actions))
        });
        *guard = Some(handle.clone());
        handle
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

    /// Puts the bar at `origin` (global, y up) with `width`, on the display whose frame it is.
    fn put_bar(self: &Arc<Controls>, frame: Rect, origin: (f64, f64), width: f32) {
        let [lx, ly, ..] = local(&Rect::new(origin.0, origin.1, f64::from(width), f64::from(BAR_HEIGHT)), &frame);
        *self.placed.lock().unwrap_or_else(|e| e.into_inner()) = Some(Placed { frame, origin, width });
        self.bar().set_placement(Some(OverlayPlacement::Rect { x: lx, y: ly, width, height: BAR_HEIGHT }));
    }

    /// A button armed or disarmed: the bar takes its new width where it is, and an arming ends by
    /// itself after [`ARMED_FOR`]. UI thread.
    fn armed(self: &Arc<Controls>, width: f32, turn: Option<u64>) {
        let placed = *self.placed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = placed {
            self.put_bar(p.frame, p.origin, width);
        }
        if let Some(turn) = turn {
            let me = self.clone();
            std::thread::spawn(move || {
                std::thread::sleep(ARMED_FOR);
                me.bar().update(move |b, _| {
                    if b.arm_turn == turn && b.armed.is_some() {
                        b.arm(None);
                    }
                });
            });
        }
    }

    /// The background is dragged: the bar follows the pointer, and where it ends is remembered.
    /// The pointer is read on the screen where it can be (macOS, never in a scripted run, where a
    /// moving mouse must not turn a click into a drag); elsewhere the drag's travel is corrected
    /// by the window's own travel. UI thread.
    fn dragged(self: &Arc<Controls>, phase: rune::Phase, dx: f32, dy: f32) {
        let Some(placed) = *self.placed.lock().unwrap_or_else(|e| e.into_inner()) else { return };
        let mut dragging = self.dragging.lock().unwrap_or_else(|e| e.into_inner());
        if phase == rune::Phase::Down {
            *dragging = Some(Dragging { origin: placed.origin, pointer: self.recordings.screen_pointer(), moved: (0.0, 0.0) });
            return;
        }
        let Some(mut d) = *dragging else { return };
        let travel = match (d.pointer, self.recordings.screen_pointer()) {
            (Some(start), Some(now)) => (now.0 - start.0, now.1 - start.1),
            _ => (f64::from(dx + d.moved.0), -f64::from(dy + d.moved.1)),
        };
        let (w, h) = (f64::from(placed.width), f64::from(BAR_HEIGHT));
        let f = placed.frame;
        let x = (d.origin.0 + travel.0).max(f.min_x()).min(f.max_x() - w).round();
        let y = (d.origin.1 + travel.1).max(f.min_y()).min(f.max_y() - h).round();
        d.moved = ((x - d.origin.0) as f32, -(y - d.origin.1) as f32);
        *dragging = if phase == rune::Phase::Up { None } else { Some(d) };
        drop(dragging);
        if (x, y) != placed.origin {
            self.put_bar(f, (x, y), placed.width);
            *self.remembered.lock().unwrap_or_else(|e| e.into_inner()) = Some((x, y));
        }
    }

    /// Follows the recording's status (Swift `RecordingControls.update`). UI thread.
    fn apply(self: &Arc<Controls>, status: Status) {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(area) = status.area.filter(|_| status.phase != Phase::Idle) else {
            return self.tear_down();
        };
        let (display, frame, visible) = placement_for(&area);
        let first = self.shown_for.lock().unwrap_or_else(|e| e.into_inner()).replace(area) != Some(area);
        let bar = self.bar();
        bar.update(move |b, tx| b.follow(status, tx));
        if first {
            let width = bar_width_with(None, status.hears_microphone);
            let remembered = *self.remembered.lock().unwrap_or_else(|e| e.into_inner());
            let origin = bar_origin((f64::from(width), f64::from(BAR_HEIGHT)), &area, &visible, remembered);
            bar.set_display(display.clone());
            bar.update(|b, _| {
                b.armed = None;
            });
            self.put_bar(frame, origin, width);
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
            // The time on the bar and in the menu bar, four times a second while it runs; with a
            // microphone, the bar about 30 times a second for its level (Swift's meter timer).
            let me = self.clone();
            let per_tray = if status.hears_microphone { 8 } else { 1 };
            let tick = Duration::from_millis(if status.hears_microphone { 31 } else { 250 });
            std::thread::spawn(move || {
                let mut n = 0u32;
                while me.turn.load(Ordering::SeqCst) == turn {
                    std::thread::sleep(tick);
                    if me.turn.load(Ordering::SeqCst) != turn {
                        break;
                    }
                    let status = me.recordings.status();
                    me.bar().update(move |b, tx| b.follow(status, tx));
                    n += 1;
                    if n.is_multiple_of(per_tray) {
                        me.app.update(move |_, _| crate::tray::show_recording(status));
                    }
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
        self.placed.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.dragging.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.hide_countdown();
        if let Some(b) = self.bar.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            b.hide();
        }
        if let Some(d) = self.dim.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            d.hide();
        }
    }
}

/// Where the bar was last dragged to, kept while the app runs. Tests read it.
#[derive(Clone, Default)]
pub struct BarMemory(Arc<Mutex<Option<(f64, f64)>>>);

impl BarMemory {
    /// The bottom-left the user dragged the bar to, in global points (y up).
    pub fn origin(&self) -> Option<(f64, f64)> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Shows and hides the controls as `recordings` changes.
pub fn install(app: &mut rune::App<crate::Shell>, recordings: &Recordings) -> BarMemory {
    let memory = BarMemory::default();
    let controls = Arc::new(Controls {
        app: app.handle(),
        recordings: recordings.clone(),
        bar: Mutex::default(),
        countdown: Mutex::default(),
        dim: Mutex::default(),
        turn: AtomicU64::new(0),
        shown_for: Mutex::default(),
        placed: Mutex::default(),
        dragging: Mutex::default(),
        remembered: memory.0.clone(),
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
    memory
}

/// The bar alone, headless (`cornermark --recording-bar --snap x.png --scene bar-recording`).
/// Scenes: `bar-recording`, `bar-paused`, `bar-armed` (Restart waiting for its second click),
/// `bar-countdown`.
pub fn preview_app() -> rune::App<Bar> {
    type Scene = (&'static str, fn(&mut Bar));
    const SCENES: &[Scene] = &[
        ("bar-recording", |b| {
            b.show(Status { phase: Phase::Recording, seconds: 65.0, area: None, dims: false, hears_microphone: false, microphone: None })
        }),
        ("bar-paused", |b| {
            b.show(Status { phase: Phase::Paused, seconds: 65.0, area: None, dims: false, hears_microphone: false, microphone: None })
        }),
        ("bar-armed", |b| {
            b.show(Status { phase: Phase::Recording, seconds: 7.0, area: None, dims: false, hears_microphone: false, microphone: None });
            b.armed = Some(Armed::Restart);
        }),
        ("bar-countdown", |b| {
            b.show(Status {
                phase: Phase::CountingDown(3),
                seconds: 0.0,
                area: None,
                dims: false,
                hears_microphone: false,
                microphone: None,
            })
        }),
    ];
    cornermark_design::register_fonts();
    let spec = rune::AppSpec {
        families: cornermark_design::FAMILIES,
        scenes: SCENES,
        ..rune::AppSpec::new(
            "Recording controls",
            (bar_width(Some(Armed::Restart)), BAR_HEIGHT),
            || Bar::new(BarActions::default()),
            bar_view,
        )
    };
    rune::App::new(spec)
}
