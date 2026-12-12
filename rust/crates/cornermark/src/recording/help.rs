//! "What is a project recording?" (Swift `RecordingHelpWindow`): the small window the recording
//! panel's help button opens. What a project recording is, a sketch of the editor it opens in, and
//! one button to close it. It sits above the capture overlay and takes the keyboard while it is
//! open: Return and Escape close it instead of reaching the selection, and closing gives the keys
//! back to the overlay (Swift `showHelp`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cornermark_design::Srgb;
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, Role, Theme, glyph, radius, space, text as type_};
use cornermark_l10n::tr;
use rune::{
    Color, Cx, DisplayTarget, El, Key, KeyEvent, KeyPolicy, OverlayHandle, OverlayInput, OverlayLevel, OverlayOptions, OverlayPlacement,
    OverlaySpec, Tx, col, el, text,
};

/// The window's name in headless scripts.
pub const NAME: &str = "recording-help";
const WIDTH: f32 = 440.0;
/// Room for the title bar Swift's panel keeps above the title.
const TITLE_BAR: f32 = 28.0;
/// About the height the content takes in English, to centre the window before it is laid out.
const ESTIMATED_HEIGHT: f32 = 470.0;

static OPENED: AtomicUsize = AtomicUsize::new(0);
static CLOSED: AtomicUsize = AtomicUsize::new(0);

/// How often the window opened and closed in this process (tests).
pub fn counts() -> (usize, usize) {
    (OPENED.load(Ordering::SeqCst), CLOSED.load(Ordering::SeqCst))
}

pub fn title() -> String {
    tr("What is a project recording?")
}

pub fn body() -> String {
    tr(
        "Record Project keeps your recording editable. After you stop, you can add zooms, change the cursor, add click effects, move or resize the camera, and adjust the sound. Export a video when it looks right.",
    )
}

/// The window's state.
#[derive(Default)]
pub struct HelpView {
    pub on_close: Option<Arc<dyn Fn() + Send + Sync>>,
}

fn close(s: &mut HelpView) {
    CLOSED.fetch_add(1, Ordering::SeqCst);
    if let Some(f) = &s.on_close {
        f();
    }
}

/// Return and Escape close it (Swift: the Close button is the default button, `cancelOperation`).
pub fn on_key(s: &mut HelpView, e: &KeyEvent, _: &mut Tx) -> bool {
    if matches!(e.key, Key::Escape | Key::Enter) && !(e.mods.cmd || e.mods.ctrl || e.mods.alt) {
        close(s);
        return true;
    }
    false
}

fn rgba(r: f64, g: f64, b: f64, a: f64) -> Color {
    Srgb { r, g, b, a }.to_rune()
}

fn rgb(r: f64, g: f64, b: f64) -> Color {
    rgba(r, g, b, 1.0)
}

fn block(x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) -> El {
    el().absolute(x, y).size(w, h).radius(r).fill(color)
}

