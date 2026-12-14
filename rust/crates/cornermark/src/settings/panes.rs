//! The eight panes (Swift `GeneralPane` … `PermissionsPane`, `AudioPane`, `CameraPane`). Every
//! control is keyed with its Swift accessibility identifier and named for screen readers by its
//! row's title, as Swift's `FormRow` does.

use cornermark_design::glyph::glyph;
use cornermark_design::look::{ButtonVariant, IconTone};
use cornermark_design::{
    Button, Checkbox, ComponentSize, IconButton, KeyCaps, Role, Segments, Select, SelectItem, Srgb, Theme, key_label, radius, size, space,
    text as type_,
};
use cornermark_l10n::{Language, tr, tr_args, tr_ctx, tr_plural, tr_plural_args};
use cornermark_platform::SUPPORTS;
use rune::{Cx, El, Tx, el, text};

use super::editor_keys;
use super::form::{Caption, Group, Row, hstack, metrics, page as form_page, row_of};
use super::recorder::{Phase, modifier_hint, waiting_prompt};
use super::system::{Access, PrivacyPane, Request};
use super::window::{HotKeyStatus, Pane, SettingsWindow};
use super::*;
use crate::actions::{self, ActionId, HotKey, KeyLabels};

type W = SettingsWindow;

/// The selected pane's page.
pub(crate) fn page(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> El {
    let groups = match s.pane {
        Pane::General => general(s, v, t, cx),
        Pane::Shortcuts => shortcuts(s, v, t),
        Pane::QuickAccess => quick_access(s, v, t, cx),
        Pane::Capture => capture(v, t),
        Pane::Recording => recording(s, v, t, cx),
        Pane::Audio => audio(s, v, t, cx),
        Pane::Camera => camera(s, v, t, cx),
        Pane::Permissions => permissions(s, t),
    };
    form_page(t, s.pane.id(), s.pane.title(), groups)
}

// MARK: Controls

/// The design system's checkbox with no title of its own: the row's title names it.
fn checkbox(t: Theme, key: &str, name: &str, on: bool, enabled: bool, set: fn(&mut Settings, bool)) -> El {
    Checkbox::new("", on).disabled(!enabled).build(t).key(key).label(name).on_press(move |s: &mut W, tx: &mut Tx| {
        s.change(|v| set(v, !on));
        tx.instant();
    })
}

/// A popup: its items' titles, the picked one, and what picking does (Swift `Form.popup`).
#[allow(clippy::too_many_arguments)]
fn popup(
    s: &W,
    cx: &Cx<W>,
    t: Theme,
    key: &'static str,
    name: &str,
    items: Vec<SelectItem>,
    selected: usize,
    enabled: bool,
    pick: impl Fn(&mut W, usize) + Clone + 'static,
) -> El {
    let state = s.menus.get(key).cloned().unwrap_or_default();
    let width = popup_width(&items);
    Select::new(key, name, items, selected)
        .width(width)
        .state(&state)
        .place_in(cx)
        .in_layer(super::window::MENU_LAYER)
        .disabled(!enabled)
        .build(
            t,
            move |s: &mut W| s.menu(key),
            move |s: &mut W, i, tx: &mut Tx| {
                pick(s, i);
                tx.instant();
            },
        )
}

/// As wide as its widest item, as an `NSPopUpButton` sizes itself: the title, the swatch, the
/// chevron and the field's padding.
fn popup_width(items: &[SelectItem]) -> f32 {
    let widest = items
        .iter()
        .filter_map(|i| match i {
            SelectItem::Item { title, swatch, .. } => {
                let text = rune::text::measure(title, &[], type_::LABEL, None).0;
                Some(text + if swatch.is_some() { size::ICON_SMALL + space::S6 } else { 0.0 })
            }
            _ => None,
        })
        .fold(0.0, f32::max);
    (widest + 2.0 * space::S8 + space::S6 + size::ICON_SMALL).ceil()
}

fn titles(items: impl IntoIterator<Item = String>) -> Vec<SelectItem> {
    items.into_iter().map(SelectItem::new).collect()
}

fn small_button(t: Theme, key: &str, title: String, variant: ButtonVariant, action: fn(&mut W, &mut Tx)) -> El {
    Button::new(title.clone()).variant(variant).size(ComponentSize::Small).build(t).key(key).label(title).on_press(action)
}

/// A dot in a status colour (Swift `StatusDot`).
fn status_dot(t: Theme, role: Role) -> El {
    el().size(size::ICON, size::ICON).center().a11y_hidden().child(glyph("circle.fill", size::ICON_SMALL - 4.0, t.c(role)))
}

fn status_text(t: Theme, key: &str, words: String, role: Role) -> El {
    text(words).key(key).font(type_::BODY_STRONG).color(t.c(role))
}

/// A value and a pair of arrows that step it within `range` (Swift `Form.stepper`).
fn stepper(t: Theme, key: &'static str, name: &str, value: i64, shown: String, range: (i64, i64), set: fn(&mut Settings, i64)) -> El {
    let value_key = format!("{key}.value");
    let arrow = |symbol: &'static str, label: String, to: i64, enabled: bool| {
        IconButton::new(symbol, label)
            .size(ComponentSize::Small)
            .tone(IconTone::Plain)
            .disabled(!enabled)
            .build(t)
            .key(format!("{key}.{}", if symbol == "chevron.up" { "up" } else { "down" }))
            .on_press(move |s: &mut W, tx: &mut Tx| {
                s.change(|v| set(v, to));
                tx.instant();
            })
    };
    hstack(
        space::S8,
        [
            text(shown.clone())
                .key(value_key)
                .font(type_::BODY_STRONG)
                .color(t.c(Role::TextPrimary))
                .w(metrics::STEPPER_VALUE_WIDTH)
                .align(rune::Align::End),
            el().key(key).role("spin-button").label(name).a11y_value(shown).child(hstack(
                0.0,
                [
                    arrow("chevron.down", tr("Down Arrow"), value - 1, value > range.0),
                    arrow("chevron.up", tr("Up Arrow"), value + 1, value < range.1),
                ],
            )),
        ],
    )
}

