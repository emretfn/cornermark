//! A short confirmation near the bottom of the pointer's display, gone after 1.6 s (Swift
//! `HUD`, `HUDView`). Never takes the pointer or the keys, never part of a capture.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cornermark_design::{Role, Theme, glyph, size, space, text as type_};
use rune::{
    AppHandle, Cx, DisplayTarget, El, KeyPolicy, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, ScreenEdge, Tx,
};

pub use crate::capture::output::Hud;

const SHOWN_FOR: Duration = Duration::from_millis(1600);
const MAX_WIDTH: f32 = 520.0;
const PADDING: f32 = space::S16;
const HEIGHT: f32 = size::CONTROL + space::S12;

/// How far above its display's bottom edge the HUD sits: 18% of the way up the display's visible
/// frame (above the Dock), as Swift places it. `frame` and `visible` are `[x, y, w, h]` in global
/// points, y up.
pub fn bottom_margin(frame: [f64; 4], visible: [f64; 4]) -> f32 {
    ((visible[1] - frame[1]) + visible[3] * 0.18) as f32
}

/// The HUD overlay's state.
#[derive(Debug, Default)]
pub struct HudView {
    pub hud: Option<Hud>,
}

pub fn view(s: &HudView, cx: &mut Cx<HudView>) -> El {
    let t = Theme::from_cx(cx).dark();
    let Some(hud) = &s.hud else { return rune::el() };
    let label = rune::text(hud.message.clone()).font(type_::BODY_STRONG).color(t.c(Role::TextPrimary)).truncate();
    rune::row()
        .key("hud")
        .label(hud.message.clone())
        .dir(if cornermark_l10n::is_right_to_left() { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .h(HEIGHT)
        .max_w(MAX_WIDTH)
        .px(PADDING)
        .gap(space::S8)
        .items_center()
        .radius(cornermark_design::radius::LG)
        .continuous_corners()
        .fill(t.c(Role::BgHud))
        .border(2.0, t.c(Role::Border))
        .motion(rune::Spring::NONE)
        .instant_changes()
        .child(glyph::glyph(hud.symbol, size::ICON_LARGE, t.c(Role::TextPrimary)))
        .child(label)
}

/// The app's HUD: one overlay, made the first time something is shown.
#[derive(Clone)]
pub struct Huds {
    app: AppHandle<crate::Shell>,
    overlay: Arc<Mutex<Option<OverlayHandle<HudView>>>>,
    shown: Arc<AtomicU64>,
    last: Arc<Mutex<Option<Hud>>>,
}

impl Huds {
    pub fn new(app: AppHandle<crate::Shell>) -> Huds {
        Huds { app, overlay: Arc::default(), shown: Arc::default(), last: Arc::default() }
    }

    /// The last message shown (Swift `HUD.lastMessage`).
    pub fn last(&self) -> Option<Hud> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Shows `hud`, replacing one still up. Any thread.
    pub fn show(&self, hud: Hud) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(hud.clone());
        // A scripted instance shows nothing on the developer's screen: the log says it instead.
        if crate::places::is_isolated() {
            crate::log::notice(&format!("hud {}", hud.message));
            return;
        }
        let overlay = self.overlay();
        let turn = self.shown.fetch_add(1, Ordering::SeqCst) + 1;
        let placed = overlay.clone();
        overlay.update(move |s, _: &mut Tx| {
            s.hud = Some(hud);
            // 18% of the way up the pointer's display (Swift `area.minY + area.height * 0.18`).
            let margin = match cornermark_platform::pointer_screen() {
                Some((frame, visible)) => bottom_margin(frame, visible),
                None => rune::displays().iter().find(|d| d.primary).map_or(120.0, |d| d.size.1 as f32 / d.scale as f32 * 0.18),
            };
            placed.set_placement(Some(OverlayPlacement::Edge { edge: ScreenEdge::Bottom, margin, align: rune::Align::Center, inset: 0.0 }));
            cornermark_platform::follow_current_desktop();
            placed.show();
        });
        let shown = self.shown.clone();
        std::thread::spawn(move || {
            std::thread::sleep(SHOWN_FOR);
            if shown.load(Ordering::SeqCst) == turn {
                overlay.hide();
            }
        });
    }

    fn overlay(&self) -> OverlayHandle<HudView> {
        let mut guard = self.overlay.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(|| {
                self.app.overlay(|| {
                    let spec = OverlaySpec::new("Cornermark HUD", (MAX_WIDTH, HEIGHT), view)
                        .options(OverlayOptions {
                            display: DisplayTarget::UnderPointer,
                            input: OverlayInput::None,
                            keys: KeyPolicy::None,
                            exclude_from_capture: true,
                            ..Default::default()
                        })
                        .sizing(rune::ContentSizing::Fit)
                        .max_size((MAX_WIDTH, HEIGHT))
                        .srgb_blend(true);
                    (spec, HudView::default())
                })
            })
            .clone()
    }
}
