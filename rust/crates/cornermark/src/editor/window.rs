//! The editor window (Swift `EditorWindowController`, `CanvasView`, `CanvasScrollView`): a
//! toolbar row under the transparent title bar (tools, undo and redo, Save, Copy), and the canvas
//! centred on the canvas colour, fitted to the window and never enlarged past 100%.

use std::path::PathBuf;
use std::sync::Arc;

use std::collections::BTreeMap;

use cornermark_core::document::{Annotation, AnnotationKind, Document, EditCommand, Rgba, TextStylePreset};
use cornermark_core::geometry::{Point, Rect};
use cornermark_design::look::ButtonVariant;
use cornermark_design::{Button, ComponentSize, IconButton, Role, Segments, SelectState, Srgb, Theme, Tracking, radius, size, space};
use cornermark_l10n::{Subscription, tr, tr_args};
use cornermark_render::{Assets, FontText, Image, dpi, render};
use rune::{
    App, AppSpec, Cursor, Cx, Direction, El, ImageFilter, Key, KeyEvent, MagnifyEvent, Phase, TextEdit, TextStyle, Tx, col, el, row,
    text_input,
};

use super::display::Display;
use super::eyedropper::{ColorSampler, NoSampler};
use super::handles::{self, HandleKind};
use super::model::EditorModel;
use super::prefs::Prefs;
use super::tools::{InputModel, Tool, ToolStyle};
use super::{bars, panel};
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
    /// Asks for a picture to open (Swift `NSOpenPanel`, image types); `None` when cancelled.
    pub open_image: OpenImage,
    /// The system colour picker on a colour (Swift `NSColorWell`); `None` when cancelled.
    pub pick_color: PickColor,
    /// What the editor remembers between windows (background presets).
    pub prefs: Prefs,
    /// Asks where to save an image project (Swift's Save Project panel); `None` when cancelled.
    pub save_project_panel: SavePanel,
    /// The picture on the clipboard, as file bytes (PNG, else TIFF); `None` when there is none.
    pub paste: Paste,
    /// Pins a picture to the screen at a scale (Swift `onPin`).
    pub pin: PinImage,
    /// A modal alert: message and detail (Swift `NSAlert(error:)` on the window).
    pub alert: Alert,
    /// The screen eyedropper.
    pub sampler: Arc<dyn ColorSampler>,
}

/// Reads the clipboard's picture.
pub type Paste = Arc<dyn Fn() -> Option<Vec<u8>> + Send + Sync>;
/// Pins a picture at a point scale.
pub type PinImage = Arc<dyn Fn(Image, f64) + Send + Sync>;
/// Shows an alert with a message and a detail.
pub type Alert = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// Asks for a picture to open.
pub type OpenImage = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;
/// Picks a colour, starting from the given one.
pub type PickColor = Arc<dyn Fn(Rgba) -> Option<Rgba> + Send + Sync>;

impl Services {
    pub fn live(outputs: Arc<dyn Outputs>, notify: Arc<dyn Fn(Hud) + Send + Sync>) -> Services {
        Services {
            outputs,
            notify,
            save_panel: Arc::new(cornermark_platform::save_image_file),
            open_image: Arc::new(cornermark_platform::open_image_file),
            pick_color: Arc::new(|c: Rgba| cornermark_platform::pick_color([c.r, c.g, c.b, c.a]).map(|[r, g, b, a]| Rgba::new(r, g, b, a))),
            prefs: Prefs::memory(),
            save_project_panel: Arc::new(cornermark_platform::save_project_file),
            paste: Arc::new(|| {
                rune::clipboard::clipboard_read_format("image/png").or_else(|| rune::clipboard::clipboard_read_format("image/tiff"))
            }),
            pin: Arc::new(|_, _| {}),
            alert: Arc::new(|message: &str, detail: &str| {
                rune::MessageDialog::warning(message).detail(detail).show();
            }),
            sampler: Arc::new(NoSampler),
        }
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
        Services {
            outputs: Arc::new(NoOutputs),
            notify: Arc::new(|_| {}),
            save_panel: Arc::new(|_| None),
            open_image: Arc::new(|| None),
            pick_color: Arc::new(|_| None),
            prefs: Prefs::memory(),
            save_project_panel: Arc::new(|_| None),
            paste: Arc::new(|| None),
            pin: Arc::new(|_, _| {}),
            alert: Arc::new(|_: &str, _: &str| {}),
            sampler: Arc::new(NoSampler),
        }
    }
}

