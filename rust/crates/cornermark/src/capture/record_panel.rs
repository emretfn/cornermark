//! The recording overlay's panel (Swift `RecordingPanel` in `CornermarkCapture`): the options
//! menu, what to film (area, window, full screen), its exact size and aspect, the sources the
//! recording takes besides the picture, and the three start buttons: Record MP4 (Return), Record
//! GIF (Option-Return) and Record Project (Shift-Return). It sits in the middle of the selection
//! once the selection has room for it, else under it, like the all-in-one toolbar.
//!
//! The buttons send the machine `Input::Toolbar` actions, so a start button ends the overlay with
//! `Finish::Record(style)`. What a source toggle and the help button do comes through [`Hooks`]:
//! the recording controller fills them; each source's ticket (R3 sound, R4 camera, R5 clicks and
//! keys) fills its toggle, and R7 the help window.

use std::sync::{Arc, Mutex};

use cornermark_core::geometry::{Point, Rect};
use cornermark_core::selection::{
    AspectLock, DisplayGeometry, Flow, Input, Intent, OverlayState, RecordingStyle, SelectionMachine, ToolbarAction, ToolbarMode,
};
use cornermark_design::look::{ButtonVariant, Selection, SurfaceStyle};
use cornermark_design::{
    Button, ComponentSize, IconButton, Role, Select, SelectItem, Separator, Surface, Theme, size, space, text as type_,
};
use cornermark_l10n::{tr, tr_args, tr_ctx, tr_plural};
use rune::{Cx, El, PopupItem, PopupMenu, Tx, el, row, text, text_input};

use super::overlay::{Pane, readout_number};
use super::toolbar::{Field, aspect_title};
use crate::settings::{RecordingPreferences, SharedStore, VideoQuality, lock};

/// What a recording takes besides the picture. The panel has one toggle for each (Swift
/// `RecordingSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordingSource {
    Microphone,
    SystemAudio,
    Camera,
    Clicks,
    Keystrokes,
}

impl RecordingSource {
    pub const ALL: [RecordingSource; 5] = [
        RecordingSource::Microphone,
        RecordingSource::SystemAudio,
        RecordingSource::Camera,
        RecordingSource::Clicks,
        RecordingSource::Keystrokes,
    ];

    /// Swift's raw value, for element keys and logs.
    pub fn raw(self) -> &'static str {
        match self {
            RecordingSource::Microphone => "microphone",
            RecordingSource::SystemAudio => "systemAudio",
            RecordingSource::Camera => "camera",
            RecordingSource::Clicks => "clicks",
            RecordingSource::Keystrokes => "keystrokes",
        }
    }

    pub fn name(self) -> String {
        match self {
            RecordingSource::Microphone => tr("Microphone"),
            RecordingSource::SystemAudio => tr("System audio"),
            RecordingSource::Camera => tr("Camera"),
            RecordingSource::Clicks => tr("Click highlights"),
            RecordingSource::Keystrokes => tr("Keystrokes"),
        }
    }

    /// The toggle's look (Swift `RecordingPanel.look`): the glyph while on, the slashed one while
    /// off, what turning it on does, and its help.
    pub fn look(self) -> (&'static str, &'static str, String, String) {
        match self {
            RecordingSource::Microphone => {
                ("mic.fill", "mic.slash", tr("Record microphone"), tr("Records your voice. Record GIF never records sound."))
            }
            RecordingSource::SystemAudio => (
                "speaker.wave.2.fill",
                "speaker.slash",
                tr("Record system audio"),
                if crate::actions::KeyLabels::windows_wording() {
                    tr("Records what your PC plays. Record GIF never records sound.")
                } else {
                    tr("Records what your Mac plays. Record GIF never records sound.")
                },
            ),
            RecordingSource::Camera => ("video.fill", "video.slash", tr("Show camera"), tr("Shows your camera in a bubble.")),
            RecordingSource::Clicks => {
                ("cursorarrow.click.2", "cursorarrow.slash", tr("Highlight clicks"), tr("Draws a ring where you click."))
            }
            RecordingSource::Keystrokes => (
                "keyboard.fill",
                "keyboard",
                tr("Show keystrokes"),
                tr("Shows the keys you press. Keys typed in password fields never show."),
            ),
        }
    }
}

