//! The editor window drawn headless and driven by the pointer and keys (Swift `HarnessEditor`'s
//! arrow, undo and output checks): a drag on the canvas draws an arrow, ⌘Z and the toolbar undo
//! and redo it, and Copy and Save write the PNG the renderer makes. Nothing reaches the system:
//! the clipboard, the save panel and the HUD are fakes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark::capture::output::{Hud, Outputs};
use cornermark::editor::tools::Tool;
use cornermark::editor::window::{self, SIZE};
use cornermark::editor::{EditorWindow, Services};
use cornermark_core::document::AnnotationKind;
use cornermark_render::{Image, render};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct Fakes {
    copied: Mutex<Vec<Vec<u8>>>,
    huds: Mutex<Vec<Hud>>,
    save_to: Mutex<Option<PathBuf>>,
}

struct Clipboard(Arc<Fakes>);

impl Outputs for Clipboard {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.0.copied.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {}
    fn now(&self) -> [i32; 6] {
        [2026, 12, 12, 10, 0, 0]
    }
    fn default_save_folder(&self) -> PathBuf {
        std::env::temp_dir()
    }
}

fn picture() -> Image {
    let (w, h) = (400u32, 300u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 160, 255]);
        }
    }
    Image::new(w, h, rgba)
}

struct World {
    rt: Runtime<EditorWindow>,
    fakes: Arc<Fakes>,
}

fn world() -> World {
    let fakes = Arc::new(Fakes::default());
    let (f1, f2) = (fakes.clone(), fakes.clone());
    let services = Services {
        outputs: Arc::new(Clipboard(fakes.clone())),
        notify: Arc::new(move |hud| f1.huds.lock().unwrap().push(hud)),
        save_panel: Arc::new(move |_| f2.save_to.lock().unwrap().clone()),
        ..Services::inert()
    };
    let app = window::app(picture(), 2.0, services);
    let mut rt = app.headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    World { rt, fakes }
}