/// One editor window's state.
pub struct EditorWindow {
    pub model: EditorModel,
    pub assets: Assets,
    pub display: Display,
    pub services: Services,
    /// The window's size in points, as last laid out.
    pub window_size: (f32, f32),
    /// [`cornermark_l10n::revision`] the view last saw.
    pub language_revision: u64,
    /// What closing the window does with the document.
    pub on_close: Option<OnClose>,
    /// What Save Project does with the document besides writing the project (Swift
    /// `onSaveProject`: a capture's edit is stored beside it).
    pub on_save_project: Option<OnClose>,
    /// Fit to the window, or a zoom the user chose (Swift `CanvasScrollView.zoomMode`).
    pub zoom_mode: ZoomMode,
    /// The canvas and its scroll area in window points, as last laid out.
    canvas_rect: [f32; 4],
    area_rect: [f32; 4],
    /// The toolbar's geometry control, as last laid out: the Resize panel hangs below it.
    geometry_rect: [f32; 4],
    /// Whether the Resize panel is open (Swift's resize popover).
    pub resize_open: bool,
    /// Posts back to this window (the eyedropper answers later).
    handle: Option<rune::AppHandle<EditorWindow>>,
    /// The name being typed for a new style preset (Save Current Style…).
    pub style_preset_name: Option<TextEdit>,
    language: Option<Subscription>,
    /// The background panel's open popup menus.
    pub menus: BTreeMap<String, SelectState>,
    /// The name typed for a new background preset.
    pub preset_name: TextEdit,
    pub thumbnails: panel::Thumbnails,
    /// A review scene picked before the picture arrived; applied once it has.
    pending_scene: Option<fn(&mut EditorWindow)>,
}

/// How the canvas is zoomed (Swift `CanvasScrollView.ZoomMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ZoomMode {
    /// Fitted into the window, never past 100%.
    #[default]
    Fit,
    /// Screen points per canvas pixel, as the user set it.
    Fixed(f64),
}

/// Swift `CanvasScrollView.zoomRange`.
pub const ZOOM_RANGE: (f64, f64) = (0.05, 32.0);

