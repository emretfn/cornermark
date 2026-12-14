//! The settings column's rail of sections and the pointer and overlay sections (Swift
//! `InspectorView`, `ClicksPanel`, `KeystrokesPanel`, `CameraPanel`, `EditorSection`): Cursor
//! (show, size, style, motion, hide when not moving or typing), Clicks (press effect, ripple
//! colour, size, style, motion), Keystrokes (show, keys, size, style, position) and Camera (show,
//! shape, size, position, mirror). Background is [`super::panel`]. Every change goes through
//! [`VideoEditorWindow::edit`], so it can be undone and the preview draws it at once.

use cornermark_core::camera::{CameraShape, CameraSize};
use cornermark_core::grid_position::GridPosition;
use cornermark_core::input::{ClickColor, ClickSize, ClickStyle, KeystrokeKeys, KeystrokeSize, KeystrokeTheme};
use cornermark_core::project::{CursorMotion, CursorStyle, Origin};
use cornermark_design::{
    Checkbox, ComponentSize, IconButton, PositionGrid, Role, SegmentStyle, Segments, Select, SelectItem, Separator, Slider, Theme, space,
    text as type_,
};
use cornermark_l10n::{tr, tr_args, tr_ctx};
use rune::{Cx, El, Tx, col, el, row, text};

use super::panel::WIDTH;
use super::window::{MENU_LAYER, VideoEditorWindow};

/// One section of the settings rail, in rail order (Swift `EditorSection`). Later tickets add
/// their panels to [`Section::RAIL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Cursor,
    Clicks,
    Keystrokes,
    Audio,
    Camera,
    Background,
    MotionBlur,
}

impl Section {
    /// The sections the rail shows, in its order.
    pub const RAIL: [Section; 7] =
        [Section::Cursor, Section::Clicks, Section::Keystrokes, Section::Audio, Section::Camera, Section::Background, Section::MotionBlur];

    pub fn raw(self) -> &'static str {
        match self {
            Section::Cursor => "cursor",
            Section::Clicks => "clicks",
            Section::Keystrokes => "keystrokes",
            Section::Audio => "audio",
            Section::Camera => "camera",
            Section::Background => "background",
            Section::MotionBlur => "motionBlur",
        }
    }

    pub fn title(self) -> String {
        match self {
            Section::Cursor => tr("Cursor"),
            Section::Clicks => tr("Clicks"),
            Section::Keystrokes => tr("Keystrokes"),
            Section::Audio => tr("Audio"),
            Section::Camera => tr("Camera"),
            Section::Background => tr("Background"),
            Section::MotionBlur => tr("Motion Blur"),
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Section::Cursor => "cursorarrow",
            Section::Clicks => "cursorarrow.click",
            Section::Keystrokes => "keyboard",
            Section::Audio => "speaker.wave.2",
            Section::Camera => "web.camera",
            Section::Background => "photo",
            Section::MotionBlur => "wind",
        }
    }
}

/// What a section this recording cannot use says instead of its settings (Swift
/// `InspectorView.note`); empty when it has its settings.
pub fn note(s: &VideoEditorWindow, section: Section) -> String {
    let p = &s.project;
    let file = p.source.origin == Origin::File;
    match section {
        Section::Cursor if file => tr(
            "This video was opened from a file, so it has no pointer track. Its pointer is part of the picture, and zooms still work. Record Project to change the pointer afterwards.",
        ),
        Section::Clicks if file => tr("This video was opened from a file, so no clicks were recorded with it."),
        Section::Keystrokes if p.events.keys.is_empty() => {
            if file {
                tr("This video was opened from a file, so no keystrokes were recorded with it.")
            } else {
                tr("This recording has no keystrokes. Turn on Show keystrokes in Recording settings before you record.")
            }
        }
        Section::Camera if p.source.camera.is_none() => {
            if file {
                tr("This video has no camera.")
            } else {
                tr("This recording has no camera. Turn on Show camera in Camera settings before you record.")
            }
        }
        _ => String::new(),
    }
}

const RAIL_WIDTH: f32 = 48.0;
const INNER: f32 = WIDTH - 2.0 * space::S16;
const LABEL_COLUMN: f32 = 64.0;
const CONTROL: f32 = INNER - LABEL_COLUMN - space::S8;
const READOUT_WIDTH: f32 = 36.0;

