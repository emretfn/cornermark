//! The video editor's timeline drawn headless over a synthetic project (Swift `TimelineView` and
//! `VideoEditorWindowController`'s clip edits, `TransportBar`, Save As, the Custom ratio and the
//! full-screen preview): ⌘B splits at the playhead, Delete removes a clip, a drag on a clip's edge
//! trims it on the frame grid as one undo step, the keys step and trim, and the preview follows.
//! Nothing reaches the system: HUDs, Save As's panel and the full-screen request go to fakes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cornermark::capture::output::Hud;
use cornermark::video_editor::timeline::{Layout, Scrub, metrics};
use cornermark::video_editor::window::{self, SIZE, SaveState};
use cornermark::video_editor::{Services, VideoEditorWindow};
use cornermark_core::clip_timeline::{Clip, Edge};
use cornermark_core::project::{ProjectEdits, ProjectEvents, ProjectFile, ProjectSource, RecordingProject, VideoAspect};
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

    fn clips(&self) -> Vec<[f64; 2]> {
        self.rt.state.project.edits.clips.iter().map(|c| [c.start, c.end]).collect()
    }

    fn seek(&mut self, t: f64) {
        self.rt.update(|s, _| s.seek(t));
        self.frame();
    }

    /// The source time of the frame the preview shows.
    fn shown_grey(&self) -> u8 {
        let (_, w, h) = self.rt.state.shown.unwrap();
        let rgba = self.rt.state.pixels.rgba();
        rgba[(((h / 2) * w + w / 2) * 4) as usize]
    }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_timeline_lays_out_swifts_lanes_with_a_clip_per_kept_piece() {
    let Some(w) = world(60) else { return };
    let [_, _, tw, th] = w.find("video.timeline").rect;
    assert_eq!(th as f64, metrics::HEIGHT);
    assert!((tw - SIZE.0).abs() < 1.0, "the timeline spans the window: {tw}");
    let [_, _, cw, ch] = w.find("video.clip.0").rect;
    assert_eq!(ch as f64, metrics::CLIP_LANE);
    assert!((f64::from(cw) - (f64::from(tw) - metrics::GUTTER - metrics::TRAILING)).abs() < 1.0);
    assert!(w.find_opt("video.zoomLane").is_some(), "the zoom lane waits for V3's zooms");
    assert!(w.find_opt("video.clip.1").is_none());
}

#[test]
fn command_b_splits_at_the_playhead_and_delete_removes_the_clip_under_it() {
    let Some(mut w) = world(60) else { return };
    assert!(w.find("video.deleteClip").disabled, "a video keeps at least one clip");
    w.key(Key::Command('b'), cmd());
    assert_eq!(w.clips(), vec![[0.0, 2.0]], "nothing within a frame of a clip's ends");
    w.seek(0.5);
    assert!(!w.find("video.split").disabled);
    w.key(Key::Command('b'), cmd());
    assert_eq!(w.clips(), vec![[0.0, 0.5], [0.5, 2.0]]);
    assert!(w.find_opt("video.clip.1").is_some(), "the lane shows both pieces");
    assert!(!w.find("video.deleteClip").disabled);
    // The playhead sits on the cut: Delete takes the clip that starts there.
    w.key(Key::Backspace, Mods::default());
    assert_eq!(w.clips(), vec![[0.0, 0.5]]);
    assert!(close(w.rt.state.transport.duration(), 0.5), "the video is as long as what it keeps");
    w.key(Key::Command('z'), cmd());
    assert_eq!(w.clips(), vec![[0.0, 0.5], [0.5, 2.0]]);
    w.key(Key::Command('z'), cmd());
    assert_eq!(w.clips(), vec![[0.0, 2.0]]);
    w.key(Key::Command('z'), Mods { cmd: true, shift: true, ..Mods::default() });
    w.click("video.deleteClip");
    // The playhead stayed on the cut, which starts the second clip.
    assert_eq!(w.clips(), vec![[0.0, 0.5]], "the button removes the clip under the playhead too");
}

