//! The editor window's pixel effects, crop and background panel drawn headless (Swift
//! `HarnessEditor`'s redaction, crop and background checks): redactions preview while they are
//! dragged, the crop frame shapes and applies, and the panel's controls edit the background.
//! The open panel, the colour picker and the clipboard are fakes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark::capture::output::Outputs;
use cornermark::editor::display::PreviewStrategy;
use cornermark::editor::prefs::Prefs;
use cornermark::editor::tools::Tool;
use cornermark::editor::window::{self, SIZE};
use cornermark::editor::{EditorWindow, Services};
use cornermark_core::document::{Annotation, AnnotationKind, BackgroundFill, BlurMode, Document, Rgba};
use cornermark_core::geometry::{Point, Rect};
use cornermark_render::{Image, render};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

struct NoClipboard;

impl Outputs for NoClipboard {
    fn copy_png(&self, _: &[u8]) -> bool {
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

fn picture(w: u32, h: u32) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[((x * 7) % 256) as u8, ((y * 5) % 256) as u8, ((x ^ y) % 256) as u8, 255]);
        }
    }
    Image::new(w, h, rgba)
}

#[derive(Default)]
struct Fakes {
    open: Mutex<Option<PathBuf>>,
    color: Mutex<Option<Rgba>>,
}

struct World {
    rt: Runtime<EditorWindow>,
    fakes: Arc<Fakes>,
}

fn world_on(image: Image) -> World {
    cornermark_l10n::set_language_in(cornermark_l10n::Language::En, "en_US");
    let fakes = Arc::new(Fakes::default());
    let (f1, f2) = (fakes.clone(), fakes.clone());
    let services = Services {
        outputs: Arc::new(NoClipboard),
        notify: Arc::new(|_| {}),
        save_panel: Arc::new(|_| None),
        open_image: Arc::new(move || f1.open.lock().unwrap().clone()),
        pick_color: Arc::new(move |_| *f2.color.lock().unwrap()),
        prefs: Prefs::memory(),
        ..Services::inert()
    };
    let app = window::app(image, 2.0, services);
    let mut rt = app.headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    World { rt, fakes }
}

fn world() -> World {
    world_on(picture(400, 300))
}

impl World {
    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.try_find(key).unwrap_or_else(|| panic!("no part keyed {key}"))
    }

    fn try_find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.find(key).rect;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frame();
    }

    fn tool(&mut self, letter: &str) {
        self.key(Key::Text(letter.into()));
    }

    /// The window point of source pixel `p`.
    fn at(&self, p: (f32, f32)) -> (f32, f32) {
        let [cx, cy, _, _] = self.find("editor.canvas").rect;
        let z = self.rt.state.zoom() as f32;
        let canvas = self.rt.state.display.plan.source_to_canvas.apply(Point::new(f64::from(p.0), f64::from(p.1)));
        (cx + canvas.x as f32 * z, cy + canvas.y as f32 * z)
    }

    /// Presses at `from` and moves to `to` without releasing.
    fn hold(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (a, b) = (self.at(from), self.at(to));
        self.rt.pointer_move(a.0, a.1);
        self.rt.pointer_down(a.0, a.1);
        self.frame();
        for i in 1..=4 {
            let t = i as f32 / 4.0;
            self.rt.pointer_move(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            self.rt.frame(1.0 / 60.0);
        }
        self.frame();
    }

    fn release(&mut self, at: (f32, f32)) {
        let p = self.at(at);
        self.rt.pointer_up(p.0, p.1);
        self.frame();
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.hold(from, to);
        self.release(to);
    }

    fn shown(&self) -> Vec<u8> {
        self.rt.state.display.shown_rgba().to_vec()
    }

    fn rendered(&self, doc: &Document) -> Vec<u8> {
        render(doc, &self.rt.state.assets).rgba().to_vec()
    }
}

fn with(doc: &Document, live: Annotation) -> Document {
    let mut d = doc.clone();
    d.annotations.push(live);
    d
}