impl World {
    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.find(key).rect;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }

    /// Drags on the canvas between two source pixels.
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let [cx, cy, _, _] = self.find("editor.canvas").rect;
        let z = self.rt.state.zoom() as f32;
        let at = |p: (f32, f32)| (cx + p.0 * z, cy + p.1 * z);
        let (a, b) = (at(from), at(to));
        self.rt.pointer_move(a.0, a.1);
        self.rt.pointer_down(a.0, a.1);
        self.frame();
        for i in 1..=4 {
            let t = i as f32 / 4.0;
            self.rt.pointer_move(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(b.0, b.1);
        self.frame();
    }

    fn arrows(&self) -> usize {
        self.rt.state.model.document().annotations.iter().filter(|a| matches!(a.kind, AnnotationKind::Arrow { .. })).count()
    }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

#[test]
fn the_canvas_fits_the_window_and_shows_the_picture_at_100_percent() {
    let w = world();
    let [_, _, cw, ch] = w.find("editor.canvas").rect;
    assert_eq!((cw, ch), (400.0, 300.0), "a small capture shows at 1 point per pixel");
    assert_eq!(w.rt.state.model.tool(), Tool::Select);
    assert_eq!(
        w.rt.state.display.shown_rgba(),
        render(w.rt.state.model.document(), &w.rt.state.assets).rgba(),
        "on-screen pixels are the export's"
    );
}

#[test]
fn a_drag_with_the_arrow_tool_draws_an_arrow_and_undo_and_redo_follow_it() {
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    assert_eq!(w.rt.state.model.tool(), Tool::Arrow);
    w.drag((20.0, 250.0), (300.0, 60.0));
    assert_eq!(w.arrows(), 1);
    match &w.rt.state.model.document().annotations[0].kind {
        AnnotationKind::Arrow { from, to, .. } => {
            assert!((from.x - 20.0).abs() < 1.0 && (from.y - 250.0).abs() < 1.0, "{from:?}");
            assert!((to.x - 300.0).abs() < 1.0 && (to.y - 60.0).abs() < 1.0, "{to:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        w.rt.state.display.shown_rgba(),
        render(w.rt.state.model.document(), &w.rt.state.assets).rgba(),
        "the canvas shows the new arrow"
    );

    w.key(Key::Command('z'), cmd());
    assert_eq!(w.arrows(), 0, "⌘Z undoes");
    w.key(Key::Command('z'), Mods { shift: true, ..cmd() });
    assert_eq!(w.arrows(), 1, "⇧⌘Z redoes");
    w.click("toolbar.undo");
    assert_eq!(w.arrows(), 0, "the toolbar's Undo");
    w.click("toolbar.redo");
    assert_eq!(w.arrows(), 1, "the toolbar's Redo");
    assert_eq!(w.rt.state.display.shown_rgba(), render(w.rt.state.model.document(), &w.rt.state.assets).rgba());
}

#[test]
fn a_drag_does_not_rebuild_the_composite_on_every_move() {
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    let before = w.rt.state.display.composite_builds;
    w.drag((20.0, 20.0), (200.0, 200.0));
    assert_eq!(w.rt.state.display.composite_builds, before + 1, "one rebuild, when the arrow lands");
}

#[test]
fn select_then_delete_removes_the_arrow() {
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    w.drag((20.0, 150.0), (300.0, 150.0));
    w.key(Key::Text("v".into()), Mods::default());
    w.drag((150.0, 150.0), (150.0, 151.0));
    assert!(w.rt.state.model.selection().is_some(), "a click on the arrow selects it");
    w.find("editor.selection");
    w.key(Key::Backspace, Mods::default());
    assert_eq!(w.arrows(), 0);
    w.key(Key::Text("q".into()), Mods::default());
    assert_eq!(w.rt.state.model.tool(), Tool::Select, "a key no tool has does not answer");
}

#[test]
fn copy_puts_the_rendered_png_on_the_clipboard_and_says_copied() {
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    w.drag((20.0, 250.0), (300.0, 60.0));
    w.click("toolbar.copy");
    w.key(Key::Command('c'), cmd());
    let copied = w.fakes.copied.lock().unwrap().clone();
    assert_eq!(copied.len(), 2, "the button and ⌘C");
    let expected = render(w.rt.state.model.document(), &w.rt.state.assets);
    assert_eq!(Image::decode_png(&copied[0]).unwrap(), expected);
    assert_eq!(copied[0], expected.encode_png(Some(144.0)), "PNG at the capture's 144 dpi");
    assert_eq!(w.fakes.huds.lock().unwrap()[0], Hud::done("Copied"));
}

#[test]
fn save_writes_png_or_jpeg_where_the_panel_says() {
    let dir = std::env::temp_dir().join(format!("cornermark-editor-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    w.drag((20.0, 250.0), (300.0, 60.0));
    let expected = render(w.rt.state.model.document(), &w.rt.state.assets);

    *w.fakes.save_to.lock().unwrap() = Some(dir.join("Cornermark.png"));
    w.key(Key::Command('s'), cmd());
    let png = std::fs::read(dir.join("Cornermark.png")).unwrap();
    assert_eq!(Image::decode_png(&png).unwrap(), expected);
    assert_eq!(w.fakes.huds.lock().unwrap().last(), Some(&Hud::done("Saved Cornermark.png")));

    *w.fakes.save_to.lock().unwrap() = Some(dir.join("shot.jpg"));
    w.click("toolbar.save");
    let jpeg = std::fs::read(dir.join("shot.jpg")).unwrap();
    assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF], "a .jpg name writes JPEG");

    *w.fakes.save_to.lock().unwrap() = None;
    let before = w.fakes.huds.lock().unwrap().len();
    w.click("toolbar.save");
    assert_eq!(w.fakes.huds.lock().unwrap().len(), before, "a cancelled panel writes nothing and says nothing");
    std::fs::remove_dir_all(&dir).unwrap();
}
