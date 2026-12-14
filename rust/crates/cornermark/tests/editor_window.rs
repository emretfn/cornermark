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

fn texts(w: &World) -> Vec<String> {
    w.rt.state
        .model
        .document()
        .annotations
        .iter()
        .filter_map(|a| if let AnnotationKind::Text { string, .. } = &a.kind { Some(string.clone()) } else { None })
        .collect()
}

#[test]
fn the_toolbar_offers_the_drawing_tools_and_the_property_bar_follows_the_tool() {
    let mut w = world();
    assert!(w.find("prop.hint").rect[2] > 0.0, "Select shows its hint");
    w.key(Key::Text("r".into()), Mods { shift: true, ..Mods::default() });
    assert_eq!(w.rt.state.model.tool(), Tool::FilledRect);
    w.find("prop.colors");
    assert!(w.rt.elements().iter().all(|e| e.key.as_deref() != Some("prop.width")), "a filled rect has no width");
    w.key(Key::Text("p".into()), Mods::default());
    w.find("prop.width");
    w.click("prop.chip.4");
    assert_eq!(
        w.rt.state.model.style(Tool::Pencil).color,
        cornermark_core::document::Rgba::from_hex(0x1E88F0, 1.0),
        "a chip sets the colour"
    );
    w.key(Key::Text("a".into()), Mods::default());
    w.find("prop.arrowStyle");
    w.key(Key::Text("t".into()), Mods::default());
    w.find("prop.textStyle");
    w.find("prop.fontSize");
}

