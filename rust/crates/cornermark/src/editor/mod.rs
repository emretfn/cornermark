//! The image editor (E1; Swift `CornermarkEditor`): Annotate on a Quick Access card, or "Open
//! in editor" after a capture, opens the picture in a window of its own. The user draws arrows,
//! selects, moves and deletes them, undoes and redoes, and saves or copies the result.
//!
//! Layers, each its own seam (learnings/E1.md):
//! - [`tools`]: Swift's tool table; E2 fills in the other tools' entries.
//! - [`model`]: the window-free editor (history, tool, selection, styles, the gesture in flight).
//!   Undo and redo are Core's `EditHistory` over `EditCommand`s.
//! - [`display`]: the canvas pixels, rendered by `cornermark-render` (the export's renderer) and
//!   shown through a Rune `Pixels` buffer that the GPU scales; only dirty rectangles upload.
//! - [`window`]: the Rune window, its toolbar and keys.

pub mod bars;
pub mod crop;
pub mod display;
pub mod model;
pub mod panel;
pub mod prefs;
pub mod project;
pub mod tools;
pub mod window;

use std::sync::atomic::{AtomicU64, Ordering};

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
}

impl Editors {
    pub fn new(app: AppHandle<Shell>, services: Services) -> Editors {
        Editors { app, services, opened: std::sync::Arc::default() }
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