/// The settings column: the rail, then the chosen section.
pub fn column(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme) -> El {
    let mut rail = col().key("video.rail").w(RAIL_WIDTH).h_full().items_center().gap(space::S6).py(space::S12).fill(t.c(Role::BgSurface));
    for section in Section::RAIL {
        rail = rail.child(
            IconButton::new(section.symbol(), section.title())
                // A picked zoom takes the panel over, and the rail then marks none.
                .selected(s.section == section && s.picked_zoom().is_none())
                .build(t)
                .key(format!("video.rail.{}", section.raw()))
                .on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
                    s.section = section;
                    s.select_zoom(None);
                    tx.instant();
                }),
        );
    }
    let body =
        if s.picked_zoom().is_some() || s.section != Section::Background { settings(s, cx, t) } else { super::panel::panel(s, cx, t) };
    row().h_full().child(rail).child(el().w(1.0).h_full().fill(t.c(Role::Separator))).child(body)
}

fn settings(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme) -> El {
    let section = s.section;
    let zoom = s.picked_zoom();
    let title = if zoom.is_some() { tr("Zoom") } else { section.title() };
    let mut body = col()
        .w(WIDTH)
        .padding(space::S16)
        .gap(space::S8)
        .child(text(title).font(type_::HEADING).color(t.c(Role::TextPrimary)).key("video.panel.title"));
    let note = note(s, section);
    if let Some(zoom) = zoom {
        body = body.child(super::zooms::panel(s, cx, zoom, t, INNER, LABEL_COLUMN, READOUT_WIDTH));
    } else if note.is_empty() {
        body = match section {
            Section::Cursor => cursor(s, t, body),
            Section::Clicks => clicks(s, cx, t, body),
            Section::Keystrokes => keystrokes(s, t, body),
            Section::Camera => camera(s, t, body),
            Section::Audio => body.child(super::audio::section(s, t)),
            Section::MotionBlur => body.child(super::motion_blur::section(s, t, INNER, LABEL_COLUMN, READOUT_WIDTH)),
            _ => body,
        };
    } else {
        body = body.child(text(note).font(type_::BODY).color(t.c(Role::TextSecondary)).wrap().w(INNER).key("video.panel.note"));
    }
    col()
        .key("video.settings")
        .w(WIDTH)
        .h_full()
        .fill(t.c(Role::BgSurface))
        .child(col().key("video.settings.scroll").w(WIDTH).grow(1.0).scroll(rune::ScrollSpec::default()).child(body))
}

/// A label in the label column, then `control`; greyed while `on` is false.
fn line(t: Theme, label: String, on: bool, control: El) -> El {
    row()
        .w(INNER)
        .min_h(cornermark_design::size::CONTROL)
        .items_center()
        .gap(space::S8)
        .child(
            text(label).font(type_::LABEL).color(t.c(if on { Role::TextSecondary } else { Role::TextDisabled })).w(LABEL_COLUMN).truncate(),
        )
        .child(control)
}

fn caption(t: Theme, words: String, on: bool, key: &str) -> El {
    text(words)
        .font(type_::CAPTION)
        .color(t.c(if on { Role::TextSecondary } else { Role::TextDisabled }))
        .wrap()
        .w(INNER)
        .pl(cornermark_design::size::ICON_LARGE + space::S8)
        .key(key.to_owned())
}

fn check(t: Theme, title: String, on: bool, enabled: bool, key: &str, change: fn(&mut VideoEditorWindow, bool)) -> El {
    Checkbox::new(title, on).disabled(!enabled).build(t).key(key.to_owned()).on_press(move |s: &mut VideoEditorWindow, tx: &mut Tx| {
        change(s, !on);
        tx.instant();
    })
}

/// Choices as a track of `labels` the width of the control column.
fn segments(t: Theme, labels: &[String], selected: usize, enabled: bool, name: String, pick: fn(&mut VideoEditorWindow, usize)) -> El {
    segments_with_helps(t, labels, &[], selected, enabled, name, pick)
}

/// [`segments`] whose tiles each have a tooltip of their own.
fn segments_with_helps(
    t: Theme,
    labels: &[String],
    helps: &[String],
    selected: usize,
    enabled: bool,
    name: String,
    pick: fn(&mut VideoEditorWindow, usize),
) -> El {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    Segments::labels(&refs)
        .helps(helps)
        .style(SegmentStyle::Track)
        .size(ComponentSize::Small)
        .fill_width(CONTROL, &[])
        .selected(selected)
        .disabled(!enabled)
        .build(t, move |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
            pick(s, i);
            tx.instant();
        })
        .label(name)
}

