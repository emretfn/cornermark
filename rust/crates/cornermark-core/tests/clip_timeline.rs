//! Swift `ClipTimelineTests`, one test per Swift test: the clips a project keeps, how output time
//! maps to source time, and split, delete and trim on the source's frame grid.

use cornermark_core::clip_timeline::{Clip, ClipTimeline, Edge};
use cornermark_core::edit::UndoHistory;
use cornermark_core::frame_state::frame_state;
use cornermark_core::project::{ProjectEvents, ProjectSource, RecordingProject};
use cornermark_core::project_json::{from_json_bytes, to_app_json};
use cornermark_core::video_export::{ExportPlan, ExportSettings};

fn source() -> ProjectSource {
    ProjectSource {
        pixel_width: 640,
        pixel_height: 360,
        point_width: 320.0,
        point_height: 180.0,
        fps: 60,
        duration: 4.0,
        ..ProjectSource::default()
    }
}

fn timeline(clips: &[(f64, f64)]) -> ClipTimeline {
    let s = source();
    ClipTimeline::new(&clips.iter().map(|&(a, b)| Clip::new(a, b)).collect::<Vec<_>>(), s.duration, s.fps)
}

fn ranges(t: &ClipTimeline) -> Vec<[f64; 2]> {
    t.clips.iter().map(|c| [c.start, c.end]).collect()
}

fn project(clips: &[(f64, f64)]) -> RecordingProject {
    let mut p = RecordingProject::new(source(), ProjectEvents::default(), Default::default());
    p.edits.clips = clips.iter().map(|&(a, b)| Clip::new(a, b)).collect();
    p
}

fn close(a: f64, b: f64, accuracy: f64) -> bool {
    (a - b).abs() <= accuracy
}

#[test]
fn a_project_written_before_clips_keeps_the_whole_recording() {
    let old = r#"{"source": {"duration": 2.5, "fps": 30}, "edits": {"cursor": {"scale": 2}}}"#;
    let p = from_json_bytes(old.as_bytes()).unwrap();
    assert_eq!(p.edits.clips, vec![Clip::new(0.0, 2.5)]);
    assert_eq!(p.output_duration(), 2.5);
    assert_eq!(p.edits.cursor.scale, 2.0, "the rest of the edits still decode");
}

#[test]
fn stored_clips_round_trip_and_damaged_ones_are_dropped() {
    let p = project(&[(0.0, 1.0), (2.0, 3.5)]);
    assert_eq!(from_json_bytes(to_app_json(&p).as_bytes()).unwrap(), p);
    let damaged = r#"{"source": {"duration": 4}, "edits": {"clips": [{"start": 1, "end": 2}, {"start": "x"}, {"start": 3, "end": 9}]}}"#;
    let q = from_json_bytes(damaged.as_bytes()).unwrap();
    assert_eq!(
        q.edits.clips,
        vec![Clip::new(1.0, 2.0), Clip::new(3.0, 4.0)],
        "a broken entry costs that entry; one past the end is cut at the end"
    );
}

#[test]
fn clips_are_put_in_order_apart_and_inside_the_source() {
    assert_eq!(
        ranges(&timeline(&[(2.0, 3.0), (-1.0, 1.0), (0.5, 2.5), (5.0, 6.0)])),
        vec![[0.0, 1.0], [1.0, 2.5], [2.5, 3.0]],
        "sorted, clamped to the source, an overlap starts where the clip before ends, a piece outside is dropped"
    );
    assert_eq!(ranges(&timeline(&[(0.0, 2.0), (1.0, 1.5)])), vec![[0.0, 2.0]], "a clip inside the one before is dropped");
    assert_eq!(ranges(&timeline(&[])), vec![[0.0, 4.0]]);
    assert_eq!(ranges(&timeline(&[(5.0, 6.0)])), vec![[0.0, 4.0]], "nothing left inside the source keeps the whole recording");
    let empty = ProjectSource::default();
    assert_eq!(ClipTimeline::new(&[], empty.duration, empty.fps).duration(), 0.0);
}