/// One line about a source that needs attention (Swift `RecordingSources.Note`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceNote {
    /// A source someone wants but cannot have yet, and how to allow it.
    Blocked(String),
    /// Worth knowing before a start button is pressed.
    Hint(String),
    /// A permission prompt is open and its answer has not come back.
    Waiting(String),
}

impl SourceNote {
    pub fn text(&self) -> &str {
        match self {
            SourceNote::Blocked(t) | SourceNote::Hint(t) | SourceNote::Waiting(t) => t,
        }
    }
}

/// What the panel shows of the sources (Swift `RecordingSources`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordingSources {
    /// The sources the next recording takes.
    pub on: Vec<RecordingSource>,
    /// Sources whose permission request has no answer yet; their toggles take no clicks.
    pub pending: Vec<RecordingSource>,
    pub note: Option<SourceNote>,
}

/// What the panel reaches outside the overlay. The capturer fills the options from the settings;
/// the recording controller fills the sources ([`crate::recording::sources`]).
#[derive(Clone)]
pub struct Hooks {
    pub sources: Arc<dyn Fn() -> RecordingSources + Send + Sync>,
    /// A toggle was clicked.
    pub toggle: Arc<dyn Fn(RecordingSource) + Send + Sync>,
    /// The help button: a short explanation of project recordings (Swift `RecordingHelpWindow`, R7).
    pub help: Arc<dyn Fn() + Send + Sync>,
    pub settings: Option<SharedStore>,
}

impl Default for Hooks {
    fn default() -> Hooks {
        Hooks {
            sources: Arc::new(RecordingSources::default),
            toggle: Arc::new(|source| {
                crate::links::log(&format!("recording panel source={}: not available yet (recording)", source.raw()))
            }),
            help: Arc::new(|| crate::links::log("recording panel help: not available yet (R7)")),
            settings: None,
        }
    }
}

/// The hooks every pane shares.
pub type SharedHooks = Arc<Mutex<Hooks>>;

/// The panel's padding around its rows.
const PAD: f64 = space::S4 as f64;
const ROW: f64 = size::CONTROL_LARGE as f64;
const FIELD: f64 = 52.0;
const ASPECT: f64 = 72.0;
const TIMES: f64 = space::S16 as f64;
/// A divider and the space either side of it.
const DIVIDER: f64 = space::S8 as f64 * 2.0 + 1.0;
/// The check on a source toggle overflows its corner, so the toggles sit far enough apart.
const SOURCE_GAP: f64 = MARK_OVERFLOW + space::S4 as f64;
/// How far a selected toggle's check reaches past its tile (the design crate's `MARK_OVERFLOW`).
const MARK_OVERFLOW: f64 = 4.0;
/// Holds the longest note, Input Monitoring's, in two caption lines beside the toggles.
const NOTE_WIDTH: f64 = 264.0;

/// The top row without its aspect menu.
fn top_fixed() -> f64 {
    ROW + DIVIDER + 3.0 * ROW + 2.0 * f64::from(space::S4) + DIVIDER + FIELD + TIMES + FIELD + DIVIDER
}

/// The toggles and their note set the narrowest the panel can be; any width they need past the
/// top row goes to the aspect menu, so the top row still ends at the panel's edge (Swift
/// `RecordingPanel.init`).
fn aspect_width() -> f64 {
    let sources = 5.0 * (f64::from(size::CONTROL) + SOURCE_GAP) - SOURCE_GAP + f64::from(space::S12) + NOTE_WIDTH;
    ASPECT.max(sources - top_fixed())
}

fn content_width() -> f64 {
    top_fixed() + aspect_width()
}

/// The visible panel's size in points (Swift `RecordingPanel.pillRect`).
pub fn pill_size() -> (f64, f64) {
    let rows = ROW + 2.0 * PAD + f64::from(size::CONTROL) + 2.0 * PAD + ROW + PAD + 1.0 + PAD + ROW;
    (content_width() + 2.0 * PAD, rows + 2.0 * PAD)
}

