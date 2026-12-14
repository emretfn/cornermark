//! Zooms in the video editor, drawn headless over a synthetic project (Swift `ZoomLaneView`,
//! `ZoomPanel` and `VideoEditorWindowController`'s zoom edits): a click on the zoom lane adds a
//! zoom and picks it, a drag moves it as one undo step, the picked zoom takes ⌘B, Delete and Esc
//! before the clips do, and its settings take the settings column over.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Hud;
use cornermark::video_editor::timeline::{Layout, metrics};
use cornermark::video_editor::window::{self, SIZE};
use cornermark::video_editor::{Services, VideoEditorWindow};
use cornermark_core::clip_timeline::Clip;
use cornermark_core::project::{ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject, ZoomMode};
use cornermark_platform::media::{BgraFrame, MediaError, Mp4Writer, Pixels, VideoSettings};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

/// A 320 × 180, 30 fps project of `frames` frames: frame `n` is grey level `n * 4`.
fn project(folder: &Path, frames: u32) -> Option<RecordingProject> {
    std::fs::create_dir_all(folder).unwrap();
    let settings = VideoSettings { width: 320, height: 180, fps: 30, bit_rate: 2_000_000, real_time: false, fragment_seconds: None };
    let mut writer = match Mp4Writer::create(&folder.join(ProjectFile::VIDEO), &settings) {
        Ok(w) => w,
        Err(MediaError::Unsupported) => {
            eprintln!("SKIPPED: no system H.264 encoder here");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    for n in 0..frames {
        while !writer.is_ready() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let data = vec![(n * 4) as u8; 320 * 180 * 4];
        writer.append(&Pixels::Bgra(BgraFrame::packed(320, 180, data)), i64::from(n) * 1_000_000_000 / 30).unwrap();
    }
    writer.finish(i64::from(frames) * 1_000_000_000 / 30).unwrap();
    let duration = f64::from(frames) / 30.0;
    let source = ProjectSource {
        pixel_width: 320,
        pixel_height: 180,
        point_width: 160.0,
        point_height: 90.0,
        fps: 30,
        duration,
        ..ProjectSource::default()
    };
    let edits = ProjectEdits { clips: vec![Clip { start: 0.0, end: duration }], ..ProjectEdits::default() };
    let project = RecordingProject::new(source, ProjectEvents::default(), edits);
    ProjectFile::write(&project, folder).unwrap();
    Some(project)
}

#[derive(Default)]
struct Fakes {
    huds: Mutex<Vec<Hud>>,
    save_to: Mutex<Option<PathBuf>>,
    saved_as: Mutex<Vec<(PathBuf, PathBuf)>>,
}

struct World {
    rt: Runtime<VideoEditorWindow>,
    fakes: Arc<Fakes>,
    folder: PathBuf,
    dir: tempfile::TempDir,
}

fn world(frames: u32) -> Option<World> {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Demo.cornermarkvideo");
    let project = project(&folder, frames)?;
    let fakes = Arc::new(Fakes::default());
    let (f1, f2, f3) = (fakes.clone(), fakes.clone(), fakes.clone());
    let services = Services {
        notify: Arc::new(move |hud| f1.huds.lock().unwrap().push(hud)),
        choose_save_location: Arc::new(move |_| f2.save_to.lock().unwrap().clone()),
        saved_as: Arc::new(move |from, to, _| f3.saved_as.lock().unwrap().push((from.to_path_buf(), to.to_path_buf()))),
        ..Services::inert()
    };
    let app = window::app(folder.clone(), project, services, None, false);
    let mut rt = app.headless_runtime(SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let mut w = World { rt, fakes, folder, dir };
    w.until("the first preview frame", |s| s.shown.is_some());
    Some(w)
}

impl World {
    fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.frame(1.0 / 60.0);
    }

    fn until(&mut self, what: &str, done: impl Fn(&VideoEditorWindow) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(&self.rt.state) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.rt.frame(1.0 / 60.0);
        }
        self.frame();
    }

    fn find_opt(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn find(&self, key: &str) -> ElementInfo {
        self.find_opt(key).unwrap_or_else(|| panic!("no part keyed {key}"))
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

    /// The timeline's top-left in the window.
    fn timeline_origin(&self) -> (f32, f32) {
        let [x, y, _, _] = self.find("video.timeline").rect;
        (x, y)
    }

    fn seek(&mut self, t: f64) {
        self.rt.update(|s, _| s.seek(t));
        self.frame();
    }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

impl World {
    fn zooms(&self) -> Vec<[f64; 2]> {
        self.rt.state.project.edits.zooms.iter().map(|z| [z.start, z.end]).collect()
    }

    /// The window point over the zoom lane at `t` seconds.
    fn lane_point(&self, t: f64) -> (f32, f32) {
        let (ox, oy) = self.timeline_origin();
        let clips = self.rt.state.clips();
        let layout = Layout { timeline: &clips, width: f64::from(self.rt.state.timeline.width), trim: None };
        let lane = layout.zoom_lane_rect();
        (ox + layout.scale().x(t) as f32, oy + (lane[1] + lane[3] / 2.0) as f32)
    }
}

#[test]
fn a_click_on_the_zoom_lane_adds_a_zoom_that_takes_the_settings_over() {
    let Some(mut w) = world(120) else { return };
    assert!(w.find_opt("video.zoom.panel").is_none());
    let (x, y) = w.lane_point(1.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.frame();
    let zooms = w.zooms();
    assert_eq!(zooms.len(), 1);
    assert!((zooms[0][0] - 1.0).abs() < 0.02 && (zooms[0][1] - zooms[0][0] - 2.0).abs() < 1e-9, "{zooms:?}");
    let picked = w.rt.state.zooms.selected;
    assert_eq!(picked, Some(w.rt.state.project.edits.zooms[0].id));
    assert!(w.find_opt("video.zoom.0").is_some(), "the lane draws it");
    assert!(w.find_opt("video.zoom.panel").is_some(), "its settings take the column over");
    // The mode is a menu: open it, pick Manual.
    w.click("video.zoom.mode");
    let manual = cornermark_l10n::tr("Manual");
    let [mx, my, mw, mh] = w
        .rt
        .elements()
        .into_iter()
        .find(|e| e.role == "menuitemradio" && (e.label.as_deref() == Some(manual.as_str()) || e.text.as_deref() == Some(manual.as_str())))
        .expect("Manual")
        .rect;
    w.rt.pointer_down(mx + mw / 2.0, my + mh / 2.0);
    w.rt.pointer_up(mx + mw / 2.0, my + mh / 2.0);
    w.frame();
    assert_eq!(w.rt.state.project.edits.zooms[0].mode, ZoomMode::Manual);
    // A press on it again picks it without adding; a drag moves it as one undo step.
    let (x, y) = w.lane_point(1.5);
    w.rt.pointer_down(x, y);
    for dx in [10.0, 30.0, 60.0] {
        w.rt.pointer_move(x + dx, y);
    }
    w.rt.pointer_up(x + 60.0, y);
    w.frame();
    let moved = w.zooms();
    assert_eq!(moved.len(), 1);
    assert!(moved[0][0] > 1.1 && (moved[0][1] - moved[0][0] - 2.0).abs() < 1e-9, "{moved:?}");
    w.key(Key::Command('z'), cmd());
    assert!((w.zooms()[0][0] - zooms[0][0]).abs() < 1e-9, "one undo puts it back");
    w.click("video.zoom.remove");
    assert!(w.zooms().is_empty());
    assert_eq!(w.rt.state.zooms.selected, None);
}

#[test]
fn the_picked_zoom_takes_command_b_delete_and_escape_before_the_clips() {
    let Some(mut w) = world(120) else { return };
    w.rt.update(|s, _| {
        s.add_zoom(0.5, Some(3.0));
    });
    w.frame();
    w.seek(1.5);
    w.key(Key::Command('b'), cmd());
    assert_eq!(w.zooms(), vec![[0.5, 1.5], [1.5, 3.0]], "⌘B splits the picked zoom");
    assert_eq!(w.rt.state.project.edits.clips.len(), 1, "not the clip");
    assert_eq!(w.rt.state.zooms.selected, Some(w.rt.state.project.edits.zooms[1].id), "the second part is picked");
    w.key(Key::Backspace, Mods::default());
    assert_eq!(w.zooms(), vec![[0.5, 1.5]], "Delete removes the picked zoom");
    assert_eq!(w.rt.state.project.edits.clips.len(), 1);
    w.rt.update(|s, _| {
        let id = s.project.edits.zooms[0].id;
        s.select_zoom(Some(id));
        s.select_clip(Some(0));
    });
    assert_eq!(w.rt.state.zooms.selected, None, "picking a clip lets the zoom go");
    w.rt.update(|s, _| {
        let id = s.project.edits.zooms[0].id;
        s.select_zoom(Some(id));
    });
    assert_eq!(w.rt.state.timeline.selection, None, "picking a zoom lets the clip go");
    w.key(Key::Escape, Mods::default());
    assert_eq!(w.rt.state.zooms.selected, None, "Esc lets the zoom go");
    w.key(Key::Command('b'), cmd());
    assert_eq!(w.rt.state.project.edits.clips.len(), 2, "with no zoom picked ⌘B splits the clip");
    let _ = (metrics::HEIGHT, &w.fakes.huds, &w.folder, w.dir.path());
}

/// A zoom's right-click menu (Swift `zoomMenu`): Level and Mode submenus with the zoom's own
/// checked, Apply Level to All, Split at Playhead and Duplicate when they can, and the removals.
#[test]
fn a_zoom_has_a_right_click_menu() {
    use rune::PopupEntry;
    let Some(mut w) = world(120) else { return };
    let a = w.rt.state.add_zoom(0.5, Some(1.5)).unwrap();
    w.frame();
    let menu = w.rt.state.zoom_menu(a).expect("a menu");
    let titles: Vec<String> = menu
        .entries()
        .iter()
        .map(|e| match e {
            PopupEntry::Item(i) => format!("{}{}", i.title(), if i.is_enabled() { "" } else { " (off)" }),
            PopupEntry::Separator => "-".into(),
            PopupEntry::Submenu { title, .. } => format!("{title} >"),
            _ => "?".into(),
        })
        .collect();
    assert_eq!(
        titles,
        [
            "Level >",
            "Apply Level to All (off)",
            "Mode >",
            "-",
            "Animation Settings…",
            "-",
            "Split at Playhead (off)",
            "Duplicate",
            "-",
            "Remove Zoom",
            "Remove All Zooms"
        ]
    );
    let PopupEntry::Submenu { menu: levels, .. } = &menu.entries()[0] else { panic!("levels") };
    let checked: Vec<&str> = levels
        .entries()
        .iter()
        .filter_map(|e| match e {
            PopupEntry::Item(i) if i.is_checked() => Some(i.title()),
            _ => None,
        })
        .collect();
    assert_eq!(checked, ["200%"]);

    let PopupEntry::Item(level) = &levels.entries()[0] else { panic!("an item") };
    let level_id = level.id().to_owned();
    w.rt.update(move |s, _| s.zoom_menu_pick(a, &level_id));
    w.frame();
    assert_eq!(w.rt.state.project.edits.zooms[0].scale, cornermark_core::project::Zoom::LEVELS[0]);
    w.rt.update(move |s, _| s.zoom_menu_pick(a, "zoom.duplicate"));
    w.frame();
    assert_eq!(w.zooms().len(), 2);
    w.rt.update(move |s, _| s.zoom_menu_pick(a, "zoom.removeAll"));
    w.frame();
    assert!(w.zooms().is_empty());
}

/// The zoom lane's arrows (Swift `ZoomLaneView.keyDown`): Left and Right pick the previous or
/// next zoom (with none picked, the first after the playhead or the last before it); Option
/// moves the picked zoom 0.1 s a press, a second with Shift; Option-Command moves its end.
#[test]
fn the_zoom_lane_arrows_pick_move_and_resize_zooms() {
    let Some(mut w) = world(150) else { return };
    let a = w.rt.state.add_zoom(0.5, Some(1.5)).unwrap();
    let b = w.rt.state.add_zoom(3.5, Some(4.5)).unwrap();
    w.rt.update(|s, _| s.select_zoom(None));
    w.seek(2.0);
    let press = |w: &mut World, key: Key, mods: Mods| {
        w.rt.update(move |s, _| {
            s.zoom_lane_key(&KeyEvent { key, mods });
        });
        w.frame();
    };
    press(&mut w, Key::Right, Mods::default());
    assert_eq!(w.rt.state.zooms.selected, Some(b), "the first zoom after the playhead");
    press(&mut w, Key::Left, Mods::default());
    assert_eq!(w.rt.state.zooms.selected, Some(a));
    press(&mut w, Key::Left, Mods::default());
    assert_eq!(w.rt.state.zooms.selected, Some(a), "stays at the first");
    let alt = Mods { alt: true, ..Mods::default() };
    press(&mut w, Key::Right, alt);
    assert!((w.zooms()[0][0] - 0.6).abs() < 1e-9, "{:?}", w.zooms());
    press(&mut w, Key::Right, Mods { shift: true, ..alt });
    assert!((w.zooms()[0][0] - 1.6).abs() < 1e-9 && (w.zooms()[0][1] - 2.6).abs() < 1e-9, "{:?}", w.zooms());
    press(&mut w, Key::Left, Mods { cmd: true, ..alt });
    assert!((w.zooms()[0][1] - 2.5).abs() < 1e-9, "{:?}", w.zooms());
}

/// Hovering the zoom lane (Swift `ZoomLaneView.hover`): over an empty stretch a ghost shows the
/// zoom a click would add; over a zoom's edge the pointer is the resize one; leaving clears both.
#[test]
fn hovering_the_zoom_lane_shows_the_zoom_a_click_would_add() {
    let Some(mut w) = world(150) else { return };
    w.rt.state.add_zoom(3.0, Some(4.0)).unwrap();
    w.frame();
    let (x, y) = w.lane_point(1.0);
    w.rt.pointer_move(x, y);
    w.frame();
    assert!(w.find_opt("video.zoom.ghost").is_some(), "a ghost where a click adds a zoom");
    assert!(!w.rt.state.timeline.over_edge);
    let (x, y) = w.lane_point(3.5);
    w.rt.pointer_move(x, y);
    w.frame();
    assert!(w.find_opt("video.zoom.ghost").is_none(), "none over a zoom");
    let (x, y) = w.lane_point(3.0);
    w.rt.pointer_move(x + 1.0, y);
    w.frame();
    assert!(w.rt.state.timeline.over_edge, "the resize pointer over a zoom's edge");
}

/// Animation Settings (Swift `ZoomAnimationPanel`): how long a move into or out of a zoom takes,
/// the hold area and catch-up of Follow Cursor, for every zoom; Reset to Defaults and Done.
#[test]
fn animation_settings_tune_every_zoom_and_reset() {
    use cornermark_core::project::ZoomAnimation;
    let Some(mut w) = world(120) else { return };
    let a = w.rt.state.add_zoom(0.5, Some(1.5)).unwrap();
    w.rt.update(move |s, _| s.zoom_menu_pick(a, "zoom.animation"));
    w.frame();
    assert!(w.find_opt("video.zoomAnimation.panel").is_some());
    assert!(w.find("video.zoomAnimation.reset").disabled, "nothing to reset at the defaults");
    w.rt.update(|s, _| s.set_zoom_animation(ZoomAnimation::new(1.2, 0.25, 7.0), None));
    w.frame();
    assert!(!w.find("video.zoomAnimation.reset").disabled);
    w.click("video.zoomAnimation.reset");
    assert_eq!(w.rt.state.project.edits.zoom_animation, ZoomAnimation::default());
    w.click("video.zoomAnimation.done");
    assert!(w.find_opt("video.zoomAnimation.panel").is_none());
    assert!(w.find_opt("video.zoom.panel").is_some(), "the zoom's settings again");
}