#[test]
fn a_press_on_the_clip_lane_picks_the_clip_and_moves_the_playhead() {
    let Some(mut w) = world(60) else { return };
    w.seek(1.0);
    w.key(Key::Command('b'), cmd());
    let (ox, oy) = w.timeline_origin();
    let [cx, cy, cw, ch] = w.find("video.clip.0").rect;
    let (x, y) = (cx + cw / 4.0, cy + ch / 2.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.frame();
    assert_eq!(w.rt.state.timeline.selection, Some(0));
    assert!(w.find_opt("video.clipSelection").is_some());
    let clips = w.rt.state.clips();
    let expected = Layout { timeline: &clips, width: f64::from(w.rt.state.timeline.width), trim: None }.scale().time(f64::from(x - ox));
    assert!((w.rt.state.playhead() - expected).abs() < 1e-6);
    let _ = oy;
    cornermark_l10n::set_language(cornermark_l10n::Language::En);
    assert!(w.rt.state.timeline_value().ends_with("clip 1 of 2, clip 1 picked"), "{}", w.rt.state.timeline_value());
    // Delete takes the picked clip, not the one under the playhead.
    w.seek(1.5);
    w.key(Key::Delete, Mods::default());
    assert_eq!(w.clips(), vec![[1.0, 2.0]]);
    assert_eq!(w.rt.state.timeline.selection, None, "indices moved, so nothing stays picked");
}

#[test]
fn escape_lets_the_picked_clip_go() {
    let Some(mut w) = world(30) else { return };
    w.rt.state.select_clip(Some(0));
    w.key(Key::Escape, Mods::default());
    assert_eq!(w.rt.state.timeline.selection, None);
}

#[test]
fn dragging_a_clips_end_trims_it_on_the_frame_grid_as_one_undo_step() {
    let Some(mut w) = world(60) else { return };
    let (ox, _) = w.timeline_origin();
    let [cx, cy, cw, ch] = w.find("video.clip.0").rect;
    let (x0, y) = (cx + cw - 1.0, cy + ch / 2.0);
    let pps = f64::from(w.rt.state.timeline.width) - metrics::GUTTER - metrics::TRAILING;
    let pps = pps / 2.0;
    w.rt.pointer_down(x0, y);
    for dx in [-20.0f32, -60.0, -100.0] {
        w.rt.pointer_move(x0 + dx, y);
        w.rt.frame(1.0 / 60.0);
    }
    assert!(w.rt.state.timeline.trim.is_some(), "the drag took the edge");
    w.rt.pointer_up(x0 - 100.0, y);
    w.frame();
    let end = w.clips()[0][1];
    let wanted = ((2.0 - 100.0 / pps) * 30.0).round() / 30.0;
    assert!(close(end, wanted), "the end moved with the pointer onto a frame: {end} vs {wanted}");
    assert!(w.rt.state.timeline.trim.is_none());
    assert_eq!(w.rt.state.timeline.selection, Some(0), "the trimmed clip stays picked");
    assert!(close(w.rt.state.playhead(), end - 1.0 / 30.0), "the playhead rides on the last kept frame");
    let _ = ox;
    w.key(Key::Command('z'), cmd());
    assert_eq!(w.clips(), vec![[0.0, 2.0]], "the whole drag is one undo step");
}

#[test]
fn trimming_stops_a_frame_short_and_brings_back_only_what_was_cut() {
    let Some(mut w) = world(60) else { return };
    let width = f64::from(w.rt.state.timeline.width);
    let y = metrics::TOP + metrics::RULER + metrics::GAP + metrics::ZOOM_LANE + metrics::GAP + metrics::CLIP_LANE / 2.0;
    // From the start edge, far past the end.
    w.rt.state.timeline_pointer(metrics::GUTTER + 1.0, y, Scrub::Began);
    w.rt.state.timeline_pointer(width * 4.0, y, Scrub::Moved);
    w.rt.state.timeline_pointer(width * 4.0, y, Scrub::Ended);
    let clip = w.rt.state.project.edits.clips[0];
    assert!(close(clip.end - clip.start, 1.0 / 30.0), "a clip keeps a frame: {clip:?}");
    // Back out past the source's start: it stops at 0.
    let layout_x = metrics::GUTTER + 1.0;
    w.rt.state.timeline_pointer(layout_x, y, Scrub::Began);
    // A one-frame clip spreads over the whole lane, so the pointer goes a long way out.
    w.rt.state.timeline_pointer(-width * 1e4, y, Scrub::Ended);
    assert_eq!(w.rt.state.project.edits.clips[0].start, 0.0);
}

#[test]
fn the_focused_timelines_keys_step_and_trim() {
    let Some(mut w) = world(60) else { return };
    let (ox, oy) = w.timeline_origin();
    // A press on the ruler focuses the timeline and puts the playhead at the start.
    w.rt.pointer_down(ox + metrics::GUTTER as f32, oy + 12.0);
    w.rt.pointer_up(ox + metrics::GUTTER as f32, oy + 12.0);
    w.frame();
    assert!(w.find("video.timeline").focused);
    w.key(Key::Right, Mods::default());
    assert!(close(w.rt.state.playhead(), 1.0 / 30.0), "a frame");
    w.key(Key::Right, Mods { shift: true, ..Mods::default() });
    assert!(close(w.rt.state.playhead(), 1.0 + 1.0 / 30.0), "Shift: a second");
    w.key(Key::Right, Mods { alt: true, ..Mods::default() });
    assert_eq!(w.clips(), vec![[1.0 / 30.0, 2.0]], "Option moves the clip's start a frame");
    w.key(Key::Left, Mods { alt: true, cmd: true, shift: true, ..Mods::default() });
    assert!(close(w.clips()[0][1], 1.0), "Option-Command-Shift moves the end a second");
    w.key(Key::Left, Mods { alt: true, cmd: true, shift: true, ..Mods::default() });
    w.key(Key::Command('z'), cmd());
    assert!(close(w.clips()[0][1], 2.0), "presses in a row on one edge are one undo step");
    w.key(Key::End, Mods::default());
    assert!(close(w.rt.state.playhead(), w.rt.state.transport.duration()));
}

#[test]
fn the_preview_shows_the_frame_a_cut_moves_to() {
    let Some(mut w) = world(60) else { return };
    w.seek(0.5);
    w.key(Key::Command('b'), cmd());
    w.rt.state.select_clip(Some(0));
    w.key(Key::Delete, Mods::default());
    assert_eq!(w.clips(), vec![[0.5, 2.0]]);
    assert!(close(w.rt.state.playhead(), 0.0));
    // Output 0 is source 0.5 s: frame 15, grey 60.
    w.until("the frame after the cut", |s| s.shown.is_some_and(|(t, _, _)| t == 0.0));
    w.until("frame 15", |s| {
        let (_, pw, ph) = s.shown.unwrap();
        let g = s.pixels.rgba()[(((ph / 2) * pw + pw / 2) * 4) as usize];
        (50..=70).contains(&g)
    });
    assert!((50..=70).contains(&w.shown_grey()));
}

#[test]
fn the_clip_lane_gets_pictures_of_the_recording() {
    let Some(mut w) = world(30) else { return };
    w.until("the pictures", |s| s.timeline.thumbnails.len() == cornermark_video::thumbnails::COUNT);
    assert!(!w.rt.state.playback.has_audio, "the synthetic recording is silent");
    assert!(w.find("video.mute").disabled, "nothing to mute");
    assert!(w.find_opt("video.volume").is_none(), "no level for a silent video");
}

#[test]
fn volume_and_mute_follow_swift() {
    let Some(mut w) = world(15) else { return };
    w.rt.update(|s, _| s.playback.has_audio = true);
    let s = &mut w.rt.state;
    s.set_volume(0.4);
    assert_eq!(s.playback.level(), 0.4);
    s.set_muted(true);
    assert_eq!(s.playback.level(), 0.0);
    s.set_muted(false);
    assert_eq!(s.playback.level(), 0.4);
    s.set_volume(0.0);
    assert!(s.playback.muted, "a level of nothing is muted");
    s.set_muted(false);
    assert_eq!(s.playback.volume, 1.0, "unmuting at nothing comes back at full");
    w.rt.update(|_, _| {});
    w.frame();
    assert!(w.find_opt("video.volume").is_some());
    w.click("video.mute");
    assert!(w.rt.state.playback.muted);
    assert!(w.find_opt("video.unmute").is_some());
}

#[test]
fn the_full_screen_preview_hides_the_editing_columns_and_escape_leaves_it() {
    let Some(mut w) = world(15) else { return };
    w.key(Key::Command('e'), cmd());
    w.key(Key::Command('f'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    if cfg!(target_os = "windows") {
        w.key(Key::Function(11), Mods::default());
    }
    assert!(w.rt.state.playback.preview_only);
    assert_eq!(w.rt.state.export, window::ExportPhase::Closed, "the export panel closes");
    assert!(w.find_opt("video.timeline").is_none());
    assert!(w.find_opt("video.header").is_none());
    assert!(w.find_opt("video.exitFullscreen").is_some());
    w.key(Key::Escape, Mods::default());
    assert!(!w.rt.state.playback.preview_only);
    assert!(w.find_opt("video.timeline").is_some());
    w.click("video.fullscreen");
    assert!(w.rt.state.playback.preview_only);
}

#[test]
fn save_as_copies_the_project_and_edits_the_copy() {
    let Some(mut w) = world(15) else { return };
    w.seek(0.2);
    w.key(Key::Command('b'), cmd());
    let target = w.dir.path().join("Copy");
    *w.fakes.save_to.lock().unwrap() = Some(target);
    w.key(Key::Command('s'), Mods { cmd: true, shift: true, ..Mods::default() });
    let copy = std::fs::canonicalize(w.dir.path()).unwrap().join("Copy.cornermarkvideo");
    assert_eq!(w.rt.state.folder, copy, "the editor moved to the copy, named as a package");
    assert_eq!(w.rt.state.save_state(), SaveState::Saved);
    assert_eq!(ProjectFile::read(&copy).unwrap().edits.clips.len(), 2, "the copy has the edits");
    assert!(copy.join(ProjectFile::VIDEO).is_file());
    assert_eq!(ProjectFile::read(&w.folder).unwrap().edits.clips.len(), 1, "the original keeps what was last saved there");
    assert_eq!(w.fakes.saved_as.lock().unwrap().len(), 1);
    // Saving inside the project itself is refused.
    *w.fakes.save_to.lock().unwrap() = Some(copy.join("Inner"));
    w.key(Key::Command('s'), Mods { cmd: true, shift: true, ..Mods::default() });
    assert_eq!(w.rt.state.folder, copy);
    assert_eq!(w.fakes.huds.lock().unwrap().len(), 1, "and said");
}

#[test]
fn a_custom_ratio_starts_from_the_videos_size_and_takes_typed_sides() {
    let Some(mut w) = world(15) else { return };
    // The ratio is in the Background section (V4's rail opens on Cursor).
    w.click("video.rail.background");
    assert!(w.find_opt("video.background.aspect.width").is_none());
    // Custom is the menu's last item, after the presets.
    w.rt.update(|s, _| s.pick_aspect(VideoAspect::PRESETS.len()));
    w.frame();
    assert_eq!(w.rt.state.project.edits.background.aspect, VideoAspect::Custom { width: 320, height: 180 }, "the export's pixels");
    assert_eq!(w.rt.state.ratio_edits[0].text, "320");
    w.rt.state.ratio_edits[0] = rune::TextEdit::new("90".to_string());
    w.rt.state.custom_aspect_typed();
    assert_eq!(w.rt.state.project.edits.background.aspect, VideoAspect::Custom { width: 90, height: 180 });
    w.rt.state.ratio_edits[1] = rune::TextEdit::new("1000".to_string());
    w.rt.state.custom_aspect_typed();
    assert_eq!(w.rt.state.project.edits.background.aspect, VideoAspect::Custom { width: 250, height: 1000 }, "held to 1:4");
    assert_eq!(w.rt.state.ratio_edits[0].text, "250", "the field shows what the video uses");
    w.rt.state.ratio_edits[0] = rune::TextEdit::new("abc".to_string());
    w.rt.state.custom_aspect_typed();
    assert_eq!(w.rt.state.ratio_edits[0].text, "250");
    w.rt.update(|_, _| {});
    w.frame();
    assert!(w.find_opt("video.background.aspect.width").is_some());
}

#[test]
fn saved_clips_are_written_as_the_swift_app_reads_them() {
    let Some(mut w) = world(30) else { return };
    w.seek(0.5);
    w.key(Key::Command('b'), cmd());
    w.rt.state.nudge(Edge::End, -0.1);
    w.key(Key::Command('s'), cmd());
    let saved = ProjectFile::read(&w.folder).unwrap();
    assert_eq!(saved.edits.clips, w.rt.state.project.edits.clips);
    assert_eq!(saved.timeline().clips.len(), 2);
}