/// Where the panel goes: the display that shows it and its rect in global points (y up), or `None`
/// when the overlay shows none (Swift `updateToolbar` for a recording): in the middle of what it
/// films once the selection has room for it with 12 pt around, else where the toolbar would go.
pub fn place(m: &SelectionMachine, pill: (f64, f64)) -> Option<(DisplayGeometry, Rect)> {
    if m.config.flow != Flow::Adjustable || m.config.intent != Intent::Record {
        return None;
    }
    let anchor = match &m.state {
        OverlayState::Armed | OverlayState::WindowHover(_) => None,
        OverlayState::Adjusting(sel, _) => Some(sel.rect),
        OverlayState::WindowPicked(w) => Some(w.frame),
        _ => return None,
    };
    let (pw, ph) = pill;
    let (display, mut origin) = match anchor {
        Some(anchor_rect) => {
            let display = m.chrome_display(&anchor_rect).unwrap_or_else(|| m.config.displays[0].clone());
            let f = display.frame;
            let part = anchor_rect.intersection(&f);
            let anchor = if part.is_empty() { anchor_rect } else { part };
            let mut o = Point::new(anchor.mid_x() - pw / 2.0, anchor.min_y() - 12.0 - ph);
            if anchor.width() - 24.0 >= pw && anchor.height() - 24.0 >= ph {
                o = Point::new(anchor.mid_x() - pw / 2.0, anchor.mid_y() - ph / 2.0);
            } else if o.y < f.min_y() + 8.0 {
                o.y = anchor.max_y() + 12.0;
                if o.y + ph > f.max_y() - 8.0 {
                    o.y = anchor.min_y() + 12.0;
                }
            }
            o.y = o.y.max(f.min_y() + 8.0).min(f.max_y() - ph - 8.0);
            (display, o)
        }
        None => {
            let display = m.display(m.cursor).unwrap_or_else(|| m.config.displays[0].clone());
            let f = display.frame;
            (display.clone(), Point::new(f.mid_x() - pw / 2.0, f.min_y() + 90.0))
        }
    };
    let f = display.frame;
    origin.x = origin.x.max(f.min_x() + 8.0).min(f.max_x() - pw - 8.0);
    origin = Point::new(origin.x.round(), origin.y.round());
    Some((display, Rect::new(origin.x, origin.y, pw, ph)))
}

/// What each start button leaves behind, for its tooltip and screen readers.
pub fn outcome(style: RecordingStyle) -> String {
    match style {
        RecordingStyle::Video => tr("Saves one MP4 to share right away, with the pointer drawn in"),
        RecordingStyle::Editing => {
            tr("Saves a project you can edit: pointer, clicks, keys, camera and sound stay separate until you export")
        }
        RecordingStyle::Gif => tr("Saves one animated GIF, without sound"),
    }
}

fn key_name(style: RecordingStyle) -> String {
    if crate::actions::KeyLabels::windows_wording() {
        let enter = cornermark_l10n::tr_ctx("Enter", "Windows key name");
        return match style {
            RecordingStyle::Video => enter,
            RecordingStyle::Editing => crate::actions::windows_shortcut(crate::actions::modifiers::SHIFT, &enter),
            RecordingStyle::Gif => crate::actions::windows_shortcut(crate::actions::modifiers::OPTION, &enter),
        };
    }
    match style {
        RecordingStyle::Video => tr("Return"),
        RecordingStyle::Editing => tr("Shift-Return"),
        RecordingStyle::Gif => tr("Option-Return"),
    }
}

fn style_key(style: RecordingStyle) -> &'static str {
    match style {
        RecordingStyle::Video => "video",
        RecordingStyle::Editing => "editing",
        RecordingStyle::Gif => "gif",
    }
}

fn quality_title(q: VideoQuality) -> String {
    match q {
        VideoQuality::High => tr("High"),
        VideoQuality::Medium => tr_ctx("Medium", "quality"),
        VideoQuality::Low => tr("Low"),
    }
}

/// The options menu (Swift `RecordingPanel.menu`): quality, frame rate and countdown under their
/// headings, then the switches. Item ids are Swift's identifiers without their prefix.
pub fn options_menu(p: &RecordingPreferences) -> PopupMenu {
    let item = |id: String, title: String, on: bool| PopupItem::new(id, title).checked(on);
    let heading = |id: &str, title: String| PopupItem::new(format!("heading.{id}"), title).enabled(false);
    let mut menu = PopupMenu::new().item(heading("quality", tr("Quality")));
    for q in [VideoQuality::High, VideoQuality::Medium, VideoQuality::Low] {
        menu = menu.item(item(format!("quality.{}", q.raw()), quality_title(q), p.quality == q));
    }
    menu = menu.item(heading("fps", tr("Frame Rate")));
    for f in RecordingPreferences::FPS_CHOICES {
        menu = menu.item(item(format!("fps.{f}"), tr_args("{fps} fps", &[("fps", f.into())]), p.fps == f));
    }
    menu = menu.item(heading("countdown", tr("Countdown")));
    for c in RecordingPreferences::COUNTDOWN_CHOICES {
        let title = if c == 0 { tr("Off") } else { tr_plural("{count} second", "{count} seconds", c) };
        menu = menu.item(item(format!("countdown.{c}"), title, p.countdown == c));
    }
    menu.separator()
        .item(item("cursor".into(), tr("Show Cursor"), p.show_cursor))
        .item(item("dim".into(), tr("Dim Outside the Area"), p.dim_outside))
        .item(item("notifications".into(), tr("Keep Notifications Out of the Video"), p.hide_notifications))
        .item(item("desktopIcons".into(), tr("Keep Desktop Icons Out of the Video"), p.hide_desktop_icons))
}