#[test]
fn output_time_runs_over_the_clips_in_order() {
    let t = timeline(&[(0.0, 1.0), (2.0, 3.5)]);
    assert_eq!(t.duration(), 2.5);
    assert_eq!(t.starts(), vec![0.0, 1.0]);
    assert_eq!(t.cuts(), vec![1.0]);
    assert_eq!(t.source_time(0.5), 0.5);
    assert_eq!(t.source_time(1.0), 2.0, "a cut belongs to the clip it starts");
    assert!(close(t.source_time(1.0 - 1.0 / 60.0), 1.0 - 1.0 / 60.0, 1e-12));
    assert_eq!(t.source_time(2.0), 3.0);
    assert_eq!(t.clip_index(0.99), 0);
    assert_eq!(t.clip_index(1.0), 1);
    assert_eq!(t.source_time(-1.0), 0.0);
}

#[test]
fn the_end_shows_the_last_kept_frame_and_never_the_one_after() {
    let t = timeline(&[(0.0, 1.0), (2.0, 3.0)]);
    assert!(close(t.source_time(2.0), 3.0 - 0.5 / 60.0, 1e-12));
    assert!(close(t.source_time(99.0), 3.0 - 0.5 / 60.0, 1e-12));
}

#[test]
fn a_source_moment_maps_back_or_is_cut_out() {
    let t = timeline(&[(0.0, 1.0), (2.0, 3.5)]);
    assert_eq!(t.output_time(0.25), Some(0.25));
    assert_eq!(t.output_time(2.5), Some(1.5));
    assert_eq!(t.output_time(1.5), None, "the removed middle plays nowhere");
    assert_eq!(t.output_time(3.9), None);
    // Swift `stride(from: 0, to: duration, by: 0.05)`: each value is `0 + n * 0.05`.
    let mut n = 0;
    while (n as f64) * 0.05 < t.duration() {
        let out = n as f64 * 0.05;
        assert!(close(t.output_time(t.source_time(out)).unwrap_or(-1.0), out, 1e-9), "output {out} maps there and back");
        n += 1;
    }
}

#[test]
fn split_cuts_at_the_nearest_frame() {
    let t = timeline(&[(0.0, 4.0)]);
    let split = t.splitting(1.004).unwrap();
    assert_eq!(ranges(&split), vec![[0.0, 1.0], [1.0, 4.0]], "1.004 s is nearer frame 60 than frame 61");
    assert_eq!(split.duration(), 4.0, "splitting keeps every frame");
    let again = split.splitting(2.5).unwrap();
    assert_eq!(ranges(&again), vec![[0.0, 1.0], [1.0, 2.5], [2.5, 4.0]]);
    assert_eq!(again.cuts(), vec![1.0, 2.5]);
}

#[test]
fn split_refuses_a_piece_shorter_than_a_frame() {
    let t = timeline(&[(0.0, 1.0), (2.0, 3.0)]);
    assert!(t.splitting(0.0).is_none(), "at a clip's start");
    assert!(t.splitting(1.0).is_none(), "on a cut");
    assert!(t.splitting(1.0 + 0.2 / 60.0).is_none(), "within a frame of a cut");
    assert!(t.splitting(2.0 - 0.2 / 60.0).is_none(), "within a frame of the end");
    assert!(t.splitting(1.0 + 1.0 / 60.0).is_some(), "one frame in is a clip");
}

#[test]
fn delete_removes_a_clip_but_never_the_last() {
    let t = timeline(&[(0.0, 1.0), (1.0, 2.0), (2.0, 4.0)]);
    let without = t.deleting(1).unwrap();
    assert_eq!(ranges(&without), vec![[0.0, 1.0], [2.0, 4.0]]);
    assert_eq!(without.duration(), 3.0);
    assert_eq!(without.source_time(1.0), 2.0, "after the removed middle the next clip plays");
    assert!(timeline(&[(0.0, 4.0)]).deleting(0).is_none());
    assert!(t.deleting(5).is_none());
}

