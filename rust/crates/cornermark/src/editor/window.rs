//! The editor window (Swift `EditorWindowController`, `CanvasView`, `CanvasScrollView`): a
//! toolbar row under the transparent title bar (tools, undo and redo, Save, Copy), and the canvas
//! centred on the canvas colour, fitted to the window and never enlarged past 100%.

use std::path::PathBuf;
use std::sync::Arc;

use cornermark_core::document::{Document, TextStylePreset};
use cornermark_core::geometry::{Point, Rect};
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, IconButton, Role, Segments, SelectState, Srgb, Theme, space};
use cornermark_l10n::{Subscription, tr, tr_args};
use cornermark_render::{Assets, FontText, Image, dpi, render};
use rune::{App, AppSpec, Cursor, Cx, Direction, El, ImageFilter, Key, KeyEvent, Phase, TextStyle, Tx, col, el, row, text_input};

use super::display::Display;
use super::handles::{self, HandleKind};
use super::model::EditorModel;
use super::property_bar::{self, property_bar};
use super::tools::{InputModel, Tool, ToolStyle};
use crate::capture::output::{Hud, Outputs};
use crate::language;

/// Swift's editor window: 1280 × 860, at least 1080 × 600.
pub const SIZE: (f32, f32) = (1280.0, 860.0);
pub const MIN_SIZE: (f32, f32) = (1080.0, 600.0);
/// Space around the canvas (Swift `CanvasView.margin`).
pub const MARGIN: f32 = 40.0;
/// The toolbar row's height under the title bar.
const TOOLBAR: f32 = 52.0;

/// Runs when an editor window closes, with the document it ended on (Swift `onClose`).
pub type OnClose = Arc<dyn Fn(&Document, &Assets) + Send + Sync>;

/// Asks where to save, the file name filled in; `None` when cancelled.
pub type SavePanel = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What the editor reaches outside its window. [`Services::live`] is the real system.
#[derive(Clone)]
pub struct Services {
    /// The clipboard and the clock (the capture's outputs).
    pub outputs: Arc<dyn Outputs>,
    /// Shows a confirmation ("Copied", "Saved …").
    pub notify: Arc<dyn Fn(Hud) + Send + Sync>,
    /// Asks where to save, `name` filled in (Swift `NSSavePanel`); `None` when cancelled.
    pub save_panel: SavePanel,
}

impl Services {
    pub fn live(outputs: Arc<dyn Outputs>, notify: Arc<dyn Fn(Hud) + Send + Sync>) -> Services {
        Services { outputs, notify, save_panel: Arc::new(cornermark_platform::save_image_file) }
    }

    /// Nothing reaches the system: copies vanish, saves are refused, confirmations are dropped.
    pub fn inert() -> Services {
        struct NoOutputs;
        impl Outputs for NoOutputs {
            fn copy_png(&self, _: &[u8]) -> bool {
                false
            }
            fn play_sound(&self) {}
            fn now(&self) -> [i32; 6] {
                [2026, 1, 1, 0, 0, 0]
            }
            fn default_save_folder(&self) -> PathBuf {
                std::env::temp_dir()
            }
        }
        Services { outputs: Arc::new(NoOutputs), notify: Arc::new(|_| {}), save_panel: Arc::new(|_| None) }
    }
}

/// One editor window's state.
pub struct EditorWindow {
    pub model: EditorModel,
    pub assets: Assets,
    pub display: Display,
    pub services: Services,
    /// The canvas area's rect in window points, as last laid out.
    pub viewport: [f32; 4],
    /// [`cornermark_l10n::revision`] the view last saw.
    pub language_revision: u64,
    /// The property bar's Look menu.
    pub text_style_menu: SelectState,
    /// What closing the window does with the document.
    pub on_close: Option<OnClose>,
    language: Option<Subscription>,
}

impl EditorWindow {
    /// A window on `image` (a capture at `point_scale` pixels per point).
    pub fn new(image: Image, point_scale: f64, services: Services) -> EditorWindow {
        let assets = Assets::new();
        let doc =
            Document::new("base", cornermark_core::geometry::Size::new(f64::from(image.width()), f64::from(image.height())), point_scale);
        assets.insert("base", image);
        EditorWindow::with_document(doc, assets, services)
    }

    /// A window on a document and its assets (a capture's saved edit).
    pub fn with_document(doc: Document, assets: Assets, services: Services) -> EditorWindow {
        let display = Display::new(&doc, &assets);
        let mut w = EditorWindow {
            model: EditorModel::new(doc),
            assets,
            display,
            services,
            viewport: [0.0, TOOLBAR + property_bar::HEIGHT, SIZE.0, SIZE.1 - TOOLBAR - property_bar::HEIGHT],
            language_revision: cornermark_l10n::revision(),
            text_style_menu: SelectState::default(),
            on_close: None,
            language: None,
        };
        w.refresh();
        w
    }