fn size_titles() -> Vec<String> {
    vec![tr("Small"), tr_ctx("Medium", "size"), tr("Large")]
}

fn position_grid(
    t: Theme,
    position: GridPosition,
    enabled: bool,
    name: String,
    key: &str,
    pick: fn(&mut VideoEditorWindow, GridPosition),
) -> El {
    let labels: [String; 9] = std::array::from_fn(|i| crate::settings::panes::grid_title(GridPosition::ALL[i]));
    let selected = GridPosition::ALL.iter().position(|p| *p == position).unwrap_or(0);
    PositionGrid::new(labels, selected)
        .disabled(!enabled)
        .build(t, move |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
            pick(s, GridPosition::ALL[i.min(8)]);
            tx.instant();
        })
        .label(name)
        .key(key.to_owned())
}

pub fn cursor_style_title(style: CursorStyle) -> String {
    match style {
        CursorStyle::White => tr("White"),
        CursorStyle::Black => tr("Black"),
        CursorStyle::Dot => tr("Dot"),
    }
}

/// Swift `InspectorView.sizeRange`: the slider's range; a stored size outside it is kept until the
/// slider moves.
pub const CURSOR_SIZE_RANGE: (f64, f64) = (0.5, 4.0);

fn cursor(s: &VideoEditorWindow, t: Theme, body: El) -> El {
    let c = s.project.edits.cursor;
    let on = c.is_visible;
    let shown = tr_args("{value}\u{00D7}", &[("value", format!("{:.1}", (c.scale * 10.0).round() / 10.0).into())]);
    let size = Slider::new(tr("Cursor size"), c.scale, CURSOR_SIZE_RANGE.0, CURSOR_SIZE_RANGE.1)
        .value_text(shown.clone())
        .width(CONTROL - 36.0 - space::S8)
        .build(t, |s: &mut VideoEditorWindow, v: f64, tx: &mut Tx| {
            s.edit(|e| e.cursor.scale = (v * 10.0).round() / 10.0, Some("cursor.scale"));
            tx.instant();
        })
        .key("video.cursor.size");
    let size = row()
        .gap(space::S8)
        .items_center()
        .child(size)
        .child(text(shown).font(type_::READOUT).color(t.c(Role::TextSecondary)).w(36.0).a11y_hidden());
    let styles: Vec<String> = CursorStyle::ALL.iter().map(|s| cursor_style_title(*s)).collect();
    let style_helps = [tr("White arrow"), tr("Black arrow"), tr("Translucent dot")];
    let selected = CursorStyle::ALL.iter().position(|x| *x == c.style).unwrap_or(0);
    let style = segments_with_helps(t, &styles, &style_helps, selected, on, tr("Cursor style"), |s, i| {
        s.edit(|e| e.cursor.style = CursorStyle::ALL[i.min(2)], None)
    })
    .key("video.cursor.style");
    let motion_helps = [tr("The path as it was recorded"), tr("A steadier path that settles at each stop")];
    let motion = segments_with_helps(
        t,
        &[tr("Natural"), tr("Smooth")],
        &motion_helps,
        usize::from(c.motion == CursorMotion::Smooth),
        on,
        tr("Cursor motion"),
        |s, i| s.edit(|e| e.cursor.motion = if i == 1 { CursorMotion::Smooth } else { CursorMotion::Natural }, None),
    )
    .key("video.cursor.motion");
    body.child(check(t, tr("Show cursor"), on, true, "video.cursor.show", |s, v| s.edit(|e| e.cursor.is_visible = v, None)))
        .child(line(t, tr("Size"), on, if on { size } else { size.disabled(true) }))
        .child(line(t, tr("Style"), on, style))
        .child(line(t, tr("Motion"), on, motion))
        .child(Separator::horizontal().build(t).w(INNER))
        .child(check(t, tr("Hide when not moving"), c.hides_when_idle, on, "video.cursor.hideIdle", |s, v| {
            s.edit(|e| e.cursor.hides_when_idle = v, None)
        }))
        .child(check(t, tr("Hide when typing"), c.hides_when_typing, on, "video.cursor.hideTyping", |s, v| {
            s.edit(|e| e.cursor.hides_when_typing = v, None)
        }))
}