#[test]
fn a_small_blur_previews_for_real_while_it_is_dragged() {
    let mut w = world();
    w.tool("b");
    assert_eq!(w.rt.state.model.tool(), Tool::Blur);
    w.hold((20.0, 30.0), (180.0, 150.0));
    let live = w.rt.state.model.live().0.expect("a blur in flight");
    assert_eq!(PreviewStrategy::of(&live.kind, 400.0 * 300.0), PreviewStrategy::Rebuild);
    let preview = w.rendered(&with(w.rt.state.model.document(), live));
    assert_eq!(w.shown(), preview, "the canvas shows the blur the release will make");
    w.release((180.0, 150.0));
    assert!(matches!(w.rt.state.model.document().annotations[0].kind, AnnotationKind::Blur { mode: BlurMode::Smooth, .. }));
    assert_eq!(w.shown(), w.rendered(w.rt.state.model.document()));
}

#[test]
fn a_pixelate_preview_keeps_its_seed_and_lands_as_previewed() {
    let mut w = world();
    w.tool("x");
    w.hold((40.0, 40.0), (200.0, 160.0));
    let live = w.rt.state.model.live().0.unwrap();
    let preview = w.shown();
    assert_eq!(preview, w.rendered(&with(w.rt.state.model.document(), live.clone())));
    w.release((200.0, 160.0));
    assert_eq!(w.rt.state.model.document().annotations[0].kind, live.kind, "the same seed, so no shimmer on release");
    assert_eq!(w.shown(), preview);
}

#[test]
fn a_big_redaction_previews_frosted_and_renders_on_release() {
    let mut w = world_on(picture(900, 700));
    w.tool("b");
    let before = w.shown();
    w.hold((10.0, 10.0), (600.0, 500.0));
    let live = w.rt.state.model.live().0.unwrap();
    assert_eq!(PreviewStrategy::of(&live.kind, 900.0 * 700.0), PreviewStrategy::Frosted, "over 160 000 px²");
    let frosted = w.shown();
    assert_ne!(frosted, before, "the outline shows");
    assert_ne!(frosted, w.rendered(&with(w.rt.state.model.document(), live)), "not blurred yet");
    w.release((600.0, 500.0));
    assert_eq!(w.shown(), w.rendered(w.rt.state.model.document()), "blurred for real on release");
}

#[test]
fn a_spotlight_dims_the_whole_picture_while_it_is_dragged() {
    let mut w = world();
    w.tool("s");
    w.hold((100.0, 100.0), (200.0, 180.0));
    let live = w.rt.state.model.live().0.unwrap();
    let preview = w.shown();
    let expected = w.rendered(&with(w.rt.state.model.document(), live));
    let off = preview.iter().zip(&expected).filter(|(a, b)| a.abs_diff(**b) > 2).count();
    assert!(off == 0, "{off} channels differ from the spotlight's render");
    w.release((200.0, 180.0));
    assert_eq!(w.shown(), w.rendered(w.rt.state.model.document()));
}

#[test]
fn the_property_bar_switches_blur_mode_and_hints_for_tools_without_controls() {
    let mut w = world();
    assert!(w.find("prop.hint").rect[2] > 0.0, "Select's hint");
    w.tool("b");
    w.find("prop.blurMode");
    w.tool("x");
    w.find("prop.pixelBlock");
    w.tool("b");
    w.rt.state.edit_style(|s| s.blur_mode = BlurMode::Secure, "blurMode");
    w.frame();
    w.drag((10.0, 10.0), (100.0, 100.0));
    assert!(matches!(w.rt.state.model.document().annotations[0].kind, AnnotationKind::Blur { mode: BlurMode::Secure, .. }));
    w.tool("s");
    w.find("prop.hint");
}