#[test]
fn trim_moves_an_edge_on_the_frame_grid_within_its_neighbours() {
    let t = timeline(&[(0.0, 1.0), (2.0, 3.0)]);
    assert_eq!(ranges(&t.trimming(1, Edge::Start, 2.504)), vec![[0.0, 1.0], [2.5, 3.0]]);
    assert_eq!(ranges(&t.trimming(1, Edge::Start, 1.5)), vec![[0.0, 1.0], [1.5, 3.0]], "trimming out brings back what was cut");
    assert_eq!(ranges(&t.trimming(1, Edge::Start, 0.2)), vec![[0.0, 1.0], [1.0, 3.0]], "but stops at the clip before");
    assert_eq!(ranges(&t.trimming(0, Edge::End, 9.0)), vec![[0.0, 2.0], [2.0, 3.0]], "an end stops at the next clip");
    assert_eq!(ranges(&t.trimming(1, Edge::End, 9.0)), vec![[0.0, 1.0], [2.0, 4.0]], "the last clip's end stops at the source's end");
    let short = t.trimming(1, Edge::Start, 3.5);
    assert!(close(short.clips[1].duration(), 1.0 / 60.0, 1e-12), "a clip keeps at least a frame");
    assert_eq!(ranges(&t.trimming(0, Edge::Start, -3.0)), vec![[0.0, 1.0], [2.0, 3.0]]);
    let odd = ClipTimeline::new(&[], 2.004, 60);
    assert_eq!(odd.trimming(0, Edge::End, 2.0).clips[0].end, 2.0, "an end off the grid can stop on the last frame before it");
    assert_eq!(odd.trimming(0, Edge::End, 2.009).clips[0].end, 2.004, "and lands on the source's end past that");
}

/// Swift's test also checks the pointer through `frameState`'s `cursor`, which V4 adds; the
/// source moment is checked here.
#[test]
fn frame_state_maps_through_the_clips() {
    let p = project(&[(0.0, 1.0), (3.0, 4.0)]);
    assert_eq!(frame_state(&p, 1.5).source_time, 3.5);
    assert_eq!(frame_state(&p, 0.5).source_time, 0.5);
}

#[test]
fn export_length_follows_the_clips() {
    let p = project(&[(0.0, 1.0), (2.5, 3.0)]);
    let plan = ExportPlan::new(&p, ExportSettings::default(), None);
    assert_eq!(plan.frame_count, 90);
    assert!(close(plan.duration(), 1.5, 1e-9));
    let whole = RecordingProject::new(source(), ProjectEvents::default(), Default::default());
    assert!(
        ExportPlan::new(&p, ExportSettings::default(), Some(4_000_000)).estimated_bytes
            < ExportPlan::new(&whole, ExportSettings::default(), Some(4_000_000)).estimated_bytes,
        "a shorter video is estimated smaller"
    );
}

#[test]
fn undo_history_walks_any_value() {
    let mut history = UndoHistory::new(vec![Clip::new(0.0, 4.0)]);
    history.record(vec![Clip::new(0.0, 1.0), Clip::new(1.0, 4.0)], None);
    history.record(vec![Clip::new(0.0, 1.0)], Some("trim".into()));
    history.record(vec![Clip::new(0.0, 1.5)], Some("trim".into()));
    assert_eq!(history.past().len(), 2, "a drag's steps fold into one");
    history.undo();
    assert_eq!(history.present(), &vec![Clip::new(0.0, 1.0), Clip::new(1.0, 4.0)]);
    history.redo();
    assert_eq!(history.present(), &vec![Clip::new(0.0, 1.5)]);
}