/// The ring's colour as recordings draw it, the same as the Settings pane's swatch.
fn swatch(t: Theme, c: ClickColor) -> cornermark_design::Srgb {
    use crate::settings::ClickColor as Setting;
    let setting = match c {
        ClickColor::Lemon => Setting::Lemon,
        ClickColor::White => Setting::White,
        ClickColor::Orange => Setting::Orange,
        ClickColor::Red => Setting::Red,
        ClickColor::Green => Setting::Green,
    };
    crate::settings::panes::click_color(t, setting)
}

pub fn click_color_title(c: ClickColor) -> String {
    match c {
        ClickColor::Lemon => tr("Lemon"),
        ClickColor::White => tr("White"),
        ClickColor::Orange => tr("Orange"),
        ClickColor::Red => tr("Red"),
        ClickColor::Green => tr("Green"),
    }
}

fn clicks(s: &VideoEditorWindow, cx: &Cx<VideoEditorWindow>, t: Theme, mut body: El) -> El {
    let p = &s.project;
    let (cursor, h) = (p.edits.cursor, p.edits.clicks);
    let has_clicks = !p.events.clicks.is_empty();
    if !has_clicks {
        body = body.child(
            text(tr("This recording has no clicks. Cornermark keeps clicks when Input Monitoring is allowed."))
                .font(type_::BODY)
                .color(t.c(Role::TextSecondary))
                .wrap()
                .w(INNER)
                .key("video.clicks.note"),
        );
    }
    let press_note =
        if cursor.is_visible || !has_clicks { tr("The pointer shrinks at each click.") } else { tr("Turn on Show cursor to use it.") };
    let ring_on = has_clicks && h.is_visible;
    // Each colour with its swatch (Swift `ClicksPanel.swatch`).
    let colors: Vec<SelectItem> = ClickColor::ALL.iter().map(|c| SelectItem::swatch(click_color_title(*c), swatch(t, *c))).collect();
    let state = s.menus.get("video.clicks.color").cloned().unwrap_or_default();
    let color =
        Select::new("video.clicks.color", tr("Ripple color"), colors, ClickColor::ALL.iter().position(|c| *c == h.color).unwrap_or(0))
            .width(CONTROL)
            .state(&state)
            .disabled(!ring_on)
            .place_in(cx)
            .in_layer(MENU_LAYER)
            .build(
                t,
                |s: &mut VideoEditorWindow| s.menus.entry("video.clicks.color".to_owned()).or_default(),
                |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
                    if let Some(&c) = ClickColor::ALL.get(i) {
                        s.edit(|e| e.clicks.color = c, None);
                    }
                    tx.instant();
                },
            )
            .key("video.clicks.color");
    let size =
        segments(t, &size_titles(), ClickSize::ALL.iter().position(|x| *x == h.size).unwrap_or(1), ring_on, tr("Ripple size"), |s, i| {
            s.edit(|e| e.clicks.size = ClickSize::ALL[i.min(2)], None)
        })
        .key("video.clicks.size");
    let style = segments_with_helps(
        t,
        &[tr("Outline"), tr("Filled")],
        &[tr("A ring line"), tr("A ring line over a see-through disc")],
        usize::from(h.style == ClickStyle::Filled),
        ring_on,
        tr("Ripple style"),
        |s, i| s.edit(|e| e.clicks.style = if i == 1 { ClickStyle::Filled } else { ClickStyle::Outline }, None),
    )
    .key("video.clicks.style");
    let motion_helps = [tr("The ring grows and fades"), tr("The ring stays still, then goes")];
    let motion = segments_with_helps(
        t,
        &[tr("Grow"), tr("Still")],
        &motion_helps,
        usize::from(!h.animates),
        ring_on,
        tr("Ripple motion"),
        |s, i| s.edit(|e| e.clicks.animates = i != 1, None),
    )
    .key("video.clicks.motion");
    body.child(check(t, tr("Press effect"), cursor.presses_on_click, has_clicks && cursor.is_visible, "video.clicks.press", |s, v| {
        s.edit(|e| e.cursor.presses_on_click = v, None)
    }))
    .child(caption(t, press_note, has_clicks, "video.clicks.pressNote"))
    .child(check(t, tr("Ripple"), h.is_visible, has_clicks, "video.clicks.ripple", |s, v| s.edit(|e| e.clicks.is_visible = v, None)))
    .child(caption(t, tr("A ring marks each click."), has_clicks, "video.clicks.rippleNote"))
    .child(Separator::horizontal().build(t).w(INNER))
    .child(line(t, tr("Color"), ring_on, color))
    .child(line(t, tr("Size"), ring_on, size))
    .child(line(t, tr("Style"), ring_on, style))
    .child(line(t, tr("Motion"), ring_on, motion))
}