#[test]
fn crop_shows_the_frame_shapes_it_and_return_applies() {
    let mut w = world();
    w.tool("c");
    assert_eq!(w.rt.state.model.tool(), Tool::Crop);
    for part in ["crop.frame", "crop.readout", "crop.apply", "crop.cancel", "crop.reset", "crop.aspect"] {
        w.find(part);
    }
    assert!(w.try_find("crop.third.v1").is_none(), "no thirds at rest");
    w.hold((1.0, 1.0), (100.0, 50.0));
    w.find("crop.third.v1");
    w.release((100.0, 50.0));
    assert_eq!(w.rt.state.model.crop_draft().unwrap().rect, Rect::new(100.0, 50.0, 300.0, 250.0));
    w.key(Key::Enter);
    assert_eq!(w.rt.state.model.document().crop, Some(Rect::new(100.0, 50.0, 300.0, 250.0)));
    assert_eq!(w.rt.state.model.tool(), Tool::Select);
    assert!(w.try_find("crop.frame").is_none());
    assert_eq!(w.rt.state.display.size(), (300, 250), "the canvas shows the crop");
    assert_eq!(w.shown(), w.rendered(w.rt.state.model.document()));

    w.tool("c");
    assert_eq!(w.rt.state.display.size(), (400, 300), "cropping again shows the whole picture");
    w.click("crop.reset");
    w.click("crop.apply");
    assert_eq!(w.rt.state.model.document().crop, None, "reset and apply: the whole picture");
    w.tool("c");
    w.drag((399.0, 299.0), (300.0, 200.0));
    w.key(Key::Escape);
    assert_eq!(w.rt.state.model.tool(), Tool::Select, "Esc leaves the crop as it was");
    assert_eq!(w.rt.state.model.document().crop, None);
}

#[test]
fn the_background_panel_picks_fills_frames_and_presets() {
    let dir = std::env::temp_dir().join(format!("cornermark-editor-bg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = world();
    assert!(w.try_find("editor.backgroundPanel").is_none());
    w.tool("g");
    assert_eq!(w.find("editor.backgroundPanel").rect[2], 284.0);
    w.click("bg.fill.3");
    assert_eq!(w.rt.state.background().unwrap().fill, BackgroundFill::Builtin { index: 3 });
    assert_eq!(w.shown(), w.rendered(w.rt.state.model.document()), "the canvas shows the background");
    w.click("bg.shadow");
    assert!(!w.rt.state.background().unwrap().shadow, "Shadow is on by default; a click turns it off");
    w.click("bg.none");
    assert_eq!(w.rt.state.background(), None);

    *w.fakes.color.lock().unwrap() = Some(Rgba::opaque(0.2, 0.4, 0.6));
    w.click("bg.solid");
    assert_eq!(w.rt.state.background().unwrap().fill, BackgroundFill::Solid(Rgba::opaque(0.2, 0.4, 0.6)));

    let file = dir.join("backdrop.png");
    std::fs::write(&file, picture(30, 20).encode_png(None)).unwrap();
    *w.fakes.open.lock().unwrap() = Some(file);
    w.click("bg.image");
    let BackgroundFill::Image { asset } = w.rt.state.background().unwrap().fill.clone() else { panic!("an image fill") };
    assert_eq!(w.rt.state.assets.image(&asset).unwrap(), picture(30, 20));

    // Presets: save under a name, change the fill, apply the preset back.
    w.rt.state.preset_name = rune::TextEdit::new("Brand");
    w.click("bg.presetSave");
    assert_eq!(w.rt.state.preset_name.text, "", "the field clears");
    w.click("bg.fill.0");
    w.click("bg.preset.apply.Brand");
    assert!(matches!(w.rt.state.background().unwrap().fill, BackgroundFill::Image { .. }));
    w.click("bg.preset.delete.Brand");
    assert!(w.rt.state.services.prefs.background_presets().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn background_thumbnails_are_the_renderers_gradients() {
    let thumb = cornermark::editor::panel::thumbnail(0);
    assert_eq!((thumb.width(), thumb.height()), (88, 88), "twice the 44 pt tile");
    // Sunset runs from #FF9A8B at the top-left corner (45°).
    let [r, g, b, a] = thumb.pixel(1, 1);
    assert!(r > 240 && (140..175).contains(&g) && (120..150).contains(&b) && a == 255, "{:?}", [r, g, b, a]);
}