/// A sketch of the video editor drawn from Cornermark's own pieces (Swift
/// `RecordingHelpIllustration`): a preview with a zoom frame, the pointer, a click ring and the
/// camera bubble over a made-up page, and below it the zoom lane, the clip strip and the sound.
/// It pictures the editor, whose timeline runs left to right, so it is never mirrored.
pub fn illustration(t: Theme, width: f32) -> El {
    let height = (width * 0.5).round();
    let pad = space::S12;
    let timeline = 54.0;
    let (pw, ph) = (width - 2.0 * pad, height - 2.0 * pad - timeline - space::S8);
    let mut card = el()
        .size(width, height)
        .radius(radius::LG)
        .continuous_corners()
        .fill(t.c(Role::BgCanvas))
        .border(1.0, t.c(Role::BorderSubtle))
        .dir(rune::Direction::Ltr)
        .label(tr(
            "The video editor: a zoom on part of the recording, the pointer and a click ring, the camera bubble, and the zoom, clip and sound lanes",
        ));
    // The preview: a made-up page on a backdrop. It is content, so it keeps its colours in both appearances.
    card = card.child(block(pad, pad, pw, ph, radius::MD, rgb(0.29, 0.34, 0.35)));
    let (px, py, pgw, pgh) = (pad + pw * 0.12, pad + ph * 0.12, pw * 0.76, ph * 0.76);
    card = card.child(block(px, py, pgw, pgh, radius::SM, rgb(0.97, 0.97, 0.95)));
    let ink = rgb(0.80, 0.81, 0.79);
    card = card.child(block(px, py, pgw, 12.0, radius::SM, ink));
    card = card.child(block(px, py + 12.0, pgw * 0.24, pgh - 12.0, 0.0, rgb(0.90, 0.91, 0.89)));
    let (tx, ty, tw, th) = (px + pgw * 0.30, py + 22.0, pgw * 0.62, pgh - 32.0);
    for (i, w) in [0.9f32, 0.7, 0.8, 0.5].iter().enumerate() {
        card = card.child(block(tx, ty + i as f32 * 9.0, tw * w, 4.0, 2.0, ink));
    }
    let (kx, ky, kw, kh) = (tx, ty + 40.0, tw * 0.42, (th - 40.0).max(8.0));
    card = card.child(block(kx, ky, kw, kh, radius::XS, rgb(0.84, 0.89, 0.62)));
    // The zoom's frame, as the editor draws one over a recording.
    card = card
        .child(el().absolute(kx - 9.0, ky - 7.0).size(kw + 18.0, kh + 14.0).radius(radius::XS + 1.0).border(2.0, t.c(Role::SelectionHalo)));
    card =
        card.child(el().absolute(kx - 8.0, ky - 6.0).size(kw + 16.0, kh + 12.0).radius(radius::XS).border(1.5, t.c(Role::SelectionStroke)));
    let (cx, cy) = (kx + kw / 2.0 + 6.0, ky + kh / 2.0 + 2.0);
    card = card.child(
        el().absolute(cx - 11.0, cy - 11.0)
            .size(22.0, 22.0)
            .radius(11.0)
            .fill(rgba(0.98, 0.84, 0.20, 0.35))
            .border(1.5, rgb(0.85, 0.66, 0.05)),
    );
    card = card.child(el().absolute(cx - 2.0, cy - 2.0).child(glyph::glyph("cursorarrow", 18.0, Color::BLACK)));
    // The camera bubble in the corner.
    let d = ph * 0.34;
    let (bx, by) = (pad + pw - d - 10.0, pad + ph - d - 10.0);
    card = card.child(
        el().absolute(bx, by)
            .size(d, d)
            .radius(d / 2.0)
            .fill(rgb(0.30, 0.34, 0.40))
            .border(2.0, rgba(1.0, 1.0, 1.0, 0.85))
            .clip_rounded(d / 2.0)
            .child(block(d * 0.33, d * 0.22, d * 0.34, d * 0.34, d * 0.17, rgb(0.72, 0.75, 0.80)))
            .child(block(d * 0.18, d * 0.62, d * 0.64, d * 0.6, d * 0.3, rgb(0.72, 0.75, 0.80))),
    );
    // The lanes: zooms, the clip with its pictures, the sound.
    let top = pad + ph + space::S8;
    let lane = 14.0;
    card = card.child(block(pad, top, pw, lane, radius::XS, t.c(Role::BgControl)));
    let zoom = block(pad + pw * 0.34, top, pw * 0.22, lane, radius::XS, t.c(Role::BgControlActive))
        .border(1.0, t.c(Role::BorderStrong))
        .child(el().absolute(2.0, 0.0).size(lane, lane).center().child(glyph::glyph("plus.magnifyingglass", 9.0, t.c(Role::TextPrimary))));
    card = card.child(zoom);
    let clip_top = top + lane + 4.0;
    let tones: [(f64, f64, f64); 5] = [(0.36, 0.42, 0.40), (0.90, 0.91, 0.89), (0.84, 0.89, 0.62), (0.90, 0.91, 0.89), (0.30, 0.34, 0.40)];
    let slot = pw / (tones.len() * 2) as f32;
    let mut strip = el().absolute(pad, clip_top).size(pw, lane + 4.0).radius(radius::XS).clip_rounded(radius::XS);
    for i in 0..tones.len() * 2 {
        let (r, g, b) = tones[i / 2];
        strip = strip.child(block(i as f32 * slot, 0.0, slot - 1.0, lane + 4.0, 0.0, rgb(r, g, b)));
    }
    card = card.child(strip);
    let sound_top = clip_top + lane + 4.0 + 4.0;
    let sound_height = (pad + ph + space::S8 + timeline - sound_top).max(4.0);
    let bars = (pw / 4.0) as usize;
    for i in 0..bars {
        let phase = i as f64 / bars as f64;
        let level = 0.25 + 0.75 * ((phase * 19.0).sin() * (phase * 7.0).cos()).abs();
        let h = (sound_height * level as f32).max(2.0);
        card = card.child(block(pad + i as f32 * 4.0, sound_top + (sound_height - h) / 2.0, 2.0, h, 1.0, t.c(Role::TextSecondary)));
    }
    card.child(block(pad + pw * 0.45 - 1.0, top - 2.0, 2.0, timeline + 2.0, 0.0, t.c(Role::BgInverse)))
}