fn keystrokes(s: &VideoEditorWindow, t: Theme, body: El) -> El {
    let k = s.project.edits.keystrokes;
    let on = k.is_visible;
    // What each choice keeps: Command or Control keys on macOS, Ctrl or Win keys on Windows.
    let shortcuts_help = if crate::actions::KeyLabels::windows_wording() {
        let name = crate::actions::windows_key_name;
        cornermark_l10n::tr_args(
            "Only keys pressed with {ctrl} or {win}",
            &[("ctrl", name(crate::actions::modifiers::CONTROL).into()), ("win", name(crate::actions::modifiers::COMMAND).into())],
        )
    } else {
        tr("Only keys pressed with Command or Control")
    };
    let keys_helps = [shortcuts_help, tr("Every key, typing included")];
    let keys = segments_with_helps(
        t,
        &[tr("Shortcuts"), tr("All keys")],
        &keys_helps,
        usize::from(k.keys == KeystrokeKeys::All),
        on,
        tr("Keys to show"),
        |s, i| s.edit(|e| e.keystrokes.keys = if i == 1 { KeystrokeKeys::All } else { KeystrokeKeys::Shortcuts }, None),
    )
    .key("video.keys.mode");
    let size =
        segments(t, &size_titles(), KeystrokeSize::ALL.iter().position(|x| *x == k.size).unwrap_or(1), on, tr("Badge size"), |s, i| {
            s.edit(|e| e.keystrokes.size = KeystrokeSize::ALL[i.min(2)], None)
        })
        .key("video.keys.size");
    let style = segments(t, &[tr("Dark"), tr("Light")], usize::from(k.theme == KeystrokeTheme::Light), on, tr("Badge style"), |s, i| {
        s.edit(|e| e.keystrokes.theme = if i == 1 { KeystrokeTheme::Light } else { KeystrokeTheme::Dark }, None)
    })
    .key("video.keys.style");
    let position =
        position_grid(t, k.position, on, tr("Badge position"), "video.keys.position", |s, p| s.edit(|e| e.keystrokes.position = p, None));
    body.child(check(t, tr("Show keystrokes"), on, true, "video.keys.show", |s, v| s.edit(|e| e.keystrokes.is_visible = v, None)))
        .child(line(t, tr("Keys"), on, keys))
        .child(line(t, tr("Size"), on, size))
        .child(line(t, tr("Style"), on, style))
        .child(line(t, tr("Position"), on, position))
}

fn camera(s: &VideoEditorWindow, t: Theme, body: El) -> El {
    let b = &s.project.edits.camera;
    let on = b.is_visible;
    let shapes = [tr("Circle"), tr("Square"), tr("Rectangle")];
    let shape_refs: Vec<&str> = shapes.iter().map(String::as_str).collect();
    let shape = Segments::symbols(&["circle", "square", "rectangle"], &shape_refs)
        .selected(CameraShape::ALL.iter().position(|x| *x == b.shape).unwrap_or(0))
        .disabled(!on)
        .build(t, |s: &mut VideoEditorWindow, i, tx: &mut Tx| {
            s.edit(|e| e.camera.shape = CameraShape::ALL[i.min(2)], None);
            tx.instant();
        })
        .label(tr("Camera shape"))
        .key("video.camera.shape");
    let size =
        segments(t, &size_titles(), CameraSize::ALL.iter().position(|x| *x == b.size).unwrap_or(1), on, tr("Camera size"), |s, i| {
            s.edit(|e| e.camera.size = CameraSize::ALL[i.min(2)], None)
        })
        .key("video.camera.size");
    let position =
        position_grid(t, b.position, on, tr("Camera position"), "video.camera.position", |s, p| s.edit(|e| e.camera.position = p, None));
    body.child(check(t, tr("Show camera"), on, true, "video.camera.show", |s, v| s.edit(|e| e.camera.is_visible = v, None)))
        .child(line(t, tr("Shape"), on, shape))
        .child(line(t, tr("Size"), on, size))
        .child(line(t, tr("Position"), on, position))
        .child(
            check(t, tr("Mirror camera"), b.is_mirrored, on, "video.camera.mirror", |s, v| s.edit(|e| e.camera.is_mirrored = v, None))
                .help(tr("Show the camera the way a mirror would")),
        )
}