    /// Brings the canvas up to the model.
    pub fn refresh(&mut self) {
        let (live, hidden) = self.model.live();
        self.display.sync(self.model.document(), &self.assets, self.model.revision(), live.as_ref(), hidden);
    }

    /// Screen points per canvas pixel: fitted into the canvas area less its margins, at most 1.
    pub fn zoom(&self) -> f64 {
        let (cw, ch) = self.display.size();
        let (aw, ah) = (f64::from(self.viewport[2] - 2.0 * MARGIN), f64::from(self.viewport[3] - 2.0 * MARGIN));
        (aw / f64::from(cw.max(1))).min(ah / f64::from(ch.max(1))).clamp(0.01, 1.0)
    }

    /// A point in the canvas element (window points from its top-left) in source pixels.
    pub fn source_point(&self, x: f32, y: f32) -> Point {
        let z = self.zoom();
        self.display.plan.canvas_to_source.apply(Point::new(f64::from(x) / z, f64::from(y) / z))
    }

    /// Screen points per source pixel.
    pub fn screen_scale(&self) -> f64 {
        self.display.plan.scale() * self.zoom()
    }

    pub fn press(&mut self, x: f32, y: f32, shift: bool) {
        self.press_clicks(x, y, shift, 1);
    }

    /// A press that is the `clicks`th of a run (2 = double click).
    pub fn press_clicks(&mut self, x: f32, y: f32, shift: bool, clicks: u32) {
        let at = self.source_point(x, y);
        self.model.press_clicks(at, self.screen_scale(), shift, clicks);
        self.refresh();
    }

    /// A property-bar edit (see [`EditorModel::edit_style`]).
    pub fn edit_style(&mut self, edit: impl FnOnce(&mut ToolStyle), key: &str) {
        self.model.edit_style(edit, key);
        self.refresh();
    }

    /// Closes the inline text editor, writing its text (Swift `commitText`).
    pub fn commit_text(&mut self) {
        self.model.commit_text();
        self.refresh();
    }

    pub fn drag(&mut self, x: f32, y: f32, shift: bool) {
        let at = self.source_point(x, y);
        self.model.drag(at, self.screen_scale(), shift);
        self.refresh();
    }

    pub fn release(&mut self) {
        self.model.release();
        self.refresh();
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool.available() {
            self.model.set_tool(tool);
            self.refresh();
        }
    }

    pub fn undo(&mut self) {
        self.model.undo();
        self.refresh();
    }

    pub fn redo(&mut self) {
        self.model.redo();
        self.refresh();
    }

    /// The finished picture: what Copy and Save write (Swift `renderedImage`).
    pub fn rendered(&self) -> Image {
        render(self.model.document(), &self.assets)
    }

    /// PNG bytes marked with the capture's DPI (Swift `Exporter.data(… .png, dpi:)`).
    pub fn png(&self) -> Vec<u8> {
        self.rendered().encode_png(Some(dpi(self.model.document())))
    }

    /// Copy (Swift `copyToPasteboard`): the PNG on the clipboard, then "Copied".
    pub fn copy(&self) -> bool {
        let ok = self.services.outputs.copy_png(&self.png());
        if ok {
            (self.services.notify)(Hud::done(&tr("Copied")));
        }
        ok
    }

