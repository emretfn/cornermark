//! The Screen Recording permission window (Swift `PermissionWindowController`): shown when a
//! capture starts without the permission. It explains how to grant it; it asks the system for
//! nothing itself. Open System Settings goes to the Screen Recording pane; Quit quits.

use std::sync::OnceLock;

use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, Role, Theme, glyph, radius, size, space, text as type_};
use cornermark_l10n::tr;
use rune::{App, AppHandle, AppSpec, Cx, Direction, El, Tx, WindowHandle, col, el, row, text};

/// The window's key in headless runs (`--window permission`).
pub const KEY: &str = "permission";
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 400.0;
const TILE: f32 = 48.0;
const STEP: f32 = 20.0;

/// The window's state: which language it last drew in.
#[derive(Debug, Default)]
pub struct PermissionWindow {
    pub language_revision: u64,
    /// The buttons pressed, in order: `open`, `quit` (tests read it; the live window acts too).
    pub pressed: Vec<&'static str>,
}

/// The three steps (Swift `PermissionWindowController.steps`).
pub fn steps() -> [String; 3] {
    [
        tr("Open System Settings \u{2192} Privacy & Security \u{2192} Screen & System Audio Recording."),
        tr("Switch on Cornermark in the list. If it is missing, click + and add Cornermark.app."),
        tr("Quit and reopen Cornermark. macOS only applies the permission to a freshly launched app."),
    ]
}

fn wrapping(t: Theme, content: String, style: rune::TextStyle, role: Role) -> El {
    text(content).font(style).color(t.c(role)).wrap()
}

pub fn view(s: &PermissionWindow, cx: &mut Cx<PermissionWindow>) -> El {
    let _ = s.language_revision;
    let t = Theme::from_cx(cx);
    let rtl = cornermark_l10n::is_right_to_left();
    let tile = el().size(TILE, TILE).radius(radius::LG).continuous_corners().fill(t.c(Role::AccentSubtle)).center().child(glyph::glyph(
        "camera.viewfinder",
        size::ICON_LARGE + space::S8,
        t.c(Role::AccentText),
    ));
    let header = row()
        .gap(space::S12)
        .items_center()
        .child(tile)
        .child(wrapping(t, tr("Cornermark needs permission to record your screen"), type_::TITLE, Role::TextPrimary).grow(1.0));
    let intro = wrapping(
        t,
        tr("macOS blocks screenshots until you allow them. Cornermark captures on this Mac only, nothing leaves it."),
        type_::BODY,
        Role::TextSecondary,
    );
    let mut list = col().gap(space::S12);
    for (i, step) in steps().into_iter().enumerate() {
        let number = el()
            .size(STEP, STEP)
            .radius(STEP / 2.0)
            .fill(t.c(Role::BgControl))
            .center()
            .child(text(cornermark_l10n::current().format(i as i64 + 1)).font(type_::CAPTION_STRONG).color(t.c(Role::TextPrimary)));
        list = list
            .child(row().gap(space::S12).items_start().child(number).child(wrapping(t, step, type_::BODY, Role::TextPrimary).grow(1.0)));
    }
    let hint = wrapping(
        t,
        tr("After you switch it on, macOS asks you to quit Cornermark. Reopen it from Applications."),
        type_::CAPTION,
        Role::TextSecondary,
    );
    let buttons = row()
        .gap(space::S8)
        .child(el().grow(1.0))
        .child(Button::new(tr("Quit Cornermark")).variant(ButtonVariant::Ghost).build(t).key("permission.quit").on_press(
            |s: &mut PermissionWindow, tx: &mut Tx| {
                s.pressed.push("quit");
                if live() {
                    tx.quit();
                }
            },
        ))
        .child(
            Button::new(tr("Open System Settings"))
                .variant(ButtonVariant::Primary)
                .build(t)
                .key("permission.open")
                .default_button()
                .on_press(|s: &mut PermissionWindow, _: &mut Tx| {
                    s.pressed.push("open");
                    if live() {
                        crate::settings::system::System::open_privacy_pane(
                            &crate::settings::system::Live,
                            crate::settings::system::PrivacyPane::ScreenRecording,
                        );
                    }
                }),
        );
    col()
        .key("permission")
        .dir(if rtl { Direction::Rtl } else { Direction::Ltr })
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .padding(space::S24)
        .gap(space::S16)
        .child(header)
        .child(intro)
        .child(list)
        .child(el().h(space::S8))
        .child(hint)
        .child(el().h(space::S8))
        .child(buttons)
}

fn title() -> String {
    tr("Screen Recording Permission")
}

/// The window alone (headless runs and tests).
pub fn app() -> App<PermissionWindow> {
    cornermark_design::register_fonts();
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        ..AppSpec::new("Screen Recording Permission", (WIDTH, HEIGHT), init, view)
    })
    .window_options(rune::WindowOptions::default().resizable(false));
    let handle = app.handle();
    cornermark_l10n::on_change(move |_| {
        let revision = cornermark_l10n::revision();
        handle.update(move |s, tx| {
            s.language_revision = revision;
            tx.set_title(title());
        });
    })
    .forever();
    app.handle().update(|_, tx| tx.set_title(title()));
    app
}

fn init() -> PermissionWindow {
    PermissionWindow { language_revision: cornermark_l10n::revision(), pressed: Vec::new() }
}

static WINDOW: OnceLock<(AppHandle<PermissionWindow>, WindowHandle)> = OnceLock::new();

fn live() -> bool {
    WINDOW.get().is_some()
}

/// Adds the window to the running app, hidden until [`open`].
pub(crate) fn install<S: 'static>(app: &mut App<S>) {
    let handles = app.window(rune::WindowSpec::from_app(KEY, self::app().windowless()));
    WINDOW.set(handles).ok();
}

/// Shows the window in front (Swift `showPermissionWindow`). False when the app has none.
pub fn open() -> bool {
    let Some((app, _)) = WINDOW.get() else { return false };
    app.open();
    true
}