/// What picking `id` in the options menu changes. False for an id the menu does not have.
pub fn apply_option(p: &mut RecordingPreferences, id: &str) -> bool {
    let (group, value) = id.split_once('.').unwrap_or((id, ""));
    match (group, value) {
        ("quality", v) => match VideoQuality::from_raw(v) {
            Some(q) => p.quality = q,
            None => return false,
        },
        ("fps", v) => match v.parse::<i64>().ok().filter(|f| RecordingPreferences::FPS_CHOICES.contains(f)) {
            Some(f) => p.fps = f,
            None => return false,
        },
        ("countdown", v) => match v.parse::<i64>().ok().filter(|c| RecordingPreferences::COUNTDOWN_CHOICES.contains(c)) {
            Some(c) => p.countdown = c,
            None => return false,
        },
        ("cursor", "") => p.show_cursor = !p.show_cursor,
        ("dim", "") => p.dim_outside = !p.dim_outside,
        ("notifications", "") => p.hide_notifications = !p.hide_notifications,
        ("desktopIcons", "") => p.hide_desktop_icons = !p.hide_desktop_icons,
        _ => return false,
    }
    true
}

fn divider(t: Theme) -> El {
    row().h(ROW as f32).px(space::S8).center_y().child(Separator::vertical().build(t).h(size::CONTROL - space::S8))
}