pub fn view(_: &HelpView, cx: &mut Cx<HelpView>) -> El {
    let t = Theme::from_cx(cx);
    let rtl = cornermark_l10n::is_right_to_left();
    let inner = WIDTH - 2.0 * space::S24;
    let close_button = Button::new(tr("Close"))
        .variant(ButtonVariant::Primary)
        .build(t)
        .key("cornermark.record.help.close")
        .default_button()
        .min_w(120.0)
        .on_press(|s: &mut HelpView, _: &mut Tx| close(s));
    col()
        .key("cornermark.record.help.window")
        .dir(if rtl { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .w(WIDTH)
        .fill(t.c(Role::BgWindow))
        .radius(radius::LG)
        .continuous_corners()
        .border(1.0, t.c(Role::Border))
        .hit()
        .padding(space::S24)
        .pt(TITLE_BAR)
        .gap(space::S8)
        .items_center()
        .child(
            text(title())
                .key("cornermark.record.help.title")
                .font(type_::TITLE)
                .color(t.c(Role::TextPrimary))
                .wrap()
                .align(rune::Align::Center)
                .w(inner),
        )
        .child(
            text(body())
                .key("cornermark.record.help.body")
                .font(type_::BODY)
                .color(t.c(Role::TextSecondary))
                .wrap()
                .align(rune::Align::Center)
                .w(inner),
        )
        .child(el().h(space::S24 - space::S8))
        .child(illustration(t, inner))
        .child(el().h(space::S24 - space::S8))
        .child(close_button)
}

/// The window, made once, hidden until the help button opens it.
pub struct RecordingHelp {
    app: rune::AppHandle<crate::Shell>,
    overlay: Mutex<Option<OverlayHandle<HelpView>>>,
    /// Gives the keyboard back to the capture overlay.
    on_close: Arc<dyn Fn() + Send + Sync>,
}

impl RecordingHelp {
    pub fn new(app: rune::AppHandle<crate::Shell>, on_close: Arc<dyn Fn() + Send + Sync>) -> Arc<RecordingHelp> {
        Arc::new(RecordingHelp { app, overlay: Mutex::default(), on_close })
    }

    fn overlay(self: &Arc<RecordingHelp>) -> OverlayHandle<HelpView> {
        let mut guard = self.overlay.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(o) = guard.as_ref() {
            return o.clone();
        }
        let me = Arc::downgrade(self);
        let on_close: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Some(me) = me.upgrade() {
                me.hide();
            }
        });
        let handle = self.app.overlay(move || {
            let spec = OverlaySpec::new(NAME, (WIDTH, ESTIMATED_HEIGHT), view)
                .options(OverlayOptions {
                    display: DisplayTarget::UnderPointer,
                    input: OverlayInput::Regions,
                    keys: KeyPolicy::OnDemand,
                    level: OverlayLevel::AboveOverlays,
                    exclude_from_capture: true,
                    ..Default::default()
                })
                .sizing(rune::ContentSizing::Fit)
                .max_size((WIDTH, 720.0))
                .srgb_blend(true)
                .on_key(on_key);
            (spec, HelpView { on_close: Some(on_close) })
        });
        // One level above the capture overlay (Swift `overlay.rawValue + 1`).
        handle.set_macos_level(28);
        *guard = Some(handle.clone());
        handle
    }

    /// Opens it in the middle of the visible part of the pointer's display, in front, with the keys.
    pub fn show(self: &Arc<RecordingHelp>) {
        OPENED.fetch_add(1, Ordering::SeqCst);
        eprintln!("cornermark: recording help shown");
        let overlay = self.overlay();
        let (x, y) = match cornermark_platform::pointer_screen() {
            // Global points, y up: the visible frame's centre in the display's own top-left points.
            Some((frame, visible)) => {
                ((visible[0] - frame[0] + visible[2] / 2.0) as f32, ((frame[1] + frame[3]) - (visible[1] + visible[3] / 2.0)) as f32)
            }
            None => rune::displays()
                .iter()
                .find(|d| d.primary)
                .map_or((640.0, 400.0), |d| (d.size.0 as f32 / d.scale as f32 / 2.0, d.size.1 as f32 / d.scale as f32 / 2.0)),
        };
        overlay.set_placement(Some(OverlayPlacement::Rect {
            x: x - WIDTH / 2.0,
            y: y - ESTIMATED_HEIGHT / 2.0,
            width: WIDTH,
            height: ESTIMATED_HEIGHT,
        }));
        overlay.show();
        overlay.request_keys();
    }

    pub fn hide(&self) {
        if let Some(o) = self.overlay.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            o.hide();
        }
        (self.on_close)();
    }
}