// MARK: General

fn general(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> Vec<Group> {
    // "System" first, then every language by its own name, never translated.
    let mut languages = vec![SelectItem::new(tr("System")), SelectItem::Separator];
    languages.extend(Language::ALL.iter().map(|l| SelectItem::new(l.native_name())));
    let language_index = v.language.and_then(|l| Language::ALL.iter().position(|x| *x == l)).map_or(0, |i| i + 2);
    let language = popup(s, cx, t, "general.language", &tr("Language"), languages, language_index, true, |s, i| {
        let picked = i.checked_sub(2).and_then(|i| Language::ALL.get(i).copied());
        s.change(|v| v.language = picked);
    });

    let login_note = s.login_error.clone().map(|e| Caption::new(e).role(Role::DangerText).key("general.launchAtLogin.note"));
    let after = [
        (AfterCapture::SHOW_OVERLAY, tr("Show Quick Access overlay"), "general.after.showOverlay"),
        (AfterCapture::COPY, tr("Copy to clipboard"), "general.after.copy"),
        (AfterCapture::SAVE, tr("Save to folder"), "general.after.save"),
        (AfterCapture::OPEN_EDITOR, tr("Open in editor"), "general.after.openEditor"),
    ];
    let after_rows = after
        .into_iter()
        .map(|(flag, title, key)| {
            let on = v.after_capture.contains(flag);
            let control = Checkbox::new("", on).build(t).key(key).label(title.clone()).on_press(move |s: &mut W, tx: &mut Tx| {
                s.change(|v| v.after_capture.set(flag, !on));
                tx.instant();
            });
            row_of(title, None, control)
        })
        .collect();

    let folder = match &v.save_folder {
        Some(f) => super::model::expand_tilde(f),
        None => s.system.default_save_folder().display().to_string(),
    };
    let folder_buttons = hstack(
        space::S8,
        [
            small_button(t, "general.resetFolder", tr("Use Desktop"), ButtonVariant::Ghost, |s, tx| {
                s.change(|v| v.save_folder = None);
                tx.instant();
            }),
            small_button(t, "general.chooseFolder", tr("Choose\u{2026}"), ButtonVariant::Secondary, |s, tx| {
                if let Some(path) = s.system.pick_folder() {
                    s.change(|v| v.save_folder = Some(path.display().to_string()));
                }
                tx.instant();
            }),
        ],
    );
    let formats = titles(SaveFormat::ALL.iter().map(|f| if *f == SaveFormat::Jpeg { "JPEG" } else { "PNG" }.to_owned()));
    let format = popup(s, cx, t, "general.format", &tr("Format"), formats, v.image_format.index(), true, |s, i| {
        s.change(|v| v.image_format = SaveFormat::ALL[i]);
    });
    let version_note = match s.system.version() {
        Some(version) => tr_args(
            "Version {version}. Checks GitHub at launch and once a day, and sends no personal data.",
            &[("version", version.into())],
        ),
        None => tr("Checks GitHub at launch and once a day, and sends no personal data."),
    };

    [
        Some(Group::new(vec![row_of(tr("Language"), None, language)])),
        Some(Group::titled(
            tr("Startup"),
            vec![row_of(
                tr("Launch Cornermark at login"),
                login_note,
                checkbox(t, "general.launchAtLogin", &tr("Launch Cornermark at login"), v.launch_at_login, true, |v, on| {
                    v.launch_at_login = on
                }),
            )],
        )),
        Some(Group::titled(tr("After capture"), after_rows)),
        Some(
            Group::titled(
                tr("Save"),
                vec![
                    Row {
                        title: tr("Save folder"),
                        caption: Some(Caption::new(folder).key("general.folder").truncate_middle()),
                        control: Some(folder_buttons),
                    },
                    row_of(tr("Format"), None, format),
                ],
            )
            .footer(tr_args("Files are named {pattern}", &[("pattern", "Cornermark YYYY-MM-DD at HH.MM.SS.png".into())])),
        ),
        // Windows has no capture sound: the setting is hidden there.
        SUPPORTS.capture_sound.then(|| {
            Group::titled(
                tr("Feedback"),
                vec![row_of(
                    tr("Play a sound after capture"),
                    None,
                    checkbox(t, "general.sound", &tr("Play a sound after capture"), v.play_sound, true, |v, on| v.play_sound = on),
                )],
            )
        }),
        Some(Group::titled(
            tr("Updates"),
            vec![row_of(
                tr("Check for updates automatically"),
                Some(Caption::new(version_note)),
                checkbox(
                    t,
                    "general.checkForUpdates",
                    &tr("Check for updates automatically"),
                    v.check_for_updates_automatically,
                    true,
                    |v, on| v.check_for_updates_automatically = on,
                ),
            )],
        )),
    ]
    .into_iter()
    .flatten()
    .collect()
}

// MARK: Shortcuts

/// The actions with a global shortcut to edit: those the menu lists, except Quit.
pub fn editable_actions() -> Vec<ActionId> {
    actions::specs().iter().filter(|s| s.menu_group.is_some() && s.id != ActionId::Quit).map(|s| s.id).collect()
}

/// A recorded shortcut, or `None` to switch it off (Swift `ShortcutsPane` recorder `onChange`).
pub(crate) fn set_shortcut(s: &mut W, id: ActionId, key: Option<HotKey>) {
    s.change(|v| {
        v.disabled_shortcuts.remove(id.raw());
        match key {
            Some(k) => {
                v.custom_shortcuts.insert(id.raw().to_owned(), k);
            }
            None => {
                v.custom_shortcuts.remove(id.raw());
                v.disabled_shortcuts.insert(id.raw().to_owned());
            }
        }
    });
}

fn shortcuts(s: &W, v: &Settings, t: Theme) -> Vec<Group> {
    let labels = KeyLabels::CURRENT;
    let shortcuts = v.shortcuts();
    let mut rows = Vec::new();
    for id in editable_actions() {
        let title = actions::spec(id).title();
        let key = shortcuts.hot_key(id);
        let reset = IconButton::new("arrow.counterclockwise", tr("Reset"))
            .size(ComponentSize::Small)
            .tone(IconTone::Plain)
            .build(t)
            .key(format!("shortcutReset.{}", id.raw()))
            .on_press(move |s: &mut W, tx: &mut Tx| {
                s.recorder.stop();
                s.change(|v| {
                    v.custom_shortcuts.remove(id.raw());
                    v.disabled_shortcuts.remove(id.raw());
                });
                tx.instant();
            });
        let (status, role) = match s.hot_key_status(id) {
            HotKeyStatus::Registered => (tr("Active"), Role::TextSecondary),
            HotKeyStatus::Unassigned => (tr("Off"), Role::TextSecondary),
            HotKeyStatus::Failed(why) => (tr_args("Not working: {reason}", &[("reason", why.into())]), Role::DangerText),
        };
        rows.push(row_of(
            title.clone(),
            Some(Caption::new(status).role(role).key(format!("shortcutStatus.{}", id.raw()))),
            hstack(space::S8, [reset, recorder_view(s, t, id, &title, key, labels)]),
        ));
    }
    let anywhere = if crate::actions::KeyLabels::windows_wording() { tr("Anywhere on your PC") } else { tr("Anywhere on your Mac") };
    let mut groups = vec![Group::titled(anywhere, rows)];
    for group in editor_keys::Group::ALL {
        let rows = editor_keys::ALL
            .iter()
            .filter(|k| k.group() == group)
            .map(|k| {
                let caps = KeyCaps::new(k.keys.iter().map(|c| c.display()))
                    .spoken(k.keys.iter().map(|c| c.spoken()))
                    .build(t)
                    .key(format!("editorShortcut.{}", k.command));
                row_of(k.title(), k.note().map(Caption::new), caps)
            })
            .collect();
        let mut g = Group::titled(group.title(), rows);
        if group == editor_keys::Group::File {
            g = g.footer(tr("These keys work while a video editor window is in front."));
        }
        groups.push(g);
    }
    groups
}

/// Swift `ShortcutRecorderView`: 140 wide, the shortcut centred, the prompt while recording.
fn recorder_view(s: &W, t: Theme, id: ActionId, title: &str, key: Option<HotKey>, labels: KeyLabels) -> El {
    let recording = s.recorder.is_recording(id);
    let (words, role) = match (recording.then(|| s.recorder.prompt(labels)).flatten(), key) {
        (Some(prompt), _) => (prompt, Role::TextSecondary),
        (None, Some(k)) => (k.display_string(labels), Role::TextPrimary),
        (None, None) => (tr("Not set"), Role::TextDisabled),
    };
    let spoken = match (recording, key) {
        (true, _) => s.recorder.prompt(labels).unwrap_or_default(),
        (false, Some(k)) => k.spoken_string(labels),
        (false, None) => tr("Not set"),
    };
    el().key(format!("shortcut.{}", id.raw()))
        .w(140.0)
        .h(size::CONTROL)
        .px(space::S8)
        .center()
        .radius(radius::MD)
        .continuous_corners()
        .fill(t.c(if recording { Role::AccentSubtle } else { Role::BgControl }))
        .border(1.0, t.c(if recording { Role::AccentBorder } else { Role::Border }))
        .motion(rune::Spring::NONE)
        .instant_changes()
        .role("button")
        .label(title)
        .a11y_value(spoken)
        .focusable(true)
        .on_press(move |s: &mut W, tx: &mut Tx| {
            s.recorder.begin(id);
            tx.instant();
        })
        .child(key_label(t, &words, type_::BODY_STRONG, role))
}

/// What a recorder shows for `phase`, for tests.
pub fn recorder_prompt(phase: Phase, labels: KeyLabels) -> Option<String> {
    super::recorder::Recorder { action: Some(ActionId::Area), phase }.prompt(labels)
}

/// The prompts the recorder can show (for checks that every string is translated).
pub fn recorder_prompts() -> [String; 2] {
    [waiting_prompt(), modifier_hint(crate::actions::KeyLabels::CURRENT)]
}

// MARK: Quick Access

fn corner_title(c: ScreenCorner) -> String {
    match c {
        ScreenCorner::BottomRight => tr("Bottom right"),
        ScreenCorner::BottomLeft => tr("Bottom left"),
        ScreenCorner::TopRight => tr("Top right"),
        ScreenCorner::TopLeft => tr("Top left"),
    }
}

fn size_title(s: Size3) -> String {
    match s {
        Size3::Small => tr("Small"),
        Size3::Medium => tr_ctx("Medium", "size"),
        Size3::Large => tr("Large"),
    }
}

/// The Close automatically popup's titles (Swift `autoCloseChoices` titles).
pub fn auto_close_titles() -> Vec<String> {
    Settings::AUTO_CLOSE_CHOICES
        .iter()
        .map(|c| match c {
            Some(n) => tr_plural("After {count} second", "After {count} seconds", *n as i64),
            None => tr("Never"),
        })
        .collect()
}

fn quick_access(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> Vec<Group> {
    let corner = popup(
        s,
        cx,
        t,
        "quick.corner",
        &tr("Screen corner"),
        titles(ScreenCorner::ALL.iter().map(|c| corner_title(*c))),
        v.overlay_corner.index(),
        true,
        |s, i| s.change(|v| v.overlay_corner = ScreenCorner::ALL[i]),
    );
    let card = popup(
        s,
        cx,
        t,
        "quick.size",
        &tr("Card size"),
        titles(Size3::ALL.iter().map(|c| size_title(*c))),
        v.overlay_size.index(),
        true,
        |s, i| s.change(|v| v.overlay_size = Size3::ALL[i]),
    );
    let current = Settings::AUTO_CLOSE_CHOICES.iter().position(|c| *c == v.overlay_auto_close()).unwrap_or(0);
    let auto = popup(s, cx, t, "quick.autoClose", &tr("Close automatically"), titles(auto_close_titles()), current, true, |s, i| {
        s.change(|v| v.set_overlay_auto_close(Settings::AUTO_CLOSE_CHOICES[i]))
    });
    vec![Group::new(vec![
        row_of(tr("Screen corner"), None, corner),
        row_of(tr("Card size"), None, card),
        row_of(tr("Close automatically"), Some(Caption::new(tr("The countdown pauses while the pointer is over a card."))), auto),
    ])]
}

// MARK: Capture

fn capture(v: &Settings, t: Theme) -> Vec<Group> {
    // Windows captures windows without their shadow: the setting is hidden there.
    let shadow = SUPPORTS.window_shadow.then(|| {
        row_of(
            tr("Include window shadow"),
            Some(Caption::new(tr("Hold Option while clicking a window to flip this once."))),
            checkbox(t, "capture.shadow", &tr("Include window shadow"), v.window_shadow, true, |v, on| v.window_shadow = on),
        )
    });
    vec![Group::new(
        shadow
            .into_iter()
            .chain([
                row_of(
                    tr("Timer"),
                    None,
                    stepper(
                        t,
                        "capture.timer",
                        &tr("Timer"),
                        v.timer_seconds,
                        tr_plural("{count} second", "{count} seconds", v.timer_seconds),
                        (1, 60),
                        |v, n| v.timer_seconds = n,
                    ),
                ),
                row_of(
                    tr("Keep history"),
                    Some(Caption::new(tr("Older captures are deleted when Cornermark starts and once a day."))),
                    stepper(
                        t,
                        "capture.retention",
                        &tr("Keep history"),
                        v.retention_days,
                        tr_plural("{count} day", "{count} days", v.retention_days),
                        (1, 365),
                        |v, n| v.retention_days = n,
                    ),
                ),
            ])
            .collect(),
    )]
}

// MARK: Recording

fn quality_title(q: VideoQuality) -> String {
    match q {
        VideoQuality::High => tr("High"),
        VideoQuality::Medium => tr_ctx("Medium", "quality"),
        VideoQuality::Low => tr("Low"),
    }
}

fn limit_title(l: SizeLimit) -> String {
    match l {
        SizeLimit::None => tr("No limit"),
        SizeLimit::Uhd => tr("4K (3840 \u{00D7} 2160)"),
        SizeLimit::Qhd => tr("1440p (2560 \u{00D7} 1440)"),
        SizeLimit::FullHd => tr("1080p (1920 \u{00D7} 1080)"),
        SizeLimit::Hd => tr("720p (1280 \u{00D7} 720)"),
    }
}

fn click_color_title(c: ClickColor) -> String {
    match c {
        ClickColor::Lemon => tr("Lemon"),
        ClickColor::White => tr("White"),
        ClickColor::Orange => tr("Orange"),
        ClickColor::Red => tr("Red"),
        ClickColor::Green => tr("Green"),
    }
}

/// The ring's colour as recordings draw it (Swift `InputOverlayInk.design.click`): lemon and
/// white are the dark appearance's accent and selection stroke.
pub(crate) fn click_color(t: Theme, c: ClickColor) -> Srgb {
    let rgb = |r: u8, g: u8, b: u8| Srgb { r: r as f64 / 255.0, g: g as f64 / 255.0, b: b as f64 / 255.0, a: 1.0 };
    match c {
        ClickColor::Lemon => t.dark().appearance.srgb(Role::AccentSolid),
        ClickColor::White => t.dark().appearance.srgb(Role::SelectionStroke),
        ClickColor::Red => rgb(0xE5, 0x30, 0x3A),
        ClickColor::Orange => rgb(0xF2, 0x8C, 0x28),
        ClickColor::Green => rgb(0x2F, 0xBF, 0x5B),
    }
}

/// Swift `GridPosition.localizedTitle`.
pub fn grid_title(p: cornermark_core::grid_position::GridPosition) -> String {
    use cornermark_core::grid_position::GridPosition::*;
    match p {
        TopLeft => tr("Top left"),
        TopCenter => tr("Top center"),
        TopRight => tr("Top right"),
        MiddleLeft => tr("Middle left"),
        Center => tr("Center"),
        MiddleRight => tr("Middle right"),
        BottomLeft => tr("Bottom left"),
        BottomCenter => tr("Bottom center"),
        BottomRight => tr("Bottom right"),
    }
}

fn recording(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> Vec<Group> {
    let r = &v.recording;
    let fps_titles = titles(RecordingPreferences::FPS_CHOICES.iter().map(|f| tr_args("{fps} fps", &[("fps", (*f).into())])));
    let fps_index = RecordingPreferences::FPS_CHOICES.iter().position(|f| *f == r.fps).unwrap_or(0);
    let countdown_titles = titles(
        RecordingPreferences::COUNTDOWN_CHOICES
            .iter()
            .map(|c| if *c == 0 { tr("Off") } else { tr_plural("{count} second", "{count} seconds", *c) }),
    );
    let countdown_index = RecordingPreferences::COUNTDOWN_CHOICES.iter().position(|c| *c == r.countdown).unwrap_or(0);
    let check =
        |key: &str, title: String, on: bool, enabled: bool, set: fn(&mut Settings, bool)| checkbox(t, key, &title, on, enabled, set);

    let fps = popup(s, cx, t, "recording.fps", &tr("Frame rate"), fps_titles, fps_index, true, |s, i| {
        s.change(|v| v.recording.fps = RecordingPreferences::FPS_CHOICES[i])
    });
    let quality = popup(
        s,
        cx,
        t,
        "recording.quality",
        &tr("Quality"),
        titles(VideoQuality::ALL.iter().map(|q| quality_title(*q))),
        r.quality.index(),
        true,
        |s, i| s.change(|v| v.recording.quality = VideoQuality::ALL[i]),
    );
    let density_titles = titles(PixelDensity::ALL.iter().map(|d| if *d == PixelDensity::Retina { tr("Retina") } else { tr("Standard") }));
    let density = popup(s, cx, t, "recording.resolution", &tr("Resolution"), density_titles, r.density.index(), true, |s, i| {
        s.change(|v| v.recording.density = PixelDensity::ALL[i])
    });
    let limit = popup(
        s,
        cx,
        t,
        "recording.limit",
        &tr("Largest size"),
        titles(SizeLimit::ALL.iter().map(|l| limit_title(*l))),
        r.limit.index(),
        true,
        |s, i| s.change(|v| v.recording.limit = SizeLimit::ALL[i]),
    );
    let countdown = popup(s, cx, t, "recording.countdown", &tr("Countdown"), countdown_titles, countdown_index, true, |s, i| {
        s.change(|v| v.recording.countdown = RecordingPreferences::COUNTDOWN_CHOICES[i])
    });

    let clicks_on = r.clicks.is_visible;
    let colors: Vec<SelectItem> = ClickColor::ALL.iter().map(|c| SelectItem::swatch(click_color_title(*c), click_color(t, *c))).collect();
    let ring = hstack(
        space::S6,
        [
            popup(s, cx, t, "recording.clickColor", &tr("Ring color"), colors, r.clicks.color.index(), clicks_on, |s, i| {
                s.change(|v| v.recording.clicks.color = ClickColor::ALL[i])
            }),
            popup(
                s,
                cx,
                t,
                "recording.clickStyle",
                &tr("Ring style"),
                titles(ClickStyle::ALL.iter().map(|c| if *c == ClickStyle::Outline { tr("Outline") } else { tr("Filled") })),
                r.clicks.style.index(),
                clicks_on,
                |s, i| s.change(|v| v.recording.clicks.style = ClickStyle::ALL[i]),
            ),
            popup(
                s,
                cx,
                t,
                "recording.clickSize",
                &tr("Ring size"),
                titles(Size3::ALL.iter().map(|c| size_title(*c))),
                r.clicks.size.index(),
                clicks_on,
                |s, i| s.change(|v| v.recording.clicks.size = Size3::ALL[i]),
            ),
        ],
    );
    let keys_on = r.keystrokes.is_visible;
    let positions = KeystrokeDisplay::PANE_POSITIONS;
    let badge = hstack(
        space::S6,
        [
            popup(
                s,
                cx,
                t,
                "recording.keyPosition",
                &tr("Badge position"),
                titles(positions.iter().map(|p| grid_title(*p))),
                positions.iter().position(|p| *p == r.keystrokes.position).unwrap_or(0),
                keys_on,
                |s, i| s.change(|v| v.recording.keystrokes.position = KeystrokeDisplay::PANE_POSITIONS[i]),
            ),
            popup(
                s,
                cx,
                t,
                "recording.keySize",
                &tr("Badge size"),
                titles(Size3::ALL.iter().map(|c| size_title(*c))),
                r.keystrokes.size.index(),
                keys_on,
                |s, i| s.change(|v| v.recording.keystrokes.size = Size3::ALL[i]),
            ),
            popup(
                s,
                cx,
                t,
                "recording.keyStyle",
                &tr("Badge style"),
                titles(BadgeTheme::ALL.iter().map(|c| if *c == BadgeTheme::Dark { tr("Dark") } else { tr("Light") })),
                r.keystrokes.theme.index(),
                keys_on,
                |s, i| s.change(|v| v.recording.keystrokes.theme = BadgeTheme::ALL[i]),
            ),
        ],
    );
    let key_mode = popup(
        s,
        cx,
        t,
        "recording.keyMode",
        &tr("Keys"),
        titles(KeystrokeKeys::ALL.iter().map(|k| if *k == KeystrokeKeys::All { tr("All keys") } else { tr("Shortcuts only") })),
        r.keystrokes.keys.index(),
        keys_on,
        |s, i| s.change(|v| v.recording.keystrokes.keys = KeystrokeKeys::ALL[i]),
    );

    // Input Monitoring: read only. The button opens System Settings; nothing asks for it here.
    let allowed = s.system.input_permission();
    let blocking = !allowed && r.shows_input();
    let status_role = if allowed {
        Role::SuccessText
    } else if blocking {
        Role::DangerText
    } else {
        Role::TextSecondary
    };
    let note = if allowed {
        tr("Cornermark sees clicks and keys only while it records.")
    } else if blocking {
        tr(
            "Clicks and keystrokes are not recorded. Turn on Cornermark in System Settings > Privacy & Security > Input Monitoring, then quit and open Cornermark again.",
        )
    } else {
        tr("Clicks and keystrokes need it. Recording works without it.")
    };
    let mut input = vec![
        status_dot(t, status_role),
        status_text(t, "recording.inputPermission", if allowed { tr("Allowed") } else { tr("Not allowed") }, status_role),
    ];
    if !allowed {
        input.push(small_button(
            t,
            "recording.inputPermission.open",
            tr("Open System Settings"),
            if blocking { ButtonVariant::Primary } else { ButtonVariant::Secondary },
            |s, _| s.system.open_privacy_pane(PrivacyPane::InputMonitoring),
        ));
    }

    vec![
        Group::titled(
            tr("Video"),
            vec![
                row_of(tr("Frame rate"), None, fps),
                row_of(tr("Quality"), Some(Caption::new(tr("Lower quality makes smaller files."))), quality),
                row_of(
                    tr("Resolution"),
                    Some(Caption::new(tr("Standard records one pixel per point, a quarter of the pixels on a Retina display."))),
                    density,
                ),
                row_of(tr("Largest size"), Some(Caption::new(tr("A larger recording is scaled down to fit."))), limit),
            ],
        )
        .footer(tr("Recordings are saved to the save folder set in General.")),
        Group::titled(
            tr("Cursor"),
            vec![row_of(
                tr("Show cursor"),
                Some(Caption::new(tr(
                    "Record MP4 draws the cursor into the video. Record Project keeps it separate, so you can still hide it later.",
                ))),
                check("recording.cursor", tr("Show cursor"), r.show_cursor, true, |v, on| v.recording.show_cursor = on),
            )],
        ),
        Group::titled(
            tr("While recording"),
            vec![
                row_of(tr("Countdown"), Some(Caption::new(tr("Time to get ready before the first frame."))), countdown),
                row_of(
                    tr("Dim outside the area"),
                    Some(Caption::new(tr("Darkens the rest of the screen while an area records. The video never shows it."))),
                    check("recording.dim", tr("Dim outside the area"), r.dim_outside, true, |v, on| v.recording.dim_outside = on),
                ),
            ]
            .into_iter()
            // Windows can leave neither out of a recording: the settings are hidden there.
            .chain(SUPPORTS.hide_desktop_icons.then(|| {
                row_of(
                    tr("Keep desktop icons out of the video"),
                    Some(Caption::new(tr("Finder windows are still recorded."))),
                    check("recording.desktopIcons", tr("Keep desktop icons out of the video"), r.hide_desktop_icons, true, |v, on| {
                        v.recording.hide_desktop_icons = on
                    }),
                )
            }))
            .chain(SUPPORTS.hide_notifications.then(|| {
                row_of(
                    tr("Keep notifications out of the video"),
                    Some(Caption::new(tr("Notifications still appear on your screen."))),
                    check("recording.notifications", tr("Keep notifications out of the video"), r.hide_notifications, true, |v, on| {
                        v.recording.hide_notifications = on
                    }),
                )
            }))
            .collect(),
        )
        .footer(tr("The display stays awake while recording.")),
        Group::titled(
            tr("Clicks"),
            vec![
                row_of(
                    tr("Highlight clicks"),
                    Some(Caption::new(tr("Draws a ring where you click. Record Project keeps every click, so you can add rings later."))),
                    check("recording.clicks", tr("Highlight clicks"), clicks_on, true, |v, on| v.recording.clicks.is_visible = on),
                ),
                row_of(tr("Ring"), None, ring),
                row_of(
                    tr("Animate clicks"),
                    None,
                    check("recording.clickAnimation", tr("Animate clicks"), r.clicks.animates, clicks_on, |v, on| {
                        v.recording.clicks.animates = on
                    }),
                ),
            ],
        ),
        Group::titled(
            tr("Keystrokes"),
            vec![
                row_of(
                    tr("Show keystrokes"),
                    Some(Caption::new(tr("Keys typed in password fields are never shown or saved."))),
                    check("recording.keys", tr("Show keystrokes"), keys_on, true, |v, on| v.recording.keystrokes.is_visible = on),
                ),
                row_of(tr("Keys"), Some(Caption::new(shortcuts_only_note())), key_mode),
                row_of(tr("Badge"), None, badge),
            ],
        ),
        Group::new(vec![row_of(
            tr("Input Monitoring"),
            Some(Caption::new(note).role(if blocking { Role::DangerText } else { Role::TextSecondary })),
            hstack(space::S6, input),
        )]),
        Group::titled(
            tr("After recording"),
            vec![row_of(
                tr("Show Quick Access overlay"),
                None,
                check("recording.quickAccess", tr("Show Quick Access overlay"), r.show_quick_access, true, |v, on| {
                    v.recording.show_quick_access = on
                }),
            )],
        ),
    ]
}

// MARK: Audio

/// The neutral input level bar (Swift `LevelMeterView`): it moves while the pane listens to the
/// chosen microphone ([`W::follow_microphone`]).
fn level_meter(s: &W, t: Theme) -> El {
    el().w(160.0).child(crate::recording::controls::level_meter(t, &s.meter, "audio.meter", tr("Input level")))
}

fn audio(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> Vec<Group> {
    let a = &v.recording.audio;
    let devices = s.system.microphones();
    let mut names = vec![tr("System default")];
    let mut ids: Vec<Option<String>> = vec![None];
    for d in &devices {
        names.push(d.name.clone());
        ids.push(Some(d.id.clone()));
    }
    // A chosen device that is not connected stays chosen; recordings use the default meanwhile.
    let missing = a.microphone_id.as_ref().is_some_and(|id| !devices.iter().any(|d| &d.id == id));
    if missing {
        names.push(tr("Disconnected microphone"));
        ids.push(a.microphone_id.clone());
    }
    let selected = ids.iter().position(|i| *i == a.microphone_id).unwrap_or(0);
    let device = popup(s, cx, t, "audio.device", &tr("Microphone"), titles(names), selected, a.microphone, move |s, i| {
        if let Some(id) = ids.get(i).cloned() {
            s.change(|v| v.recording.audio.microphone_id = id);
        }
    });
    let device_note =
        missing.then(|| Caption::new(tr("This microphone is not connected. Recordings use System default until it is back.")));

    let access = s.system.microphone_access();
    let blocking = a.microphone && access != Access::Allowed;
    let role = match access {
        Access::Allowed => Role::SuccessText,
        _ if blocking => Role::DangerText,
        _ => Role::TextSecondary,
    };
    let words = match access {
        Access::Allowed => tr("Allowed"),
        Access::Denied => tr("Not allowed"),
        Access::NotAsked => tr("Not asked yet"),
    };
    let note = if access == Access::Allowed {
        tr("Cornermark listens only while it records, or while this pane shows the level.")
    } else if blocking && access == Access::Denied && crate::actions::KeyLabels::windows_wording() {
        tr("Your voice is not recorded. Turn on microphone access in Settings > Privacy & security > Microphone, then try again.")
    } else if blocking && access == Access::Denied {
        tr("Your voice is not recorded. Turn on Cornermark in System Settings > Privacy & Security > Microphone, then try again.")
    } else if blocking {
        tr("Request access so Cornermark can record your voice.")
    } else {
        tr("The microphone needs it. System audio does not.")
    };
    let mut access_row = vec![status_dot(t, role), status_text(t, "audio.access", words, role)];
    if access == Access::NotAsked {
        access_row.push(small_button(
            t,
            "audio.access.request",
            tr("Request Access"),
            if blocking { ButtonVariant::Primary } else { ButtonVariant::Secondary },
            |s, _| s.system.request(Request::Microphone),
        ));
    }
    if access == Access::Denied {
        access_row.push(small_button(
            t,
            "audio.access.open",
            open_settings_title(),
            if blocking { ButtonVariant::Primary } else { ButtonVariant::Secondary },
            |s, _| s.system.open_privacy_pane(PrivacyPane::Microphone),
        ));
    }
    let meter_note = if !a.microphone {
        tr("Turn on the microphone to see its level.")
    } else if access != Access::Allowed {
        tr("Shows once Cornermark may use the microphone.")
    } else if s.meter_failed.is_some() {
        tr("Unable to open this microphone. Choose another one above, or check that it is connected.")
    } else {
        tr("Speak to check the level.")
    };
    let microphone = Checkbox::new("", a.microphone).build(t).key("audio.microphone").label(tr("Record microphone")).on_press({
        let on = a.microphone;
        move |s: &mut W, tx: &mut Tx| {
            s.change(|v| v.recording.audio.microphone = !on);
            // Swift asks the system here the first time; the request goes to the system boundary.
            if !on && s.system.microphone_access() == Access::NotAsked {
                s.system.request(Request::Microphone);
            }
            tx.instant();
        }
    });

    vec![
        Group::titled(
            tr("Microphone"),
            vec![
                row_of(tr("Record microphone"), Some(Caption::new(tr("Record MP4 and Record Project also record your voice."))), microphone),
                row_of(tr("Microphone"), device_note, device),
                row_of(tr("Input level"), Some(Caption::new(meter_note)), level_meter(s, t)),
                row_of(
                    tr("Record in mono"),
                    Some(Caption::new(tr("Mixes the input channels into one, so a voice on one input plays from both sides."))),
                    checkbox(t, "audio.mono", &tr("Record in mono"), a.mono, a.microphone, |v, on| v.recording.audio.mono = on),
                ),
                row_of(
                    tr("Voice cleanup"),
                    Some(Caption::new(tr(
                        "Record MP4 cleans your voice once the recording ends: less hum and noise, and an even level. A project sets it in the editor.",
                    ))),
                    checkbox(t, "audio.voiceCleanup", &tr("Voice cleanup"), a.voice_cleanup, a.microphone, |v, on| {
                        v.recording.audio.voice_cleanup = on
                    }),
                ),
            ],
        )
        .footer(tr("While recording, the control bar shows the level and says when the microphone gives no sound.")),
        Group::new(vec![row_of(
            tr("Microphone access"),
            Some(Caption::new(note).role(if blocking { Role::DangerText } else { Role::TextSecondary })),
            hstack(space::S6, access_row),
        )]),
        Group::titled(
            tr("System audio"),
            vec![row_of(
                tr("Record system audio"),
                Some(Caption::new(if crate::actions::KeyLabels::windows_wording() {
                    tr("Records what your PC plays, with no extra software. Cornermark\u{2019}s own sounds are left out.")
                } else {
                    tr("Records what your Mac plays, with no extra software. Cornermark\u{2019}s own sounds are left out.")
                })),
                checkbox(t, "audio.system", &tr("Record system audio"), a.system_audio, true, |v, on| v.recording.audio.system_audio = on),
            )],
        )
        .footer(tr("Record GIF never records sound.")),
    ]
}

// MARK: Camera

fn camera(s: &W, v: &Settings, t: Theme, cx: &Cx<W>) -> Vec<Group> {
    let c = v.recording.camera;
    let shape_titles: Vec<String> = CameraShape::ALL
        .iter()
        .map(|s| match s {
            CameraShape::Circle => tr("Circle"),
            CameraShape::Square => tr("Square"),
            CameraShape::Rectangle => tr("Rectangle"),
        })
        .collect();
    let shape_labels: Vec<&str> = shape_titles.iter().map(String::as_str).collect();
    let shape = Segments::symbols(&["circle", "square", "rectangle"], &shape_labels)
        .size(ComponentSize::Small)
        .tile_width(size::CONTROL)
        .selected(c.shape.index())
        .disabled(!c.is_visible)
        .build(t, |s: &mut W, i, tx: &mut Tx| {
            s.change(|v| v.recording.camera.shape = CameraShape::ALL[i]);
            tx.instant();
        })
        .key("camera.shape")
        .label(tr("Shape"));
    let size_popup = popup(
        s,
        cx,
        t,
        "camera.size",
        &tr("Size"),
        titles(Size3::ALL.iter().map(|c| size_title(*c))),
        c.size.index(),
        c.is_visible,
        |s, i| s.change(|v| v.recording.camera.size = Size3::ALL[i]),
    );
    let corners = CameraBubble::PANE_CORNERS;
    let corner = popup(
        s,
        cx,
        t,
        "camera.corner",
        &tr("Position"),
        titles(corners.iter().map(|p| grid_title(*p))),
        corners.iter().position(|p| *p == c.position).unwrap_or(0),
        c.is_visible,
        |s, i| s.change(|v| v.recording.camera.position = CameraBubble::PANE_CORNERS[i]),
    );

    let access = s.system.camera_access();
    let blocking = access != Access::Allowed && c.is_visible;
    let role = match access {
        Access::Allowed => Role::SuccessText,
        _ if blocking => Role::DangerText,
        _ => Role::TextSecondary,
    };
    let words = match access {
        Access::Allowed => tr("Allowed"),
        Access::NotAsked => tr("Not asked yet"),
        Access::Denied => tr("Not allowed"),
    };
    let note = match access {
        Access::Allowed => tr("Cornermark uses the camera only while it records with the camera on."),
        Access::NotAsked if blocking => tr("Recordings leave the camera out until you allow it. Click Allow Camera Access."),
        Access::NotAsked => tr("macOS asks the first time you turn the camera on."),
        Access::Denied if blocking && crate::actions::KeyLabels::windows_wording() => {
            tr("Recordings leave the camera out. Turn on camera access in Settings > Privacy & security > Camera.")
        }
        Access::Denied if blocking => {
            tr("Recordings leave the camera out. Turn on Cornermark in System Settings > Privacy & Security > Camera.")
        }
        Access::Denied => tr("The camera needs it. Recording works without it."),
    };
    let mut access_row = vec![status_dot(t, role), status_text(t, "camera.access", words, role)];
    if access != Access::Allowed {
        let title = if access == Access::NotAsked { tr("Allow Camera Access") } else { open_settings_title() };
        access_row.push(small_button(
            t,
            "camera.access.button",
            title,
            if blocking { ButtonVariant::Primary } else { ButtonVariant::Secondary },
            |s, _| {
                if s.system.camera_access() == Access::NotAsked {
                    s.system.request(Request::Camera);
                } else {
                    s.system.open_privacy_pane(PrivacyPane::Camera);
                }
            },
        ));
    }
    let show = Checkbox::new("", c.is_visible).build(t).key("camera.show").label(tr("Show camera")).on_press({
        let on = c.is_visible;
        move |s: &mut W, tx: &mut Tx| {
            s.change(|v| v.recording.camera.is_visible = !on);
            if !on && s.system.camera_access() == Access::NotAsked {
                s.system.request(Request::Camera);
            }
            tx.instant();
        }
    });

    vec![
        Group::new(vec![row_of(
            tr("Show camera"),
            Some(Caption::new(tr(
                "Shows you in a bubble over the recording. Record Project keeps the camera as its own track, so you can still change it later.",
            ))),
            show,
        )]),
        Group::titled(
            tr("Bubble"),
            vec![
                row_of(tr("Shape"), None, hstack(space::S8, [shape])),
                row_of(tr("Size"), None, size_popup),
                row_of(tr("Position"), Some(Caption::new(tr("You can also drag the bubble to another corner while recording."))), corner),
                row_of(
                    tr("Mirror camera"),
                    Some(Caption::new(tr("Shows you the way a mirror does. Turn it off to make text behind you readable."))),
                    checkbox(t, "camera.mirror", &tr("Mirror camera"), c.is_mirrored, c.is_visible, |v, on| {
                        v.recording.camera.is_mirrored = on
                    }),
                ),
            ],
        )
        .footer(tr("While recording, click the bubble to fill the recording with the camera, and click again to bring the bubble back.")),
        Group::new(vec![row_of(
            tr("Camera access"),
            Some(Caption::new(note).role(if blocking { Role::DangerText } else { Role::TextSecondary })),
            hstack(space::S6, access_row),
        )]),
    ]
}

// MARK: Permissions

fn permissions(s: &W, t: Theme) -> Vec<Group> {
    let granted = s.system.screen_permission();
    let role = if granted { Role::SuccessText } else { Role::WarningText };
    let status = hstack(
        space::S6,
        [status_dot(t, role), status_text(t, "permissions.status", if granted { tr("Allowed") } else { tr("Not allowed yet") }, role)],
    );
    let statuses = s.hot_key_statuses();
    let active = statuses.values().filter(|v| **v == HotKeyStatus::Registered).count() as i64;
    let failed = statuses.values().filter(|v| matches!(v, HotKeyStatus::Failed(_))).count() as i64;
    let (summary, summary_role) = if failed == 0 {
        (tr_plural("{count} shortcut active", "{count} shortcuts active", active), Role::TextSecondary)
    } else {
        (
            tr_plural_args(
                "{active} active, {count} not working. See the Shortcuts pane.",
                "{active} active, {count} not working. See the Shortcuts pane.",
                failed,
                &[("active", active.into())],
            ),
            Role::DangerText,
        )
    };
    let buttons = hstack(
        space::S8,
        [
            small_button(t, "permissions.request", tr("Request Access"), ButtonVariant::Secondary, |s, _| {
                s.system.request(Request::ScreenRecording)
            }),
            small_button(
                t,
                "permissions.open",
                tr("Open System Settings"),
                if granted { ButtonVariant::Secondary } else { ButtonVariant::Primary },
                |s, _| s.system.open_privacy_pane(PrivacyPane::ScreenRecording),
            ),
        ],
    );
    vec![Group::new(vec![
        row_of(
            tr("Screen recording"),
            Some(Caption::new(tr("macOS applies a newly granted permission only after Cornermark is quit and opened again."))),
            status,
        ),
        row_of(tr("Global shortcuts"), None, text(summary).key("permissions.shortcuts").font(type_::BODY).color(t.c(summary_role))),
        Row { title: String::new(), caption: None, control: Some(buttons) },
    ])]
}

/// The button that opens the system's privacy settings: "Open Settings" on Windows.
fn open_settings_title() -> String {
    if crate::actions::KeyLabels::windows_wording() { tr("Open Settings") } else { tr("Open System Settings") }
}

/// What Shortcuts only keeps: Command or Control keys on macOS, Ctrl or Win keys on Windows.
fn shortcuts_only_note() -> String {
    if crate::actions::KeyLabels::windows_wording() {
        let name = crate::actions::windows_key_name;
        tr_args(
            "Shortcuts only shows keys pressed with {ctrl} or {win}.",
            &[("ctrl", name(crate::actions::modifiers::CONTROL).into()), ("win", name(crate::actions::modifiers::COMMAND).into())],
        )
    } else {
        tr("Shortcuts only shows keys pressed with Command or Control.")
    }
}
