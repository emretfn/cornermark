//! The image editor (E1, E2; Swift `CornermarkEditor`): Annotate on a Quick Access card, "Open
//! in editor" after a capture, or Edit in History opens the picture in a window of its own. The
//! user draws arrows, lines, shapes, text, numbered steps, pencil and highlighter strokes, selects,
//! moves, resizes by handles, restyles and deletes them, undoes and redoes, and saves or copies the
//! result. Blur, pixelate, spotlight, crop and backgrounds are E3's.
//!
//! Layers, each its own seam (learnings/E1.md, E2.md, E3.md):
//! - [`tools`]: Swift's tool table (input model, property-bar controls, builders).
//! - [`model`]: the window-free editor (history, tool, selection, styles, the gesture in flight,
//!   the inline text session). Undo and redo are Core's `EditHistory` over `EditCommand`s.
//! - [`handles`]: selection handles and resizing.
//! - [`bars`]: the property bar under the toolbar; [`panel`]: the background panel; [`crop`];
//!   [`prefs`]: presets kept between runs.
//! - [`project`]: a capture's saved edit (`project.json` + `assets/`).
//! - [`display`]: the canvas pixels, rendered by `cornermark-render` (the export's renderer) and
//!   shown through a Rune `Pixels` buffer that the GPU scales; only dirty rectangles upload.
//! - [`window`]: the Rune window, its toolbar and keys.

pub mod bars;
pub mod crop;
pub mod display;
pub mod handles;
pub mod model;
pub mod panel;
pub mod prefs;
pub mod project;
pub mod tools;
pub mod window;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use cornermark_core::capture_store::CaptureRecord;
use cornermark_core::document::Uuid;

use cornermark_capture::Bitmap;
use cornermark_render::Image;
use rune::AppHandle;

use crate::Shell;
use crate::dispatch::Outcome;
use crate::quick_access::model::Card;
pub use window::{EditorWindow, Services};

/// The window key of the `n`th editor opened: `editor-<n>` (`--window editor-1` in tools).
pub fn window_key(n: u64) -> String {
    format!("editor-{n}")
}

/// The renderer's picture for a capture's bitmap (both straight-alpha sRGB RGBA, shared).
pub fn image(bitmap: &Bitmap) -> Image {
    Image::new(bitmap.width(), bitmap.height(), bitmap.shared())
}

/// Opens editors in the running app.
#[derive(Clone)]
pub struct Editors {
    app: AppHandle<Shell>,
    services: Services,
    opened: std::sync::Arc<AtomicU64>,
    /// The window open on each history record (Swift `editors[record.id]`).
    records: std::sync::Arc<std::sync::Mutex<HashMap<Uuid, (String, rune::WindowHandle)>>>,
}

impl Editors {
    pub fn new(app: AppHandle<Shell>, services: Services) -> Editors {
        Editors { app, services, opened: std::sync::Arc::default(), records: std::sync::Arc::default() }
    }

    /// History's Edit (Swift `openEditor(record)`): the capture in `folder` opens with its saved
    /// edit, or brings forward the window already open on it. Closing the window stores the edit
    /// beside the capture when the document changed. Returns the window key, `None` when the
    /// capture could not be read.
    pub fn open_record(&self, record: Uuid, folder: &Path, point_scale: f64) -> Option<String> {
        if let Some((key, open)) = self.records.lock().unwrap_or_else(|e| e.into_inner()).get(&record).cloned()
            && !open.is_closed()
        {
            self.app.update(move |_, _| open.focus());
            return Some(key);
        }
        let (doc, assets) = match project::open(folder, point_scale) {
            Ok(opened) => opened,
            Err(e) => {
                eprintln!("cornermark: could not open {} in the editor: {e}", folder.display());
                (self.services.notify)(crate::capture::output::Hud::warning(&cornermark_l10n::tr("Could not open the capture")));
                return None;
            }
        };
        let key = window_key(self.opened.fetch_add(1, Ordering::Relaxed) + 1);
        let (services, k, folder, records) = (self.services.clone(), key.clone(), folder.to_path_buf(), self.records.clone());
        let opened_doc = doc.clone();
        let on_close: window::OnClose = std::sync::Arc::new(move |doc, assets| {
            if *doc != opened_doc
                && let Err(e) = project::write(doc, assets, &folder)
            {
                eprintln!("cornermark: project save failed: {e}");
            }
            records.lock().unwrap_or_else(|e| e.into_inner()).remove(&record);
        });
        let (records, k2) = (self.records.clone(), key.clone());
        self.app.update(move |_, _| {
            let handle = rune::open_window(rune::WindowSpec::from_app(&k, window::document_app(doc, assets, services, Some(on_close))));
            handle.focus();
            records.lock().unwrap_or_else(|e| e.into_inner()).insert(record, (k2, handle));
        });
        crate::links::log(&format!("editor opened: {key}"));
        Some(key)
    }