#[test]
fn a_selected_rect_shows_handles_and_a_corner_drag_resizes_it() {
    let mut w = world();
    w.key(Key::Text("r".into()), Mods::default());
    w.drag((100.0, 100.0), (200.0, 180.0));
    w.key(Key::Text("v".into()), Mods::default());
    w.drag((150.0, 100.0), (150.0, 100.0));
    assert!(w.rt.state.model.selection().is_some());
    for i in 0..8 {
        w.find(&format!("editor.handle.{i}"));
    }
    w.drag((200.0, 180.0), (260.0, 220.0));
    match &w.rt.state.model.document().annotations[0].kind {
        AnnotationKind::Rect { rect, .. } => {
            assert!((rect.width() - 160.0).abs() < 1.5 && (rect.height() - 120.0).abs() < 1.5, "{rect:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(w.rt.state.display.shown_rgba(), render(w.rt.state.model.document(), &w.rt.state.assets).rgba());
}

#[test]
fn the_text_tool_types_into_an_inline_editor_and_escape_commits() {
    let mut w = world();
    w.key(Key::Text("t".into()), Mods::default());
    w.drag((120.0, 100.0), (120.0, 100.0));
    let field = w.find("canvas.textEditor");
    let [cx, cy, _, _] = w.find("editor.canvas").rect;
    assert!((field.rect[0] - (cx + 120.0)).abs() < 2.0 && (field.rect[1] - (cy + 100.0)).abs() < 2.0, "at the click: {:?}", field.rect);
    w.rt.key(KeyEvent { key: Key::Text("Hello".into()), mods: Mods::default() });
    w.frame();
    assert_eq!(w.rt.presented_focus_key(), Some("canvas.textEditor.field"), "the editor has the keys");
    w.key(Key::Text("a".into()), Mods::default());
    assert_eq!(w.rt.state.model.tool(), Tool::Text, "letters type, they do not switch tools");
    w.key(Key::Escape, Mods::default());
    assert_eq!(texts(&w), vec!["Helloa".to_string()]);
    assert!(w.rt.elements().iter().all(|e| e.key.as_deref() != Some("canvas.textEditor")), "the editor is gone");
    assert_eq!(w.rt.state.display.shown_rgba(), render(w.rt.state.model.document(), &w.rt.state.assets).rgba());
}

#[test]
fn arabic_text_is_typed_and_rendered_right_to_left() {
    let mut w = world();
    w.key(Key::Text("t".into()), Mods::default());
    w.drag((60.0, 100.0), (60.0, 100.0));
    w.rt.key(KeyEvent { key: Key::Text("مرحبا بالعالم".into()), mods: Mods::default() });
    w.frame();
    w.key(Key::Escape, Mods::default());
    assert_eq!(texts(&w), vec!["مرحبا بالعالم".to_string()]);
    // The renderer shapes it right to left (golden `annotation-text-arabic` checks the pixels);
    // the canvas shows the export's pixels.
    let image = render(w.rt.state.model.document(), &w.rt.state.assets);
    assert_eq!(w.rt.state.display.shown_rgba(), image.rgba());
}

#[test]
fn an_arrow_pencil_or_highlighter_in_flight_shows_as_the_export_would_draw_it() {
    for key in ["a", "p", "h"] {
        let mut w = world();
        w.key(Key::Text(key.into()), Mods::default());
        let [cx, cy, _, _] = w.find("editor.canvas").rect;
        w.rt.pointer_move(cx + 40.0, cy + 40.0);
        w.rt.pointer_down(cx + 40.0, cy + 40.0);
        w.frame();
        for i in 1..=30 {
            let t = i as f32;
            w.rt.pointer_move(cx + 40.0 + t * 9.0, cy + 40.0 + (t * 0.4).sin() * 60.0 + t * 3.0);
            w.rt.frame(1.0 / 60.0);
        }
        let (live, _) = w.rt.state.model.live();
        let mut doc = w.rt.state.model.document().clone();
        doc.annotations.push(live.expect("a stroke in flight"));
        let want = render(&doc, &w.rt.state.assets);
        let (a, b) = (w.rt.state.display.shown_rgba(), want.rgba());
        // The live overlay draws through a clip mask, a channel or two off the export's rounding.
        let worst = (0..a.len()).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
        assert!(worst <= 2, "{key}: the live preview is the export's stroke, whole (worst channel off by {worst})");
        w.rt.pointer_up(cx + 310.0, cy + 100.0);
        w.frame();
    }
}

#[test]
fn the_palette_takes_a_custom_colour_and_keeps_favourites() {
    use cornermark::editor::prefs::Prefs;
    use cornermark_core::document::Rgba;
    let picked = Rgba::new(0.2, 0.6, 0.4, 1.0);
    let services = Services { pick_color: Arc::new(move |_| Some(picked)), prefs: Prefs::memory(), ..Services::inert() };
    let mut rt = window::app(picture(), 2.0, services).headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let mut w = World { rt, fakes: Arc::new(Fakes::default()) };
    w.key(Key::Text("p".into()), Mods::default());
    w.click("prop.colorWell");
    assert_eq!(w.rt.state.model.style(Tool::Pencil).color, picked, "the custom colour comes from the colour panel");
    w.click("prop.favorite");
    assert_eq!(w.rt.state.services.prefs.favorite_colors(), vec![picked], "the star saves it to the palette");
    w.click("prop.chip.0");
    w.click("prop.favoriteChip.0");
    assert_eq!(w.rt.state.model.style(Tool::Pencil).color, picked, "a favourite chip picks it again");
}

#[test]
fn a_style_preset_is_saved_for_its_tool() {
    let mut w = world();
    w.key(Key::Text("p".into()), Mods::default());
    w.rt.state.edit_style(|s| s.width = 17.0, "width");
    w.rt.state.style_preset_name = Some(rune::TextEdit::default());
    w.rt.state.style_preset_name.as_mut().unwrap().text = "Thick".into();
    w.rt.invalidate();
    w.frame();
    w.find("prop.presetName");
    w.click("prop.presetSave");
    let saved = w.rt.state.services.prefs.style_presets();
    assert_eq!((saved.len(), saved[0].name.as_str(), saved[0].tool.as_str(), saved[0].style.width), (1, "Thick", "pencil", 17.0));
    w.rt.state.edit_style(|s| s.width = 3.0, "width");
    w.key(Key::Text("a".into()), Mods::default());
    w.key(Key::Text("p".into()), Mods::default());
    w.find("prop.presets");
    assert!(w.rt.state.services.prefs.style_presets().iter().all(|p| p.tool == "pencil"));
}

/// The toolbar's geometry control turns and flips the picture, each step undoable (Swift
/// `geometryControl`: Rotate 90° clockwise, Flip horizontally, Flip vertically).
#[test]
fn the_geometry_control_rotates_and_flips_the_picture() {
    let mut w = world();
    let [x, y, gw, gh] = w.find("toolbar.geometry").rect;
    let segment = |i: f32| (x + gw * (i + 0.5) / 4.0, y + gh / 2.0);
    let press = |w: &mut World, (px, py): (f32, f32)| {
        w.rt.pointer_down(px, py);
        w.rt.pointer_up(px, py);
        w.frame();
    };
    press(&mut w, segment(0.0));
    assert_eq!(w.rt.state.model.document().geometry.quarter_turns, 1);
    let [_, _, cw, ch] = w.find("editor.canvas").rect;
    assert_eq!((cw, ch), (300.0, 400.0), "the canvas turns with the picture");
    press(&mut w, segment(1.0));
    assert!(w.rt.state.model.document().geometry.flip_h);
    press(&mut w, segment(2.0));
    assert!(w.rt.state.model.document().geometry.flip_v);
    w.click("toolbar.undo");
    assert!(!w.rt.state.model.document().geometry.flip_v, "undo takes the last flip back");
}

/// Resize, the geometry control's last segment, opens the output-scale panel: a preset sets the
/// scale and the panel says the size the export will have (Swift `ResizePanel`).
#[test]
fn resize_opens_the_output_scale_panel_and_a_preset_sets_it() {
    let mut w = world();
    let [x, y, gw, gh] = w.find("toolbar.geometry").rect;
    w.rt.pointer_down(x + gw * 3.5 / 4.0, y + gh / 2.0);
    w.rt.pointer_up(x + gw * 3.5 / 4.0, y + gh / 2.0);
    w.frame();
    w.click("resize.preset.50");
    assert_eq!(w.rt.state.model.document().output_scale, 0.5);
    assert_eq!(w.find("resize.size").text.as_deref(), Some("Exports at 200 × 150 px"));
    assert_eq!(w.rt.state.rendered().width(), 200, "the export follows the scale");
}

/// The status bar (Swift `StatusBar`): the source, crop and output sizes and the annotation
/// count on the leading side, and the zoom with its out, in and fit buttons on the trailing one.
#[test]
fn the_status_bar_reads_out_the_sizes_and_zooms() {
    let mut w = world();
    let info = |w: &World| w.find("status.info").text.unwrap_or_default();
    assert_eq!(info(&w), "Source 400 × 300   ·   Output 400 × 300 px   ·   0 annotations");
    assert_eq!(w.find("status.zoom").text.as_deref(), Some("100%"));
    w.click("status.zoomIn");
    assert_eq!(w.find("status.zoom").text.as_deref(), Some("125%"));
    w.click("status.zoomOut");
    w.click("status.zoomOut");
    assert_eq!(w.find("status.zoom").text.as_deref(), Some("80%"));
    w.click("status.fit");
    assert_eq!(w.find("status.zoom").text.as_deref(), Some("100%"), "fitted: never past 100%");

    w.key(Key::Text("a".into()), Mods::default());
    w.drag((40.0, 40.0), (200.0, 160.0));
    assert_eq!(info(&w), "Source 400 × 300   ·   Output 400 × 300 px   ·   1 annotation");
    let crop = cornermark_core::document::EditCommand::SetCrop(Some(cornermark_core::geometry::Rect::new(0.0, 0.0, 200.0, 100.0)));
    w.rt.state.change_geometry(crop);
    w.rt.invalidate();
    w.frame();
    assert_eq!(info(&w), "Source 400 × 300   ·   Crop 200 × 100   ·   Output 200 × 100 px   ·   1 annotation");
}

/// A pinch on the canvas zooms it (Swift `CanvasScrollView.magnify`): by 1 + the pinch's change,
/// and the zoom stays where the fingers left it.
#[test]
fn a_pinch_zooms_the_canvas() {
    let mut w = world();
    let [x, y, cw, ch] = w.find("editor.canvas").rect;
    let at = (x + cw / 2.0, y + ch / 2.0);
    w.rt.pointer_move(at.0, at.1);
    for (delta, phase) in [(0.0, rune::GesturePhase::Began), (0.5, rune::GesturePhase::Moved), (0.0, rune::GesturePhase::Ended)] {
        w.rt.magnify_event(rune::MagnifyEvent::new(delta).at(at.0, at.1).phase(phase));
        w.frame();
    }
    assert!((w.rt.state.zoom() - 1.5).abs() < 1e-6, "zoom {}", w.rt.state.zoom());
    assert_eq!(w.find("status.zoom").text.as_deref(), Some("150%"));
}

/// Picture files dropped on the canvas join it as image annotations (Swift `handleDrop`): each
/// centred where it landed, the next 24 pixels further on, at most half the picture each way;
/// the last one is selected with the Select tool. Other files are not taken.
#[test]
fn pictures_dropped_on_the_canvas_join_it() {
    let mut w = world();
    let dir = std::env::temp_dir().join(format!("cornermark-editor-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, text) = (dir.join("a.png"), dir.join("b.PNG"), dir.join("notes.txt"));
    std::fs::write(&a, w.rt.state.png()).unwrap();
    std::fs::write(&b, w.rt.state.png()).unwrap();
    std::fs::write(&text, b"not a picture").unwrap();
    let [cx, cy, _, _] = w.find("editor.canvas").rect;
    let z = w.rt.state.zoom() as f32;
    w.rt.drop_files(vec![a, text, b], Some((cx + 200.0 * z, cy + 150.0 * z)));
    w.frame();
    let images: Vec<cornermark_core::geometry::Rect> =
        w.rt.state
            .model
            .document()
            .annotations
            .iter()
            .filter_map(|a| match &a.kind {
                AnnotationKind::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
    use cornermark_core::geometry::Rect;
    assert_eq!(images, vec![Rect::new(100.0, 75.0, 200.0, 150.0), Rect::new(124.0, 99.0, 200.0, 150.0)]);
    assert_eq!(w.rt.state.model.tool(), Tool::Select);
    let last = w.rt.state.model.document().annotations.last().unwrap().id;
    assert_eq!(w.rt.state.model.selection(), Some(last));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The drag handle in the toolbar (Swift `DragHandleView`) hands other apps the rendered picture
/// as a PNG file named like a screenshot.
#[test]
fn the_drag_handle_writes_the_rendered_png_to_drag() {
    let w = world();
    assert!(w.find("toolbar.dragHandle").rect[2] > 0.0);
    let dir = std::env::temp_dir().join(format!("cornermark-editor-drag-{}", std::process::id()));
    let file = w.rt.state.drag_file_in(&dir).expect("written");
    assert_eq!(file.file_name().unwrap().to_str(), Some("Cornermark 2026-12-12 at 10.00.00.png"));
    assert_eq!(std::fs::read(&file).unwrap(), w.rt.state.png());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Each drag of the Resize slider is one undo step (Swift ends coalescing when tracking ends),
/// and a click outside the panel closes it (Swift's popover is transient).
#[test]
fn the_resize_slider_undoes_a_drag_at_a_time_and_an_outside_click_closes_the_panel() {
    let mut w = world();
    let [x, y, gw, gh] = w.find("toolbar.geometry").rect;
    w.rt.pointer_down(x + gw * 3.5 / 4.0, y + gh / 2.0);
    w.rt.pointer_up(x + gw * 3.5 / 4.0, y + gh / 2.0);
    w.frame();
    let slide = |w: &mut World, from: f32, to: f32| {
        let [sx, sy, sw, sh] = w.find("resize.scale").rect;
        let (a, b, my) = (sx + sw * from, sx + sw * to, sy + sh / 2.0);
        w.rt.pointer_move(a, my);
        w.rt.pointer_down(a, my);
        w.frame();
        w.rt.pointer_move((a + b) / 2.0, my);
        w.rt.frame(1.0 / 60.0);
        w.rt.pointer_move(b, my);
        w.rt.frame(1.0 / 60.0);
        w.rt.pointer_up(b, my);
        w.frame();
    };
    slide(&mut w, 0.1, 0.5);
    let first = w.rt.state.model.document().output_scale;
    slide(&mut w, 0.5, 0.9);
    assert!(w.rt.state.model.document().output_scale > first);
    w.rt.state.undo();
    assert_eq!(w.rt.state.model.document().output_scale, first, "undo takes back the second drag only");

    assert!(w.rt.state.resize_open);
    let [cx, cy, _, _] = w.find("editor.canvas").rect;
    w.rt.pointer_down(cx + 5.0, cy + 5.0);
    w.rt.pointer_up(cx + 5.0, cy + 5.0);
    w.frame();
    assert!(!w.rt.state.resize_open, "a click outside closes the panel");
}
