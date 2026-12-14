//! The image editor (E1, E2; Swift `CornermarkEditor`): Annotate on a Quick Access card, "Open
//! in editor" after a capture, or Edit in History opens the picture in a window of its own. The
//! user draws arrows, lines, shapes, text, numbered steps, pencil and highlighter strokes, selects,
//! moves, resizes by handles, restyles and deletes them, undoes and redoes, and saves or copies the
//! result. Blur, pixelate, spotlight, crop and backgrounds are E3's; zoom, paste, Save Project,
//! Pin, the eyedropper and opening pictures from the system are E4's.
//!
//! Layers, each its own seam (learnings/E1.md, E2.md, E3.md):
//! - [`tools`]: Swift's tool table (input model, property-bar controls, builders).
//! - [`model`]: the window-free editor (history, tool, selection, styles, the gesture in flight,
//!   the inline text session). Undo and redo are Core's `EditHistory` over `EditCommand`s.
//! - [`handles`]: selection handles and resizing.
//! - [`bars`]: the property bar under the toolbar; [`panel`]: the background panel; [`crop`];
//!   [`prefs`]: presets kept between runs.
//! - [`project`]: a capture's saved edit (`project.json` + `assets/`).
//! - [`open`]: a picture opened from the system joins History and opens here (E4).
//! - [`eyedropper`]: the screen colour sampler behind the property bar's eyedropper (E4).
//! - [`display`]: the canvas pixels, rendered by `cornermark-render` (the export's renderer) and
//!   shown through a Rune `Pixels` buffer that the GPU scales; only dirty rectangles upload.
//! - [`window`]: the Rune window, its toolbar and keys.

pub mod bars;
pub mod crop;
pub mod display;
pub mod eyedropper;
pub mod handles;
pub mod model;
pub mod open;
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
        // Swift `storeEdit`: the edit lives beside the capture, so reopening it brings it back.
        let store: window::OnClose = std::sync::Arc::new(move |doc, assets| {
            if let Err(e) = project::write(doc, assets, &folder) {
                eprintln!("cornermark: project save failed: {e}");
            }
        });
        let on_save_project = store.clone();
        let on_close: window::OnClose = std::sync::Arc::new(move |doc, assets| {
            if *doc != opened_doc {
                store(doc, assets);
            }
            records.lock().unwrap_or_else(|e| e.into_inner()).remove(&record);
        });
        let (records, k2) = (self.records.clone(), key.clone());
        self.app.update(move |_, _| {
            let app = window::document_app(doc, assets, services, Some(on_close));
            app.handle().update(move |s, _| s.on_save_project = Some(on_save_project));
            let handle = rune::open_window(rune::WindowSpec::from_app(&k, app));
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

    /// Opens a capture: its history entry when it has one (Swift `openEditor(record)`, one
    /// editor per entry, the edit stored with it on close), else the bare picture.
    pub fn open_capture(
        &self,
        bitmap: &Bitmap,
        point_scale: f64,
        stored: Option<&crate::capture::output::StoredCapture>,
    ) -> Option<String> {
        match stored {
            Some(s) => self.open_record(s.record.id, &s.folder, point_scale),
            None => Some(self.open(bitmap, point_scale)),
        }
    }

    /// The window key of the editor open on history entry `record`, if any.
    pub fn editor_of(&self, record: Uuid) -> Option<String> {
        self.records.lock().unwrap_or_else(|e| e.into_inner()).get(&record).map(|(key, _)| key.clone())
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
        self.editors.open_capture(&card.image, card.point_scale, card.stored.as_ref());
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
/// the editor's listener comes first as in Swift. Pin pins to `pins`; the eyedropper samples
/// the screen. Returns what Annotate opens editors with.
pub fn install(
    app: &mut rune::App<Shell>,
    capturer: &crate::capture::Capturer,
    outputs: std::sync::Arc<dyn crate::capture::output::Outputs>,
    pins: Option<crate::pins::Pins>,
) -> Editors {
    let huds = capturer.huds();
    let mut services = Services::live(outputs, std::sync::Arc::new(move |hud| huds.show(hud)));
    if let Some(pins) = pins {
        services.pin = std::sync::Arc::new(move |image: Image, scale| {
            pins.pin(Bitmap::new(image.width(), image.height(), image.shared()), scale);
        });
    }
    services.sampler = std::sync::Arc::new(eyedropper::ScreenSampler::new(
        app.handle(),
        std::sync::Arc::new(cornermark_capture::SystemSource),
        std::sync::Arc::new(|| {
            crate::permission::open();
        }),
    ));
    // Beside settings.json (the History folder's parent, which follows an isolated root).
    if let Some(dir) = crate::history::location(crate::identity::current()).and_then(|h| h.parent().map(std::path::Path::to_path_buf)) {
        services.prefs = prefs::Prefs::open(dir.join("editor.json"));
    }
    let editors = Editors::new(app.handle(), services);
    open_after_capture(capturer, &editors);
    editors
}

/// A capture whose settings ask for the editor opens in it: its history entry when History
/// listed it (Swift `handleCaptured`'s `openEditor(record)`), so the edit is stored with it.
pub fn open_after_capture(capturer: &crate::capture::Capturer, editors: &Editors) {
    let opener = editors.clone();
    capturer.on_delivered(move |shot, done| {
        if done.open_editor {
            opener.open_capture(&shot.image, shot.point_scale, done.stored.as_ref());
        }
    });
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