/// The layer open popup menus draw in.
pub const MENU_LAYER: &str = "editor.menus";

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
            window_size: SIZE,
            language_revision: cornermark_l10n::revision(),
            on_close: None,
            on_save_project: None,
            zoom_mode: ZoomMode::Fit,
            canvas_rect: [0.0; 4],
            area_rect: [0.0; 4],
            geometry_rect: [0.0; 4],
            resize_open: false,
            handle: None,
            style_preset_name: None,
            language: None,
            menus: BTreeMap::new(),
            preset_name: TextEdit::default(),
            thumbnails: panel::Thumbnails::default(),
            pending_scene: None,
        };
        w.refresh();
        w
    }

    /// Brings the canvas up to the model.
    pub fn refresh(&mut self) {
        let (live, hidden) = self.model.live();
        // The crop tool shows another document (the whole picture): its own cache key.
        let key = self.model.revision() * 2 + u64::from(self.model.tool() == Tool::Crop);
        let zoom = self.zoom();
        self.display.sync(&self.model.display_document(), &self.assets, key, live.as_ref(), hidden, zoom);
    }

    /// Changes the style the property bar shows (Swift `EditorModel.editStyle`).
    pub fn edit_style(&mut self, edit: impl FnOnce(&mut ToolStyle), key: &str) {
        self.model.edit_style(edit, key);
        self.refresh();
    }

    /// The canvas area in window points: the window less the toolbar, the property bar, the
    /// status bar and, with the Background tool, the panel. Derived from the window, so the
    /// canvas fits in the same layout that shows or hides the panel.
    pub fn viewport(&self) -> [f32; 4] {
        let top = TOOLBAR + 1.0 + bars::HEIGHT + 1.0;
        let bottom = 1.0 + super::status::HEIGHT;
        let panel = if self.model.tool() == Tool::Background { panel::WIDTH } else { 0.0 };
        [0.0, top, (self.window_size.0 - panel).max(0.0), (self.window_size.1 - top - bottom).max(0.0)]
    }

    /// Screen points per canvas pixel: fitted into the canvas area less its margins, at most 1,
    /// unless the user zoomed (Swift `CanvasScrollView.zoom`).
    pub fn zoom(&self) -> f64 {
        match self.zoom_mode {
            ZoomMode::Fit => self.fit_zoom(),
            ZoomMode::Fixed(z) => z,
        }
    }

    /// The zoom that fits the canvas into the window (Swift `fitZoom`).
    pub fn fit_zoom(&self) -> f64 {
        let (cw, ch) = self.display.size();
        let [_, _, vw, vh] = self.viewport();
        let (aw, ah) = (f64::from(vw - 2.0 * MARGIN), f64::from(vh - 2.0 * MARGIN));
        (aw / f64::from(cw.max(1))).min(ah / f64::from(ch.max(1))).clamp(ZOOM_RANGE.0, 1.0)
    }

    /// Sets the zoom, kept within Swift's 5%–3200% (⌘1 sets 100%).
    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom_mode = ZoomMode::Fixed(zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1));
        self.refresh();
    }

    /// Zooms by `factor` from what shows now (⌘= by 1.25, ⌘- by 0.8).
    pub fn zoom_by(&mut self, factor: f64) {
        self.set_zoom(self.zoom() * factor);
    }

    /// Fits the canvas to the window again (⌘0).
    pub fn fit(&mut self) {
        self.zoom_mode = ZoomMode::Fit;
        self.refresh();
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

    /// Saves the style in use under the typed name for the style tool (Swift `saveStylePreset`).
    pub fn save_style_preset(&mut self) {
        let name = self.style_preset_name.take().map(|e| e.text.clone()).unwrap_or_default();
        let tool = self.model.style_tool();
        self.services.prefs.save_style_preset(&name, tool.name(), &self.model.active_style());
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

    /// Turns or flips the picture (Swift `perform(.rotateClockwise)` and the flips).
    pub fn change_geometry(&mut self, command: EditCommand) {
        self.model.perform(&command, None);
        self.refresh();
    }

    /// Shows or hides the Resize panel beside the toolbar (Swift `showResizePanel`).
    pub fn toggle_resize(&mut self) {
        self.resize_open = !self.resize_open;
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
                crate::log::error(&format!("editor save failed: {e}"));
                (self.services.alert)(&tr("Could not save"), &e.to_string());
                None
            }
        }
    }

    /// Save Project (Swift `presentSaveProjectPanel` + `saveProject`): asks where, writes the
    /// document and its assets as a `.cornermark` project, then stores the edit as `on_save_project`
    /// says. A failure is an alert.
    pub fn save_project(&self) -> Option<PathBuf> {
        let path = (self.services.save_project_panel)("Untitled.cornermark")?;
        let doc = self.model.document();
        match super::project::write(doc, &self.assets, &path) {
            Ok(()) => {
                if let Some(store) = &self.on_save_project {
                    store(doc, &self.assets);
                }
                Some(path)
            }
            Err(e) => {
                crate::log::error(&format!("project save failed: {e}"));
                (self.services.alert)(&tr("Could not save"), &e.to_string());
                None
            }
        }
    }

    /// Pin (Swift `onPin(renderedImage())`): the finished picture, pinned at the capture's scale.
    pub fn pin(&self) {
        (self.services.pin)(self.rendered(), self.model.document().point_scale);
    }

    /// ⌘V (Swift `pasteImage`): the clipboard's picture joins the canvas in the middle of what
    /// shows. False when there is none.
    pub fn paste(&mut self) -> bool {
        let Some(bytes) = (self.services.paste)() else { return false };
        let center = self.visible_center();
        self.add_image(&bytes, center)
    }

    /// The middle of the canvas part in view, in source pixels.
    fn visible_center(&self) -> Point {
        let ([cx, cy, cw, ch], [ax, ay, aw, ah]) = (self.canvas_rect, self.area_rect);
        let (x0, y0) = (cx.max(ax), cy.max(ay));
        let (x1, y1) = ((cx + cw).min(ax + aw), (cy + ch).min(ay + ah));
        if cw <= 0.0 || x1 <= x0 || y1 <= y0 {
            let b = self.model.document().source_bounds();
            return Point::new(b.mid_x(), b.mid_y());
        }
        self.source_point((x0 + x1) / 2.0 - cx, (y0 + y1) / 2.0 - cy)
    }

    /// Adds a picture's bytes as an image annotation centred at `center` (Swift `addImage`): at
    /// most half the picture each way, kept inside it, then selected with the Select tool.
    pub fn add_image(&mut self, bytes: &[u8], center: Point) -> bool {
        let Some((image, _)) = super::open::decode(bytes) else { return false };
        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
        if w <= 0.0 || h <= 0.0 {
            return false;
        }
        let asset = super::model::new_id().to_string();
        self.assets.insert(asset.clone(), image);
        let bounds = self.model.document().source_bounds();
        let fit = 1f64.min(bounds.width() * 0.5 / w).min(bounds.height() * 0.5 / h);
        let (w, h) = (w * fit, h * fit);
        let x = (center.x - w / 2.0).max(0.0).min((bounds.width() - w).max(0.0));
        let y = (center.y - h / 2.0).max(0.0).min((bounds.height() - h).max(0.0));
        let annotation = Annotation {
            id: super::model::new_id(),
            kind: AnnotationKind::Image { rect: Rect::new(x, y, w, h), asset },
            stroke: self.model.style(Tool::Select).stroke(),
        };
        let id = annotation.id;
        self.model.perform(&EditCommand::Add(annotation), None);
        self.model.set_tool(Tool::Select);
        self.model.select(Some(id));
        self.refresh();
        true
    }

    /// Writes the finished picture into `folder` as a PNG named like a screenshot, for the drag
    /// handle to hand another app (Swift `makeDragFile`).
    pub fn drag_file_in(&self, folder: &std::path::Path) -> Option<PathBuf> {
        match crate::quick_access::write_png(&self.png(), folder, self.services.outputs.now()) {
            Ok(path) => Some(path),
            Err(e) => {
                crate::log::error(&format!("editor drag file not written: {e}"));
                None
            }
        }
    }

    /// Picture files dropped at `at` (window points; the middle of what shows when the system
    /// gives no place) join the canvas, each 24 pixels further on than the one before (Swift
    /// `handleDrop`). False when none could be read.
    pub fn drop_images(&mut self, files: &[PathBuf], at: Option<(f32, f32)>) -> bool {
        let center = match at {
            Some((x, y)) => self.source_point(x - self.canvas_rect[0], y - self.canvas_rect[1]),
            None => self.visible_center(),
        };
        let mut added = false;
        for (i, file) in files.iter().enumerate() {
            let offset = i as f64 * 24.0;
            let Ok(bytes) = std::fs::read(file) else { continue };
            added |= self.add_image(&bytes, Point::new(center.x + offset, center.y + offset));
        }
        added
    }

    /// The eyedropper (Swift `NSColorSampler`): the colour picked on the screen becomes the style's.
    pub fn sample_screen(&mut self) {
        let handle = self.handle.clone();
        self.services.sampler.pick(Box::new(move |picked| {
            if let (Some(color), Some(handle)) = (picked, handle) {
                handle.update(move |s, _| {
                    s.edit_style(|st| st.color = color, "color");
                    s.model.end_coalescing();
                });
            }
        }));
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

    /// The editor's keys (Swift `EditorWindowController.commands`): ⌘Z, ⇧⌘Z, ⌘C, ⌘V, ⌘S, ⇧⌘S,
    /// ⌘= ⌘+ ⇧⌘+ (zoom in), ⌘- (zoom out), ⌘0 (fit), ⌘1 (100%), Return, Esc, Delete, the arrows
    /// (Shift: ×10) and the tools' letters. Ctrl on Windows. True when used.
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
        if e.is_command('v') && !m.shift {
            self.paste();
            return true;
        }
        if e.is_command('s') {
            if m.shift {
                self.save_project();
            } else {
                self.save();
            }
            return true;
        }
        if e.is_command('=') || e.is_command('+') {
            self.zoom_by(1.25);
            return true;
        }
        if !m.shift {
            if e.is_command('-') {
                self.zoom_by(0.8);
                return true;
            }
            if e.is_command('0') {
                self.fit();
                return true;
            }
            if e.is_command('1') {
                self.set_zoom(1.0);
                return true;
            }
        }
        match &e.key {
            Key::Enter if !m.cmd && !m.shift => {
                self.model.return_key();
                self.refresh();
            }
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
    let mut body = row().key("editor.body").grow(1.0).w_full().min_h(0.0).child(canvas_area(s, t));
    if s.model.tool() == Tool::Background {
        body = body.child(panel::panel(s, cx, t));
    }
    col()
        .key("editor.window")
        .on_layout(|s: &mut EditorWindow, r| s.window_size = (r[2], r[3]))
        .w_full()
        .h_full()
        .fill(t.c(Role::BgWindow))
        .dir(language::direction())
        .child(toolbar(s, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(bars::property_bar(s, cx, t))
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(body)
        .child(el().h(1.0).w_full().fill(t.c(Role::Separator)))
        .child(super::status::status_bar(s, t))
        .child(if s.resize_open { resize_panel(s, t) } else { el() })
        .child(el().absolute(0.0, 0.0).w_full().h_full().overlay_target(MENU_LAYER))
}

/// The output scale's presets, in percent (Swift `ResizePanel.presets`).
const RESIZE_PRESETS: [u32; 4] = [25, 50, 100, 200];

/// Output scale (Swift `ResizePanel`): the exported size is the canvas size times it. A slider
/// from 5% to 400%, its readout, the size the export will have, and four presets.
fn resize_panel(s: &EditorWindow, t: Theme) -> El {
    use cornermark_design::look::SurfaceStyle;
    use cornermark_design::{Slider, Surface, text as type_};
    use rune::text;
    let doc = s.model.document();
    let scale = doc.output_scale;
    let size = cornermark_render::plan(doc, Some(&s.assets)).canvas_size;
    let slider = Slider::new(tr("Resize"), scale * 100.0, 5.0, 400.0)
        .width(4.0 * 60.0 + 3.0 * space::S8)
        .value_text(crate::video_editor::audio::percent(scale))
        .build_ending(
            t,
            |s: &mut EditorWindow, v, _: &mut Tx| {
                s.model.perform(&EditCommand::SetOutputScale(v / 100.0), Some(cornermark_core::edit::CoalescingKey("outputScale".into())));
                s.refresh();
            },
            |s: &mut EditorWindow, _: &mut Tx| s.model.end_coalescing(),
        )
        .key("resize.scale");
    let mut presets = row().gap(space::S8);
    for pct in RESIZE_PRESETS {
        presets = presets.child(
            Button::new(crate::video_editor::audio::percent(f64::from(pct) / 100.0))
                .variant(ButtonVariant::Secondary)
                .size(ComponentSize::Small)
                .build(t)
                .key(format!("resize.preset.{pct}"))
                .w(60.0)
                .on_press(move |s: &mut EditorWindow, _: &mut Tx| {
                    s.model.perform(&EditCommand::SetOutputScale(f64::from(pct) / 100.0), None);
                    s.refresh();
                }),
        );
    }
    let exports = tr_args("Exports at {size} px", &[("size", crate::capture::overlay::readout_size(size.width, size.height).into())]);
    let [gx, gy, gw, gh] = s.geometry_rect;
    // Swift's popover is transient: a press outside closes it and goes on to what it hit, except
    // on the Resize segment, whose own press closes it. Escape closes it too.
    let resize_segment = [gw * 3.0 / 4.0, -(gh + space::S4), gw / 4.0, gh];
    let panel = Surface::new(SurfaceStyle::Raised)
        .build(t)
        .key("editor.resize")
        .absolute(gx, gy + gh + space::S4)
        .on_any_press(move |s: &mut EditorWindow, _: rune::PointerButton, p: rune::PointerEvent, _: &mut Tx| {
            let inside = |r: [f32; 4]| p.x >= r[0] && p.y >= r[1] && p.x <= r[0] + r[2] && p.y <= r[1] + r[3];
            if !inside([0.0, 0.0, p.w, p.h]) && !inside(resize_segment) {
                s.resize_open = false;
            }
        })
        .on_escape(|s: &mut EditorWindow, tx: &mut Tx| {
            tx.instant();
            s.resize_open = false;
        });
    panel.px(space::S16).py(space::S16).child(
        col()
            .gap(space::S12)
            .child(text(tr("Resize")).font(type_::HEADING).color(t.c(Role::TextPrimary)))
            .child(slider)
            .child(text(exports).font(type_::CAPTION).color(t.c(Role::TextSecondary)).key("resize.size"))
            .child(presets),
    )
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
    let turns = [tr("Rotate 90° clockwise"), tr("Flip horizontally"), tr("Flip vertically"), tr("Resize")];
    let turns: Vec<&str> = turns.iter().map(String::as_str).collect();
    let geometry = Segments::symbols(
        &[
            "rotate.right",
            "arrow.left.and.right.righttriangle.left.righttriangle.right",
            "arrow.up.and.down.righttriangle.up.righttriangle.down",
            "arrow.up.left.and.down.right.magnifyingglass",
        ],
        &turns,
    )
    .tracking(Tracking::Momentary)
    .quiet(true)
    .build(t, |s: &mut EditorWindow, i, tx: &mut Tx| {
        match i {
            0 => s.change_geometry(EditCommand::RotateClockwise),
            1 => s.change_geometry(EditCommand::FlipHorizontal),
            2 => s.change_geometry(EditCommand::FlipVertical),
            _ => s.toggle_resize(),
        }
        tx.instant();
    });
    // The drag grip: dragging it hands the rendered PNG to Finder, Mail or any app that takes
    // files (Swift `DragHandleView`).
    let drag_handle = el()
        .key("toolbar.dragHandle")
        .size(size::CONTROL, size::CONTROL)
        .radius(radius::SM)
        .continuous_corners()
        .fill(t.c(Role::BgControl))
        .border(1.0, t.c(Role::Border))
        .center()
        .child(cornermark_design::glyph::glyph("hand.draw", size::ICON, t.c(Role::TextSecondary)))
        .cursor(Cursor::Grab)
        .help(if crate::actions::KeyLabels::windows_wording() {
            tr("Drag the rendered image into Explorer or any app")
        } else {
            tr("Drag the rendered image into Finder or any app")
        })
        .hit()
        .drag_out(|s: &EditorWindow| Some(rune::DragItem::new().file(s.drag_file_in(&crate::quick_access::drag_folder())?)));
    let pin = IconButton::new("pin", tr("Pin to screen")).build(t).key("toolbar.pin").on_press(|s: &mut EditorWindow, _: &mut Tx| {
        s.pin();
    });
    let save = IconButton::new("square.and.arrow.down", shortcut_help(Help::Save)).build(t).key("toolbar.save").on_press(
        |s: &mut EditorWindow, _: &mut Tx| {
            s.save();
        },
    );
    // A view has one primary action, and while cropping that is Apply.
    let copy = Button::new(tr("Copy"))
        .variant(if s.model.tool() == Tool::Crop { ButtonVariant::Secondary } else { ButtonVariant::Primary })
        .size(ComponentSize::Regular)
        .build(t)
        .key("toolbar.copy")
        .help(shortcut_help(Help::Copy))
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
        .child(el().w(1.0).h(20.0).fill(t.c(Role::Separator)))
        .child(geometry.key("toolbar.geometry").on_layout(|s: &mut EditorWindow, r| s.geometry_rect = r))
        .child(el().grow(1.0))
        .child(drag_handle)
        .child(pin)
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
        .on_layout(|s: &mut EditorWindow, r| s.canvas_rect = r)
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
    for c in bars::crop_chrome(s, t) {
        canvas = canvas.child(c);
    }
    let area = el()
        .key("editor.canvasArea")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.c(Role::BgCanvas))
        .on_layout(|s: &mut EditorWindow, r| s.area_rect = r)
        // A pinch zooms (Swift `magnify`), from what shows now.
        .on_magnify(|s: &mut EditorWindow, e: MagnifyEvent, tx: &mut Tx| {
            s.zoom_by(1.0 + f64::from(e.delta));
            tx.instant();
            true
        })
        // Picture files dropped on it join the canvas (Swift `CanvasView+Drop`).
        .on_drop_files(|s: &mut EditorWindow, files, tx: &mut Tx| {
            let at = tx.drop_point().map(|p| (s.area_rect[0] + p.x, s.area_rect[1] + p.y));
            s.drop_images(files, at);
        })
        .accepts_files(crate::url_action::is_image_file)
        // A capture is never mirrored, whatever the language.
        .dir(Direction::Ltr);
    let [_, _, vw, vh] = s.viewport();
    if w + 2.0 * MARGIN <= vw && h + 2.0 * MARGIN <= vh {
        return area.center().child(canvas);
    }
    // Larger than the window: it scrolls, its margin kept around it (Swift's scroll view).
    area.scroll_xy().child(el().key("editor.canvasStage").min_w(vw).min_h(vh).px(MARGIN).py(MARGIN).center().child(canvas))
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
        scenes: scenes::ALL,
        ..AppSpec::new("Cornermark", SIZE, init, view)
    })
    .chrome(rune::Chrome { full_size_content: true, traffic_lights: None, drag_regions: true })
    .on_close(on_window_close);
    let handle = app.handle();
    let follow = handle.clone();
    let own = handle.clone();
    handle.update(move |s, _| {
        let scene = s.pending_scene.take();
        *s = EditorWindow::with_document(doc, assets, services);
        s.on_close = on_close;
        s.handle = Some(own.clone());
        if let Some(scene) = scene {
            scene(s);
        }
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

/// Review snapshots of the editor: `editor` (Select), `editor-crop` (the crop frame shaped in),
/// `editor-background` (the panel with a gradient picked), `editor-blur` (a redaction drawn).
pub mod scenes {
    use cornermark_core::document::BackgroundFill;
    use cornermark_core::geometry::Point;

    use super::super::crop::CropAspect;
    use super::super::tools::Tool;
    use super::EditorWindow;

    pub type Scene = (&'static str, fn(&mut EditorWindow));

    fn crop(s: &mut EditorWindow) {
        s.set_tool(Tool::Crop);
        s.model.set_crop_aspect(CropAspect::FourThree);
        s.refresh();
    }

    fn background(s: &mut EditorWindow) {
        s.set_tool(Tool::Background);
        s.edit_background(|b| b.fill = BackgroundFill::Builtin { index: 1 }, None);
    }

    fn blur(s: &mut EditorWindow) {
        s.set_tool(Tool::Blur);
        let (w, h) = (s.model.document().pixel_size.width, s.model.document().pixel_size.height);
        s.model.press(Point::new(w * 0.1, h * 0.1), 1.0, false);
        s.model.drag(Point::new(w * 0.5, h * 0.5), 1.0, false);
        s.model.release();
        s.refresh();
    }

    // Rune applies a scene to the state `init` makes; the picture arrives after, so each scene
    // waits for it.
    pub const ALL: &[Scene] = &[
        ("editor", |s| s.pending_scene = Some(|s| s.refresh())),
        ("editor-crop", |s| s.pending_scene = Some(crop)),
        ("editor-background", |s| s.pending_scene = Some(background)),
        ("editor-blur", |s| s.pending_scene = Some(blur)),
    ];
}

/// A toolbar tooltip with its keys.
enum Help {
    Save,
    Copy,
}

/// The tooltip for `help` with this platform's keys: `(⌘S)` on macOS, `(Ctrl+S)` in the
/// language's key names on Windows.
fn shortcut_help(help: Help) -> String {
    if crate::actions::KeyLabels::windows_wording() {
        let keys = |key| crate::actions::windows_shortcut(crate::actions::modifiers::CONTROL, key);
        return match help {
            Help::Save => cornermark_l10n::tr_args("Save image… ({shortcut})", &[("shortcut", keys("S").into())]),
            Help::Copy => cornermark_l10n::tr_args("Copy ({shortcut})", &[("shortcut", keys("C").into())]),
        };
    }
    match help {
        Help::Save => tr("Save image… (⌘S)"),
        Help::Copy => tr("Copy (⌘C)"),
    }
}