/// A size field: editable while an area is selected, the picked window's size otherwise.
fn size_field(p: &Pane, t: Theme, field: Field, enabled: bool, shown: Option<f64>) -> El {
    let (edit, placeholder, key, label, hint) = match field {
        Field::Width => (&p.width_edit, tr("W"), "cornermark.record.width", tr("Width"), tr("Width in points")),
        Field::Height => (&p.height_edit, tr("H"), "cornermark.record.height", tr("Height"), tr("Height in points")),
    };
    let role = if enabled { Role::TextPrimary } else { Role::TextDisabled };
    let field_el = if enabled {
        text_input(edit, type_::READOUT)
            .key(key)
            .single_line()
            .placeholder(placeholder, t.c(Role::TextSecondary))
            .color(t.c(role))
            .align(rune::Align::Center)
            .w_full()
            .label(label)
            .on_edit(move |p: &mut Pane| match field {
                Field::Width => &mut p.width_edit,
                Field::Height => &mut p.height_edit,
            })
            .on_submit(move |p: &mut Pane, tx: &mut Tx| {
                tx.instant();
                tx.blur();
                p.commit_field(field);
            })
            .on_focus_change(move |p: &mut Pane, focused, tx: &mut Tx| {
                if !focused {
                    tx.instant();
                    p.commit_field(field);
                }
            })
    } else {
        let value = shown.map(|v| readout_number(v.round() as i64)).unwrap_or_default();
        let shown_text = if value.is_empty() { placeholder } else { value };
        row().key(key).w_full().justify_center().label(label).disabled(true).child(text(shown_text).font(type_::READOUT).color(t.c(role)))
    };
    row()
        .w(FIELD as f32)
        .h(size::CONTROL)
        .center_y()
        .radius(cornermark_design::radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .help(hint)
        .child(field_el)
}

fn start_button(t: Theme, style: RecordingStyle, ready: bool) -> El {
    let (title, variant, symbol, keys) = match style {
        RecordingStyle::Video => (tr("Record MP4"), ButtonVariant::Primary, Some("record.circle"), "\u{21A9}"),
        RecordingStyle::Gif => (tr("Record GIF"), ButtonVariant::Secondary, None, "\u{2325}\u{21A9}"),
        RecordingStyle::Editing => (tr("Record Project"), ButtonVariant::Secondary, None, "\u{21E7}\u{21A9}"),
    };
    let mut b = Button::new(title.clone()).variant(variant).size(ComponentSize::Large).shortcut(keys).disabled(!ready);
    if let Some(s) = symbol {
        b = b.symbol(s);
    }
    let key = key_name(style);
    b.build(t)
        .key(format!("cornermark.record.start.{}", style_key(style)))
        .label(tr_args("{title}, {key}", &[("title", title.into()), ("key", key.clone().into())]))
        .help(tr_args("{outcome} ({key})", &[("outcome", outcome(style).into()), ("key", key.into())]))
        .on_press(move |p: &mut Pane, tx: &mut Tx| {
            tx.instant();
            p.send(Input::Toolbar(ToolbarAction::Record(style)));
        })
}

fn source_toggle(t: Theme, source: RecordingSource, state: &RecordingSources) -> El {
    let on = state.on.contains(&source);
    let waiting = state.pending.contains(&source);
    let (on_glyph, off_glyph, action, help) = source.look();
    let tip = if waiting {
        tr_args("{action} (waiting for permission)", &[("action", action.into())])
    } else if on {
        tr_args("{action} (on)", &[("action", action.into())])
    } else {
        tr_args("{action} (off)", &[("action", action.into())])
    };
    let spoken_help = if waiting { tr_args("Waiting for permission. {help}", &[("help", help.into())]) } else { help };
    IconButton::new(if on { on_glyph } else { off_glyph }, source.name())
        .selection(Selection::Tile)
        .selected(on)
        .marks_selection(Role::BgHud)
        // The keyboard has no slashed glyph, so the toggle draws the slash over the outlined one.
        .slashes_glyph(!on && !off_glyph.contains("slash"))
        .disabled(waiting)
        .value(if on { "1" } else { "0" })
        .build(t)
        .key(format!("cornermark.record.source.{}", source.raw()))
        .role("checkbox")
        .help(tip)
        .description(spoken_help)
        .on_press(move |p: &mut Pane, tx: &mut Tx| {
            tx.instant();
            let toggle = p.panel.lock().unwrap_or_else(|e| e.into_inner()).toggle.clone();
            toggle(source);
            p.revision += 1;
        })
}

/// The panel at `local` (`[x, y, w, h]` in the pane's points, y down).
pub fn view(p: &Pane, m: &SelectionMachine, local: [f64; 4], t: Theme, cx: &Cx<Pane>) -> El {
    let hooks = p.panel.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let sources = (hooks.sources)();
    let mode = m.recording_mode();
    let (editable, ready, shown) = match &m.state {
        OverlayState::Adjusting(sel, gesture) => (true, gesture.is_none(), Some((sel.rect.width(), sel.rect.height()))),
        OverlayState::WindowPicked(w) => (false, true, Some((w.frame.width(), w.frame.height()))),
        _ => (false, false, None),
    };

    // The top row: options, what to film, its size, its aspect.
    let mut top = row().h(ROW as f32).items_center();
    top = top.child(
        IconButton::new("slider.horizontal.3", tr("Recording options"))
            .size(ComponentSize::Large)
            .build(t)
            .key("cornermark.record.options")
            .role("button")
            .description(tr("Quality, frame rate, countdown and what the recording shows or leaves out."))
            .on_press(|p: &mut Pane, tx: &mut Tx| {
                tx.instant();
                let Some(settings) = p.panel.lock().unwrap_or_else(|e| e.into_inner()).settings.clone() else { return };
                let menu = options_menu(&lock(&settings).value().recording);
                tx.popup_menu(menu, "cornermark.record.options", move |p: &mut Pane, picked, _| {
                    let Some(id) = picked else { return };
                    let mut changed = false;
                    lock(&settings).update(|v| changed = apply_option(&mut v.recording, id));
                    if changed {
                        crate::links::log(&format!("recording panel option={id}"));
                        p.revision += 1;
                    }
                });
            }),
    );
    top = top.child(divider(t));
    let targets = [
        (ToolbarMode::Area, "rectangle.dashed", tr("Area"), "area"),
        (ToolbarMode::Window, "macwindow", tr("Window"), "window"),
        (ToolbarMode::Fullscreen, "display", tr("Fullscreen"), "fullscreen"),
    ];
    for (i, (target, symbol, label, key)) in targets.into_iter().enumerate() {
        if i > 0 {
            top = top.child(el().w(space::S4));
        }
        top = top.child(
            IconButton::new(symbol, label)
                .size(ComponentSize::Large)
                .selected(target == mode)
                .build(t)
                .key(format!("cornermark.record.target.{key}"))
                .on_press(move |p: &mut Pane, tx: &mut Tx| {
                    tx.instant();
                    p.send(Input::Toolbar(ToolbarAction::Mode(target)));
                }),
        );
    }
    top = top.child(divider(t));
    top = top
        .child(size_field(p, t, Field::Width, editable, shown.map(|s| s.0)))
        .child(row().w(TIMES as f32).justify_center().child(text("×").font(type_::CAPTION).color(t.c(Role::TextSecondary))))
        .child(size_field(p, t, Field::Height, editable, shown.map(|s| s.1)));
    top = top.child(divider(t));
    let items: Vec<SelectItem> = AspectLock::PRESETS.iter().map(|l| SelectItem::new(aspect_title(*l))).collect();
    let picked = AspectLock::PRESETS.iter().position(|l| *l == m.config.aspect).unwrap_or(0);
    top = top.child(
        Select::new("cornermark.record.aspect", tr("Aspect ratio"), items, picked)
            .width(aspect_width() as f32)
            .state(&p.aspect_menu)
            .disabled(mode == ToolbarMode::Window)
            .place_in(cx)
            .build(
                t,
                |p: &mut Pane| &mut p.aspect_menu,
                |p: &mut Pane, i, tx: &mut Tx| {
                    tx.instant();
                    if let Some(lock) = AspectLock::PRESETS.get(i) {
                        p.send(Input::Toolbar(ToolbarAction::Aspect(*lock)));
                    }
                },
            ),
    );

    // The sources and their note.
    let mut middle = row().h(size::CONTROL).items_center();
    for (i, source) in RecordingSource::ALL.into_iter().enumerate() {
        if i > 0 {
            middle = middle.child(el().w(SOURCE_GAP as f32));
        }
        middle = middle.child(source_toggle(t, source, &sources));
    }
    if let Some(note) = &sources.note {
        let ink = if matches!(note, SourceNote::Hint(_)) { Role::TextSecondary } else { Role::TextPrimary };
        middle = middle.child(el().w(space::S12)).child(
            text(note.text().to_owned()).key("cornermark.record.sources.note").font(type_::CAPTION).color(t.c(ink)).max_lines(2).grow(1.0),
        );
    }

    // Record MP4 and Record GIF share a row; Record Project sits apart with the help button.
    let quick = row()
        .h(ROW as f32)
        .gap(space::S4)
        .child(start_button(t, RecordingStyle::Video, ready).grow(1.0))
        .child(start_button(t, RecordingStyle::Gif, ready).grow(1.0));
    let project = row().h(ROW as f32).gap(space::S4).child(start_button(t, RecordingStyle::Editing, ready).grow(1.0)).child(
        IconButton::new("questionmark.circle", tr("What is a project recording?"))
            .size(ComponentSize::Large)
            .build(t)
            .key("cornermark.record.help")
            .description(tr("Opens a short explanation of project recordings."))
            .on_press(|p: &mut Pane, tx: &mut Tx| {
                tx.instant();
                let help = p.panel.lock().unwrap_or_else(|e| e.into_inner()).help.clone();
                help();
            }),
    );
    let rule = Separator::horizontal().build(t);

    let content = rune::col()
        .w(content_width() as f32)
        .child(top)
        .child(el().h((2.0 * PAD) as f32))
        .child(middle)
        .child(el().h((2.0 * PAD) as f32))
        .child(quick)
        .child(el().h(PAD as f32))
        .child(rule)
        .child(el().h(PAD as f32))
        .child(project);
    Surface::new(SurfaceStyle::Hud)
        .build(t)
        .key("cornermark.record.panel")
        .label(tr("Recording"))
        .dir(if cornermark_l10n::is_right_to_left() { rune::Direction::Rtl } else { rune::Direction::Ltr })
        .size(local[2] as f32, local[3] as f32)
        .pin(Some(local[0] as f32), Some(local[1] as f32), None, None)
        .padding(PAD as f32)
        // Its background takes the pointer, so clicking it never starts a selection under it.
        .on_drag(|_: &mut Pane, _, tx: &mut Tx| tx.instant())
        .child(content)
}
