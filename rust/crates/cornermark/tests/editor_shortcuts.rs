//! The editor's keyboard shortcuts and outputs that E1–E3 left (Swift
//! `EditorWindowController.commands`): zoom (⌘= ⌘+ ⇧⌘+ ⌘- ⌘0 ⌘1), paste (⌘V), Save Project
//! (⇧⌘S), Pin, the alert a failed save shows, and the screen eyedropper. Headless; the
//! clipboard, the panels, the pin, the alert and the screen sampler are fakes, so nothing
//! reaches the system and the real screen is never read.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cornermark::editor::eyedropper::{ColorSampler, Picked};
use cornermark::editor::tools::Tool;
use cornermark::editor::window::{self, SIZE};
use cornermark::editor::{EditorWindow, Services};
use cornermark_core::document::{AnnotationKind, Rgba};
use cornermark_render::{Image, render};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct Fakes {
    clipboard: Mutex<Option<Vec<u8>>>,
    save_to: Mutex<Option<PathBuf>>,
    project_to: Mutex<Option<PathBuf>>,
    project_names: Mutex<Vec<String>>,
    pinned: Mutex<Vec<(Image, f64)>>,
    alerts: Mutex<Vec<(String, String)>>,
    huds: Mutex<Vec<String>>,
    sampled: Mutex<Option<Rgba>>,
    samples: Mutex<u32>,
}

struct FakeSampler(Arc<Fakes>);

impl ColorSampler for FakeSampler {
    fn pick(&self, done: Picked) {
        *self.0.samples.lock().unwrap() += 1;
        done(*self.0.sampled.lock().unwrap());
    }
}

