//! Swift `TransportTests`.

use cornermark_video::transport::{Transport, TransportState, timecode};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn starts_paused_at_zero() {
    let t = Transport::new(2.0);
    assert!(!t.is_playing());
    assert_eq!(t.time(100.0), 0.0);
}

#[test]
fn playing_advances_with_the_clock_and_stops_at_the_end() {
    let mut t = Transport::new(2.0);
    t.play(10.0);
    assert!(close(t.time(10.5), 0.5));
    assert_eq!(t.time(13.0), 2.0);
    assert!(t.settle(13.0));
    assert_eq!(t.state(), TransportState::Paused { at: 2.0 });
    assert!(!t.settle(14.0));
}

#[test]
fn pause_keeps_the_playhead() {
    let mut t = Transport::new(2.0);
    t.play(0.0);
    t.pause(0.75);
    assert!(close(t.time(5.0), 0.75));
}

#[test]
fn toggle_at_the_end_plays_from_the_start() {
    let mut t = Transport::new(2.0);
    t.seek(2.0, 0.0);
    t.toggle(1.0);
    assert!(t.is_playing());
    assert!(close(t.time(1.25), 0.25));
}

#[test]
fn seek_keeps_playing_and_clamps() {
    let mut t = Transport::new(2.0);
    t.play(0.0);
    t.seek(1.5, 1.0);
    assert!(t.is_playing());
    assert!(close(t.time(1.25), 1.75));
    t.seek(-3.0, 2.0);
    assert_eq!(t.time(2.0), 0.0);
    t.pause(2.0);
    t.seek(9.0, 2.0);
    assert_eq!(t.state(), TransportState::Paused { at: 2.0 });
}

#[test]
fn an_empty_recording_never_plays() {
    let mut t = Transport::new(0.0);
    t.play(0.0);
    assert!(!t.is_playing());
}

#[test]
fn timecodes_read_minutes_seconds_and_hundredths() {
    assert_eq!(timecode(0.0), "0:00.00");
    assert_eq!(timecode(1.259), "0:01.25");
    assert_eq!(timecode(61.5), "1:01.50");
}

#[test]
fn an_edit_changes_the_length_and_moves_the_playhead() {
    let mut t = Transport::new(4.0);
    t.play(0.0);
    t.set_duration(2.0, 1.5, 1.0);
    assert!(t.is_playing(), "playing goes on from the new place");
    assert!(close(t.time(1.25), 1.75));
    assert_eq!(t.time(9.0), 2.0, "and stops at the new end");
    t.set_duration(1.0, 3.0, 2.0);
    assert_eq!(t.state(), TransportState::Paused { at: 1.0 }, "a playhead past the new end waits at it");
}
