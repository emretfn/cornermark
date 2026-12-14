//! The live menu panel: a prewarmed, non-activating overlay that takes keys on demand, opened by
//! the tray item and closed when it loses focus (Swift `MenuPanelController`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{AppHandle, DisplayTarget, KeyPolicy, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, Tray};

use crate::Shell;
use crate::menu::model::{MenuPanelModel, PanelInputs, PanelItem};
use crate::menu::{self, Host, MenuPanel, placement, view};

static PANEL: OnceLock<OverlayHandle<MenuPanel>> = OnceLock::new();
static SHELL: OnceLock<AppHandle<Shell>> = OnceLock::new();
pub(crate) static TRAY: Mutex<Option<Tray>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);
static CLOSED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// A click on the status item can take focus from the panel a moment before it reaches the item;
/// that click closes the panel and must not open it again.
const REOPEN_GUARD: Duration = Duration::from_millis(200);

fn with_tray(f: impl FnOnce(&Tray)) {
    if let Ok(guard) = TRAY.lock()
        && let Some(t) = guard.as_ref()
    {
        f(t);
    }
}

/// Adds the panel overlay to `app`. Call before `run`.
pub(crate) fn install(app: &mut rune::App<Shell>) {
    let size = view::overlay_size(&MenuPanelModel::make(&PanelInputs::default(), &|_| String::new()));
    let spec = OverlaySpec::new("Cornermark", size, view::view)
        .options(OverlayOptions {
            display: DisplayTarget::Primary,
            placement: Some(OverlayPlacement::Rect { x: 0.0, y: 0.0, width: size.0, height: size.1 }),
            // Only the panel takes the pointer; its shadow margin passes clicks on.
            input: OverlayInput::Regions,
            // Keys without activating the app, so the app in front keeps its focus.
            keys: KeyPolicy::OnDemand,
            // Never part of a screenshot or a screen recording (Swift `sharingType = .none`).
            exclude_from_capture: true,
            prewarm: true,
            ..Default::default()
        })
        .srgb_blend(true)
        .on_key(menu::on_key)
        .on_focus(|s, focused, _| {
            if !focused {
                *CLOSED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                s.close();
            }
        });
    let mut panel = MenuPanel::new(Host { activate: Some(run_item), close: Some(hide) });
    panel.date_text = crate::history::model::menu_date_text;
    panel.thumbnail = crate::history::live::thumbnail;
    let handle = app.overlay(spec, panel);
    let follower = handle.clone();
    cornermark_l10n::on_change(move |_| follower.update(|s, _| s.follow_language())).forever();
    PANEL.set(handle).ok();
    SHELL.set(app.handle()).ok();
}

/// What the tray item's click does: open the panel, or close it when open.
pub(crate) fn toggle() {
    if OPEN.load(Ordering::Acquire) {
        if let Some(p) = PANEL.get() {
            p.update(|s, _| s.close());
        }
        return;
    }
    let recently = CLOSED_AT.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if !recently {
        show();
    }
}

fn show() {
    let Some(panel) = PANEL.get() else { return };
    let Some(shell) = SHELL.get() else { return };
    OPEN.store(true, Ordering::Release);
    let panel = panel.clone();
    // The inputs live in the shell's state; read them there, then open the panel on them.
    shell.update(move |s, _| {
        let inputs = s.panel_inputs();
        let size = view::overlay_size(&MenuPanelModel::make(&inputs, &|_| String::new()));
        let (display, [x, y, w, h]) = frame(size);
        panel.update(move |p, _| p.open(inputs));
        if let Some(d) = display {
            panel.set_display(d);
        }
        panel.set_placement(Some(OverlayPlacement::Rect { x, y, width: w, height: h }));
        // Swift opens the panel without animation.
        cornermark_platform::follow_current_desktop();
        panel.show();
        panel.request_keys();
        with_tray(|t| t.set_highlighted(true));
    });
}

/// Shows changed inputs in the panel while it is open (an update found while it shows).
pub(crate) fn refresh(inputs: PanelInputs) {
    if OPEN.load(Ordering::Acquire)
        && let Some(p) = PANEL.get()
    {
        p.update(move |s, _| s.refresh(inputs));
    }
}

/// Draws the open panel again (a recent capture's thumbnail arrived).
pub(crate) fn redraw() {
    if OPEN.load(Ordering::Acquire)
        && let Some(p) = PANEL.get()
    {
        p.update(|_, _| {});
    }
}

/// The panel's host `close`: hides the overlay.
fn hide() {
    if !OPEN.swap(false, Ordering::AcqRel) {
        return;
    }
    if let Some(p) = PANEL.get() {
        p.release_keys();
        p.hide();
    }
    with_tray(|t| t.set_highlighted(false));
}

/// The panel's host `activate`: runs the item on the shell's next turn, once the panel is gone.
fn run_item(item: PanelItem) {
    if let Some(shell) = SHELL.get() {
        shell.update(move |s, tx| s.perform(item, tx));
    }
}

/// Where the panel opens: the display the tray item is on, and the rect on it in points from its
/// top-left. The overlay is the panel plus its shadow margin.
fn frame(size: (f32, f32)) -> (Option<DisplayTarget>, [f32; 4]) {
    let m = view::metrics::SHADOW_MARGIN;
    let panel = (size.0 - 2.0 * m, size.1 - 2.0 * m);
    let mut icon = None;
    with_tray(|t| icon = t.rect());
    let icon = icon.filter(|r| r[2] > 0 && r[3] > 0);
    let displays = rune::displays();
    let contains = |d: &rune::Display, [x, y, w, h]: [i32; 4]| {
        let (cx, cy) = (x + w / 2, y + h / 2);
        cx >= d.position.0 && cy >= d.position.1 && cx < d.position.0 + d.size.0 as i32 && cy < d.position.1 + d.size.1 as i32
    };
    let Some(d) = icon.and_then(|r| displays.iter().find(|d| contains(d, r))).or_else(|| displays.iter().find(|d| d.primary)) else {
        return (None, [200.0, 30.0, size.0, size.1]);
    };
    let scale = d.scale.max(1.0) as f32;
    let (ox, oy) = (d.position.0 as f32, d.position.1 as f32);
    let local = |x: i32, y: i32, w: u32, h: u32| [(x as f32 - ox) / scale, (y as f32 - oy) / scale, w as f32 / scale, h as f32 / scale];
    let ((wx, wy), (ww, wh)) = d.work_area();
    let work = local(wx, wy, ww, wh);
    let icon = icon.map(|[x, y, w, h]| local(x, y, w as u32, h as u32));
    let [x, y, _, _] = if cornermark_platform::TRAY.in_menu_bar {
        // Without an icon rect, under the far end of the menu bar.
        let button = icon.unwrap_or([work[0] + work[2] - placement::MARGIN, work[1] - placement::GAP, 0.0, 0.0]);
        placement::menu_bar_frame(panel, button, work)
    } else {
        placement::tray_frame(panel, local(d.position.0, d.position.1, d.size.0, d.size.1), work, icon)
    };
    (d.id.clone().map(DisplayTarget::Id), [x - m, y - m, size.0, size.1])
}