fn picture(w: u32, h: u32) -> Image {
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

fn world_on(image: Image) -> World {
    let fakes = Arc::new(Fakes::default());
    let f = fakes.clone();
    let services = Services {
        notify: Arc::new({
            let f = f.clone();
            move |hud| f.huds.lock().unwrap().push(hud.message)
        }),
        save_panel: Arc::new({
            let f = f.clone();
            move |_| f.save_to.lock().unwrap().clone()
        }),
        save_project_panel: Arc::new({
            let f = f.clone();
            move |name| {
                f.project_names.lock().unwrap().push(name.to_owned());
                f.project_to.lock().unwrap().clone()
            }
        }),
        paste: Arc::new({
            let f = f.clone();
            move || f.clipboard.lock().unwrap().clone()
        }),
        pin: Arc::new({
            let f = f.clone();
            move |image, scale| f.pinned.lock().unwrap().push((image, scale))
        }),
        alert: Arc::new({
            let f = f.clone();
            move |message: &str, detail: &str| f.alerts.lock().unwrap().push((message.to_owned(), detail.to_owned()))
        }),
        sampler: Arc::new(FakeSampler(f.clone())),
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

    fn command(&mut self, c: char) {
        self.key(Key::Command(c), cmd());
    }

    fn zoom(&self) -> f64 {
        self.rt.state.zoom()
    }

    fn canvas_size(&self) -> (f32, f32) {
        let [_, _, w, h] = self.find("editor.canvas").rect;
        (w, h)
    }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn zoom_keys_zoom_in_out_to_100_percent_and_back_to_fit() {
    let mut w = world();
    assert!(close(w.zoom(), 1.0), "a small capture fits at 100%");

    w.command('=');
    assert!(close(w.zoom(), 1.25), "⌘= zooms in by a quarter: {}", w.zoom());
    assert_eq!(w.canvas_size(), (500.0, 375.0), "the canvas shows at the zoom");
    w.command('+');
    assert!(close(w.zoom(), 1.5625), "⌘+ zooms in too");
    w.key(Key::Command('+'), Mods { cmd: true, shift: true, ..Mods::default() });
    assert!(close(w.zoom(), 1.953125), "⇧⌘+ zooms in too");
    w.command('-');
    assert!(close(w.zoom(), 1.5625), "⌘- zooms out by a fifth");
    w.command('0');
    assert!(close(w.zoom(), 1.0), "⌘0 fits the window again");
    w.command('-');
    w.command('1');
    assert!(close(w.zoom(), 1.0), "⌘1 shows 100%");

    for _ in 0..40 {
        w.command('=');
    }
    assert!(close(w.zoom(), 32.0), "zoom stops at 3200%: {}", w.zoom());
    for _ in 0..80 {
        w.command('-');
    }
    assert!(close(w.zoom(), 0.05), "zoom stops at 5%: {}", w.zoom());
    w.key(Key::Command('='), Mods { cmd: true, alt: true, ..Mods::default() });
    assert!(close(w.zoom(), 0.05), "Option with ⌘= is not a shortcut");
}

#[test]
fn a_zoomed_in_canvas_still_draws_where_the_pointer_is() {
    let mut w = world();
    w.command('1');
    w.command('=');
    w.key(Key::Text("r".into()), Mods::default());
    let [cx, cy, _, _] = w.find("editor.canvas").rect;
    let z = w.zoom() as f32;
    let at = |p: (f32, f32)| (cx + p.0 * z, cy + p.1 * z);
    let (a, b) = (at((20.0, 20.0)), at((120.0, 80.0)));
    w.rt.pointer_move(a.0, a.1);
    w.rt.pointer_down(a.0, a.1);
    w.frame();
    w.rt.pointer_move(b.0, b.1);
    w.rt.frame(1.0 / 60.0);
    w.rt.pointer_up(b.0, b.1);
    w.frame();
    let doc = w.rt.state.model.document();
    let Some(AnnotationKind::Rect { rect, .. }) = doc.annotations.last().map(|a| &a.kind) else {
        panic!("no rectangle: {:?}", doc.annotations)
    };
    assert!((rect.min_x() - 20.0).abs() < 1.0 && (rect.max_x() - 120.0).abs() < 1.0, "{rect:?}");
}

#[test]
fn paste_adds_the_clipboard_picture_in_the_middle_selected() {
    let mut w = world();
    *w.fakes.clipboard.lock().unwrap() = Some(picture(600, 80).encode_png(None));
    w.key(Key::Text("a".into()), Mods::default());
    w.command('v');
    let s = &w.rt.state;
    assert_eq!(s.model.tool(), Tool::Select, "a pasted picture is selected with the Select tool");
    let a = s.model.document().annotations.last().expect("pasted");
    let AnnotationKind::Image { rect, asset } = &a.kind else { panic!("not a picture: {a:?}") };
    // Swift: at most half the picture each way, aspect kept, centred, kept inside.
    assert!(close(rect.width(), 200.0) && close(rect.height(), 200.0 * 80.0 / 600.0), "{rect:?}");
    assert!(close(rect.mid_x(), 200.0) && close(rect.mid_y(), 150.0), "{rect:?}");
    assert_eq!(s.model.selection(), Some(a.id));
    assert_eq!(s.assets.image(asset).map(|i| (i.width(), i.height())), Some((600, 80)));

    *w.fakes.clipboard.lock().unwrap() = None;
    let before = w.rt.state.model.document().annotations.len();
    w.command('v');
    assert_eq!(w.rt.state.model.document().annotations.len(), before, "nothing to paste adds nothing");
}

#[test]
fn save_project_writes_a_cornermark_project_that_opens_again() {
    let dir = std::env::temp_dir().join(format!("cornermark-editor-project-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut w = world();
    *w.fakes.project_to.lock().unwrap() = Some(dir.join("Shot.cornermark"));
    w.key(Key::Text("r".into()), Mods::default());
    w.rt.state.model.press(cornermark_core::geometry::Point::new(10.0, 10.0), 1.0, false);
    w.rt.state.model.drag(cornermark_core::geometry::Point::new(90.0, 60.0), 1.0, false);
    w.rt.state.model.release();
    let stored = Arc::new(Mutex::new(0));
    let s2 = stored.clone();
    w.rt.state.on_save_project = Some(Arc::new(move |_, _| *s2.lock().unwrap() += 1));

    w.key(Key::Command('s'), Mods { cmd: true, shift: true, ..Mods::default() });
    assert_eq!(*w.fakes.project_names.lock().unwrap(), ["Untitled.cornermark"]);
    let (doc, assets) = cornermark::editor::project::read(&dir.join("Shot.cornermark")).expect("a project was written");
    // serde_json reads doubles to within an ulp (learnings/E2.md): compare what shows.
    let ids = |d: &cornermark_core::document::Document| d.annotations.iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(ids(&doc), ids(w.rt.state.model.document()));
    assert_eq!(render(&doc, &assets).rgba(), w.rt.state.rendered().rgba());
    assert_eq!(*stored.lock().unwrap(), 1, "the capture's own edit is stored too (Swift onSaveProject)");
    assert!(w.fakes.save_to.lock().unwrap().is_none() && w.fakes.huds.lock().unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pin_pins_the_finished_picture_at_the_capture_scale() {
    let mut w = world();
    w.click("toolbar.pin");
    let pinned = w.fakes.pinned.lock().unwrap();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].0.rgba(), w.rt.state.rendered().rgba());
    assert_eq!(pinned[0].1, 2.0);
}

#[test]
fn a_save_that_fails_shows_an_alert_not_a_hud() {
    let mut w = world();
    *w.fakes.save_to.lock().unwrap() = Some(std::env::temp_dir().join("cornermark-no-such-folder-e4").join("x").join("shot.png"));
    w.command('s');
    let alerts = w.fakes.alerts.lock().unwrap();
    assert_eq!(alerts.len(), 1, "a failed save is an alert");
    assert_eq!(alerts[0].0, "Could not save");
    assert!(!alerts[0].1.is_empty(), "the alert says why");
    assert!(w.fakes.huds.lock().unwrap().is_empty(), "no HUD");
}

#[test]
fn the_eyedropper_takes_the_colour_the_sampler_picks() {
    let mut w = world();
    w.key(Key::Text("a".into()), Mods::default());
    let before = w.rt.state.model.active_style().color;
    *w.fakes.sampled.lock().unwrap() = None;
    w.click("prop.eyedropper");
    assert_eq!(*w.fakes.samples.lock().unwrap(), 1);
    assert_eq!(w.rt.state.model.active_style().color, before, "a cancelled pick changes nothing");

    let picked = Rgba::new(0.2, 0.6, 0.4, 1.0);
    *w.fakes.sampled.lock().unwrap() = Some(picked);
    w.click("prop.eyedropper");
    assert_eq!(w.rt.state.model.active_style().color, picked);
}

#[test]
fn every_tool_letter_picks_its_tool_and_shift_picks_the_filled_shape() {
    let mut w = world();
    // Swift's ToolRegistry keys.
    let table = [
        ("a", false, Tool::Arrow),
        ("l", false, Tool::Line),
        ("r", false, Tool::Rect),
        ("R", true, Tool::FilledRect),
        ("o", false, Tool::Ellipse),
        ("O", true, Tool::FilledEllipse),
        ("t", false, Tool::Text),
        ("n", false, Tool::Counter),
        ("p", false, Tool::Pencil),
        ("h", false, Tool::Highlighter),
        ("b", false, Tool::Blur),
        ("x", false, Tool::Pixelate),
        ("s", false, Tool::Spotlight),
        ("c", false, Tool::Crop),
        ("g", false, Tool::Background),
        ("v", false, Tool::Select),
    ];
    for (key, shift, tool) in table {
        w.key(Key::Text(key.into()), Mods { shift, ..Mods::default() });
        assert_eq!(w.rt.state.model.tool(), tool, "{key} (shift {shift})");
    }
    w.key(Key::Text("q".into()), Mods::default());
    assert_eq!(w.rt.state.model.tool(), Tool::Select, "a letter no tool has does nothing");
}

#[test]
fn arrows_nudge_the_selection_shift_by_ten_and_delete_removes_it() {
    let mut w = world();
    w.key(Key::Text("r".into()), Mods::default());
    let m = &mut w.rt.state.model;
    m.press(cornermark_core::geometry::Point::new(10.0, 10.0), 1.0, false);
    m.drag(cornermark_core::geometry::Point::new(60.0, 40.0), 1.0, false);
    m.release();
    let id = m.document().annotations[0].id;
    w.key(Key::Text("v".into()), Mods::default());
    w.rt.state.model.select(Some(id));
    let origin = |w: &World| match &w.rt.state.model.document().annotations[0].kind {
        AnnotationKind::Rect { rect, .. } => (rect.min_x(), rect.min_y()),
        k => panic!("{k:?}"),
    };
    w.key(Key::Right, Mods::default());
    w.key(Key::Down, Mods { shift: true, ..Mods::default() });
    w.key(Key::Left, Mods { shift: true, ..Mods::default() });
    w.key(Key::Up, Mods::default());
    assert_eq!(origin(&w), (1.0, 19.0));
    w.command('z');
    assert_eq!(origin(&w), (10.0, 10.0), "a run of nudges is one undo step");
    w.rt.state.model.select(Some(id));
    w.key(Key::Delete, Mods::default());
    assert!(w.rt.state.model.document().annotations.is_empty(), "Delete removes the selection");
}