    /// Opens a new editor window on `bitmap` (from any thread; the window opens on the UI
    /// thread's next turn). Returns its window key.
    pub fn open(&self, bitmap: &Bitmap, point_scale: f64) -> String {
        let key = window_key(self.opened.fetch_add(1, Ordering::Relaxed) + 1);
        let (image, services, k) = (image(bitmap), self.services.clone(), key.clone());
        self.app.update(move |_, _| {
            let handle = rune::open_window(window::spec(&k, image, point_scale, services));
            handle.focus();
        });
        crate::links::log(&format!("editor opened: {key}"));
        key
    }

    /// How many editors were opened.
    pub fn opened(&self) -> u64 {
        self.opened.load(Ordering::Relaxed)
    }
}

/// Quick Access' Annotate (C2's [`crate::quick_access::Seams`]): the card's picture opens in the
/// editor and the card closes, as in Swift. Pin and Copy Text stay with their own tickets.
pub struct Annotate {
    pub editors: Editors,
    /// The seams the editor does not answer (C6 text recognition, C7 pins).
    pub others: std::sync::Arc<dyn crate::quick_access::Seams>,
}

impl crate::quick_access::Seams for Annotate {
    fn annotate(&self, card: &Card) -> Outcome {
        self.editors.open(&card.image, card.point_scale);
        Outcome::Done
    }
    fn pin(&self, card: &Card) -> Outcome {
        self.others.pin(card)
    }
    fn recognize_text(&self, card: &Card) -> Outcome {
        self.others.recognize_text(card)
    }
}

/// Adds the editor to the running app: a capture whose settings ask for it opens in the editor
/// (Swift `handleCaptured`, before the Quick Access card). Run before `quick_access::install`, so
/// the editor's listener comes first as in Swift. Returns what Annotate opens editors with.
pub fn install(
    app: &mut rune::App<Shell>,
    capturer: &crate::capture::Capturer,
    outputs: std::sync::Arc<dyn crate::capture::output::Outputs>,
) -> Editors {
    let huds = capturer.huds();
    let mut services = Services::live(outputs, std::sync::Arc::new(move |hud| huds.show(hud)));
    // Beside settings.json (the History folder's parent, which follows an isolated root).
    if let Some(dir) = crate::history::location(crate::identity::current()).and_then(|h| h.parent().map(std::path::Path::to_path_buf)) {
        services.prefs = prefs::Prefs::open(dir.join("editor.json"));
    }
    let editors = Editors::new(app.handle(), services);
    let opener = editors.clone();
    capturer.on_delivered(move |shot, done| {
        if done.open_editor {
            opener.open(&shot.image, shot.point_scale);
        }
    });
    editors
}

/// History's Edit (C8's [`crate::history::Seams`]): a picture opens in the editor with its saved
/// edit. The other seams stay with their tickets.
pub struct EditPicture {
    pub editors: Editors,
}

impl crate::history::Seams for EditPicture {
    fn edit_picture(&self, record: &CaptureRecord, image: &Path) -> Outcome {
        if let Some(folder) = image.parent() {
            self.editors.open_record(record.id, folder, record.point_scale);
        }
        Outcome::Done
    }
}