    /// Save (Swift `presentSaveImagePanel` + `exportImage`): asks where, then writes PNG, or JPEG
    /// for a `.jpg`/`.jpeg` name.
    pub fn save(&self) -> Option<PathBuf> {
        let path = (self.services.save_panel)("Cornermark.png")?;
        match self.export(&path) {
            Ok(()) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (self.services.notify)(Hud::done(&tr_args("Saved {name}", &[("name", name.into())])));
                Some(path)
            }
            Err(e) => {
                eprintln!("cornermark: editor save failed: {e}");
                (self.services.notify)(Hud::warning(&tr("Could not save")));
                None
            }
        }
    }

    /// Writes the picture to `path` in the format its extension names (Swift `exportImage`).
    pub fn export(&self, path: &std::path::Path) -> std::io::Result<()> {
        let jpeg = path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg"));
        let bytes = if jpeg {
            let image = self.rendered();
            let bitmap = cornermark_capture::Bitmap::new(image.width(), image.height(), image.shared());
            crate::capture::output::encode(&bitmap, crate::settings::SaveFormat::Jpeg)?
        } else {
            self.png()
        };
        let folder = path.parent().unwrap_or(std::path::Path::new("."));
        let partial = folder.join(format!(".{}.partial", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
        std::fs::write(&partial, bytes)?;
        std::fs::rename(&partial, path)
    }

    /// The editor's keys (Swift `EditorWindowController.commands`, the ones E1 ports): ⌘Z, ⇧⌘Z,
    /// ⌘C, ⌘S, Esc, Delete, the arrows (Shift: ×10) and the tools' letters. True when used.
    pub fn key(&mut self, e: &KeyEvent) -> bool {
        let m = e.mods;
        // The inline text editor has the keys; Esc closes it.
        if self.model.text_session().is_some() {
            if e.key == Key::Escape {
                self.commit_text();
                return true;
            }
            return false;
        }
        if m.alt || (m.ctrl && !m.cmd) {
            return false;
        }
        if e.is_command('z') {
            if m.shift {
                self.redo()
            } else {
                self.undo()
            }
            return true;
        }
        if e.is_command('c') {
            self.copy();
            return true;
        }
        if e.is_command('s') && !m.shift {
            self.save();
            return true;
        }
        match &e.key {
            Key::Escape => {
                self.model.escape();
                self.refresh();
            }
            Key::Backspace | Key::Delete => {
                self.model.delete_selection();
                self.refresh();
            }
            Key::Left | Key::Right | Key::Up | Key::Down if !m.cmd => {
                let step = if m.shift { 10.0 } else { 1.0 };
                let (dx, dy) = match e.key {
                    Key::Left => (-1.0, 0.0),
                    Key::Right => (1.0, 0.0),
                    Key::Up => (0.0, -1.0),
                    _ => (0.0, 1.0),
                };
                self.model.nudge(dx, dy, step);
                self.refresh();
            }
            Key::Text(t) if !m.cmd => {
                let mut chars = t.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else { return false };
                match Tool::for_key(c.to_ascii_lowercase(), m.shift).filter(|t| t.available()) {
                    Some(tool) => self.set_tool(tool),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }
}

fn view(s: &EditorWindow, cx: &mut Cx<EditorWindow>) -> El {
    let t = Theme::from_cx(cx);
    col()
        .key("editor.window")
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(toolbar(s, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(property_bar(s, cx, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(canvas_area(s, t))
        .child(el().absolute(0.0, 0.0).w_full().h_full().overlay_target(property_bar::MENU_LAYER))
}

fn toolbar(s: &EditorWindow, t: Theme) -> El {
    let tools: Vec<Tool> = Tool::ALL.into_iter().filter(|t| t.available()).collect();
    let specs: Vec<_> = tools.iter().map(|t| t.spec()).collect();
    let symbols: Vec<&str> = specs.iter().map(|s| s.symbol).collect();
    let labels: Vec<String> = specs
        .iter()
        .map(|s| tr_args("{tool} ({key})", &[("tool", s.title.text().into()), ("key", s.key.to_ascii_uppercase().to_string().into())]))
        .collect();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let selected = tools.iter().position(|&x| x == s.model.tool()).unwrap_or(0);
    let picker = Segments::symbols(&symbols, &label_refs).selected(selected).build(t, move |s: &mut EditorWindow, i, tx: &mut Tx| {
        s.set_tool(tools[i]);
        tx.instant();
    });
    let undo = IconButton::new("arrow.uturn.backward", tr("Undo")).disabled(!s.model.can_undo()).build(t).key("toolbar.undo").on_press(
        |s: &mut EditorWindow, tx: &mut Tx| {
            s.undo();
            tx.instant();
        },
    );
    let redo = IconButton::new("arrow.uturn.forward", tr("Redo")).disabled(!s.model.can_redo()).build(t).key("toolbar.redo").on_press(
        |s: &mut EditorWindow, tx: &mut Tx| {
            s.redo();
            tx.instant();
        },
    );
    let save = IconButton::new("square.and.arrow.down", tr("Save image… (⌘S)")).build(t).key("toolbar.save").on_press(
        |s: &mut EditorWindow, _: &mut Tx| {
            s.save();
        },
    );
    let copy = Button::new(tr("Copy"))
        .variant(ButtonVariant::Primary)
        .size(ComponentSize::Regular)
        .build(t)
        .key("toolbar.copy")
        .help(tr("Copy (⌘C)"))
        .on_press(|s: &mut EditorWindow, _: &mut Tx| {
            s.copy();
        });
    row()
        .key("editor.toolbar")
        .w_full()
        .h(TOOLBAR)
        .items_center()
        // Room for the window buttons under the transparent title bar.
        .pl(80.0)
        .pr(space::S12)
        .gap(space::S8)
        .window_drag()
        .child(picker.key("toolbar.tools"))
        .child(el().w(1.0).h(20.0).fill(t.c(Role::Separator)))
        .child(row().key("toolbar.history").gap(space::S4).child(undo).child(redo))
        .child(el().grow(1.0))
        .child(save)
        .child(copy)
}

fn canvas_area(s: &EditorWindow, t: Theme) -> El {
    let z = s.zoom() as f32;
    let (cw, ch) = s.display.size();
    let (w, h) = (cw as f32 * z, ch as f32 * z);
    let mut canvas = el()
        .key("editor.canvas")
        .size(w, h)
        .pixels(&s.display.pixels)
        .image_filter(if z < 1.0 { ImageFilter::Linear } else { ImageFilter::Nearest })
        .border(1.0, t.c(Role::ImageOutline))
        .cursor(match s.model.tool().spec().input {
            InputModel::Select | InputModel::Inert => Cursor::Default,
            InputModel::Text => Cursor::Text,
            _ => Cursor::Crosshair,
        })
        .hit()
        .on_drag(|s: &mut EditorWindow, drag, tx: &mut Tx| {
            tx.instant();
            let shift = tx.mods().shift;
            match drag.phase {
                Phase::Down => s.press_clicks(drag.x, drag.y, shift, drag.clicks),
                Phase::Move => s.drag(drag.x, drag.y, shift),
                Phase::Up if drag.cancelled() || drag.escaped() => {
                    s.model.escape();
                    s.refresh();
                }
                Phase::Up => {
                    s.drag(drag.x, drag.y, shift);
                    s.release();
                }
            }
        });
    if let Some(a) = s.model.displayed_selection() {
        let to_view = |p: Point| {
            let c = s.display.plan.source_to_canvas.apply(p);
            (c.x as f32 * z, c.y as f32 * z)
        };
        let r: Rect = s.display.plan.source_to_canvas.apply_rect(&a.bounds(&FontText));
        let (x, y) = (r.min_x() as f32 * z, r.min_y() as f32 * z);
        canvas = canvas.child(
            el().key("editor.selection")
                .size(r.width() as f32 * z + 2.0, r.height() as f32 * z + 2.0)
                .pin(Some(x - 1.0), Some(y - 1.0), None, None)
                .border(1.5, t.c(Role::SelectionStroke)),
        );
        for (i, h) in handles::handles(&a).into_iter().enumerate() {
            let (cx, cy) = to_view(h.position);
            canvas = canvas.child(handle(t, h.kind, cx, cy).key(format!("editor.handle.{i}")));
        }
    }
    if let Some(field) = text_editor(s, t, z) {
        canvas = canvas.child(field);
    }
    el().key("editor.canvasArea")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .fill(t.c(Role::BgCanvas))
        .center()
        // A capture is never mirrored, whatever the language.
        .dir(Direction::Ltr)
        .on_layout(|s: &mut EditorWindow, r| s.viewport = r)
        .child(canvas)
}

/// A selection handle centred on (`x`, `y`) in canvas points (Swift `drawSelection`): squares on
/// a rect's edges, dots on line ends and a counter's size, an accent dot for a curve's bend.
fn handle(t: Theme, kind: HandleKind, x: f32, y: f32) -> El {
    let (side, fill, round) = match kind {
        HandleKind::Edge { .. } => (9.0, Role::SelectionStroke, false),
        HandleKind::Endpoint(_) | HandleKind::Radius => (9.0, Role::SelectionStroke, true),
        HandleKind::Control => (11.0, Role::AccentSolid, true),
    };
    el().size(side, side)
        .pin(Some(x - side / 2.0), Some(y - side / 2.0), None, None)
        .radius(if round { side / 2.0 } else { 0.0 })
        .fill(t.c(fill))
        .border(1.0, t.c(Role::SelectionHalo))
}

/// Swift `CanvasView.padding`: the room a pill or banner keeps around its text.
fn text_padding(style: TextStylePreset, size: f32) -> (f32, f32) {
    match style {
        TextStylePreset::Pill => (size * 0.55, size * 0.28),
        TextStylePreset::Banner => (size * 0.7, size * 0.4),
        _ => (0.0, 0.0),
    }
}

/// The inline text editor over the canvas (Swift `InlineTextView`): at the text's origin, in the
/// Text tool's look at the zoomed size, multi-line; Return breaks a line, ⌘Return and Esc commit.
fn text_editor(s: &EditorWindow, t: Theme, z: f32) -> Option<El> {
    let session = s.model.text_session()?;
    let style = s.model.style(Tool::Text);
    let size = (style.font_size * s.screen_scale()) as f32;
    let font = match style.text_style {
        TextStylePreset::Mono => TextStyle::new(size, 400.0).mono(),
        TextStylePreset::Plain => TextStyle::new(size, 400.0),
        _ => TextStyle::new(size, 600.0),
    }
    .lh(size * 1.2);
    let filled = matches!(style.text_style, TextStylePreset::Pill | TextStylePreset::Banner);
    let rgba = |c: cornermark_core::document::Rgba| Srgb { r: c.r, g: c.g, b: c.b, a: c.a }.to_rune();
    let ink = if filled { rgba(style.color.contrasting()) } else { rgba(style.color) };
    let (px, py) = text_padding(style.text_style, size);
    let origin = s.display.plan.source_to_canvas.apply(session.origin);
    let (x, y) = (origin.x as f32 * z, origin.y as f32 * z);
    let field = text_input(&session.edit, font)
        .color(ink)
        .caret(ink, t.c(Role::SelectionStroke).alpha(0.35))
        .return_inserts_newline(true)
        .min_w(size * 0.5)
        .label(tr("Text"))
        .on_edit(|s: &mut EditorWindow| s.model.text_edit_mut())
        .on_submit(|s: &mut EditorWindow, tx: &mut Tx| {
            s.commit_text();
            tx.instant();
        })
        // Esc commits (Swift `InlineTextView.keyDown`), before the field would take it.
        .on_key_preview(|s: &mut EditorWindow, e: &KeyEvent, tx: &mut Tx| {
            if e.key != Key::Escape {
                return false;
            }
            s.commit_text();
            tx.instant();
            true
        });
    let mut frame = el()
        .key("canvas.textEditor")
        .pin(Some(x), Some(y), None, None)
        .px(px + 1.0)
        .py(py)
        .border(1.0, t.c(Role::SelectionStroke))
        .child(field.key("canvas.textEditor.field"));
    if filled {
        frame = frame.fill(rgba(style.color));
    }
    if style.text_style == TextStylePreset::Pill {
        frame = frame.radius((size * 1.2 + py * 2.0) / 2.0);
    }
    Some(frame)
}

/// Escape and the editor's keys.
fn on_key(s: &mut EditorWindow, e: &KeyEvent, tx: &mut Tx) -> bool {
    let used = s.key(e);
    if used {
        tx.instant();
    }
    used
}

fn init() -> EditorWindow {
    EditorWindow::new(Image::filled(1, 1, [0, 0, 0, 0]), 1.0, Services::inert())
}

/// The window closes: an open text editor commits, then the document goes to `on_close`.
fn on_window_close(s: &mut EditorWindow, _: &mut Tx) {
    s.model.commit_text();
    if let Some(f) = s.on_close.take() {
        f(s.model.document(), &s.assets);
    }
}

/// An editor on `image` as an app of its own: what [`super::open`] wraps for the running app,
/// and what headless tests and tools render.
pub fn app(image: Image, point_scale: f64, services: Services) -> App<EditorWindow> {
    let assets = Assets::new();
    let doc = Document::new("base", cornermark_core::geometry::Size::new(f64::from(image.width()), f64::from(image.height())), point_scale);
    assets.insert("base", image);
    document_app(doc, assets, services, None)
}

/// An editor on a document (a capture's saved edit); `on_close` gets the document when the
/// window closes.
pub fn document_app(doc: Document, assets: Assets, services: Services, on_close: Option<OnClose>) -> App<EditorWindow> {
    cornermark_design::register_fonts();
    let app = App::new(AppSpec {
        families: cornermark_design::FAMILIES,
        on_key: Some(on_key),
        min_size: Some(MIN_SIZE),
        ..AppSpec::new("Cornermark", SIZE, init, view)
    })
    .chrome(rune::Chrome { full_size_content: true, traffic_lights: None, drag_regions: true })
    .on_close(on_window_close);
    let handle = app.handle();
    let follow = handle.clone();
    handle.update(move |s, _| {
        *s = EditorWindow::with_document(doc, assets, services);
        s.on_close = on_close;
        s.language = Some(cornermark_l10n::on_change(move |_| {
            let revision = cornermark_l10n::revision();
            follow.update(move |s, _| s.language_revision = revision);
        }));
    });
    app
}

/// Opens the editor in the running app as a window of its own, keyed `key`.
pub fn spec(key: &str, image: Image, point_scale: f64, services: Services) -> rune::WindowSpec<EditorWindow> {
    rune::WindowSpec::from_app(key, app(image, point_scale, services))
}
